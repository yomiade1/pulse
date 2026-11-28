using System.Globalization;
using System.Runtime.InteropServices;

namespace Pulse;
public record HistoryPoint(long At, double? Cpu, double? Memory, double? Download, double? Upload, double ObservedSeconds);
// CpuPartialSeconds is the part of CpuObservedSeconds where some of the app's processes had no CPU reading,
// so AverageCpu is a lower bound for that share of the time.
public record AppHistory(string Identity, string Name, double? AverageCpu, double? AveragePrivateBytes, double MemoryObservedSeconds, double CpuObservedSeconds, double CpuPartialSeconds = 0);

// SQLite failure with its primary result code. Corrupt marks a file that cannot be trusted and should be quarantined.
public sealed class HistoryException(string message, int code) : IOException(message)
{
    public int Code { get; } = code;
    public bool Corrupt => (Code & 0xFF) is 11 or 26; // SQLITE_CORRUPT, SQLITE_NOTADB
    public bool Newer { get; init; }
}
public sealed class History : IDisposable
{
    public const int SchemaVersion = 3;
    const int Row = 100, Done = 101, OpenReadOnly = 0x1, OpenReadWrite = 0x2, OpenCreate = 0x4;
    static readonly IntPtr Transient = new(-1);
    IntPtr db, insertReading, upsertApp;
    int writes, schema;
    long lastFlush = Environment.TickCount64;
    // App usage accumulated in memory and written in one transaction per flush (B8).
    readonly Dictionary<(long Hour, string Identity), AppUsage> pending = new();
    sealed class AppUsage
    {
        public string Name = "";
        public double CpuSum, CpuObserved, CpuPartial, MemorySum, MemoryObserved;
    }

    // How long app usage is held in memory before it is written. Zero writes on every append.
    public TimeSpan FlushInterval { get; init; } = TimeSpan.FromMinutes(1);
    public int PendingApps => pending.Count;
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    delegate int RowCallback(IntPtr state, int columns, IntPtr values, IntPtr names);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_open_v2([MarshalAs(UnmanagedType.LPUTF8Str)] string path, out IntPtr db, int flags, IntPtr vfs);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_close(IntPtr db);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_busy_timeout(IntPtr db, int milliseconds);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_exec(IntPtr db, [MarshalAs(UnmanagedType.LPUTF8Str)] string sql, RowCallback? callback, IntPtr arg, out IntPtr error);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern void sqlite3_free(IntPtr pointer);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_prepare_v2(IntPtr db, [MarshalAs(UnmanagedType.LPUTF8Str)] string sql, int bytes, out IntPtr statement, IntPtr tail);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_bind_int64(IntPtr statement, int index, long value);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_bind_double(IntPtr statement, int index, double value);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_bind_null(IntPtr statement, int index);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_bind_text(IntPtr statement, int index, [MarshalAs(UnmanagedType.LPUTF8Str)] string value, int bytes, IntPtr destructor);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_step(IntPtr statement);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_reset(IntPtr statement);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_finalize(IntPtr statement);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern IntPtr sqlite3_errmsg(IntPtr db);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern int sqlite3_extended_errcode(IntPtr db);

    // Ordered schema migrations keyed on PRAGMA user_version. Entry i upgrades version i to i + 1.
    // Versions 0 and 1 both mean "base tables may or may not exist"; 0.2.0 created them with IF NOT EXISTS.
    static readonly string[] Migrations =
    [
        "CREATE TABLE IF NOT EXISTS readings(at INTEGER PRIMARY KEY,cpu REAL,memory REAL,rx REAL,tx REAL,interval REAL); CREATE TABLE IF NOT EXISTS app_hours(hour INTEGER,identity TEXT,name TEXT,cpu_sum REAL,cpu_observed REAL,memory_sum REAL,observed REAL,PRIMARY KEY(hour,identity));",
        "CREATE TABLE IF NOT EXISTS readings(at INTEGER PRIMARY KEY,cpu REAL,memory REAL,rx REAL,tx REAL,interval REAL); CREATE TABLE IF NOT EXISTS app_hours(hour INTEGER,identity TEXT,name TEXT,cpu_sum REAL,cpu_observed REAL,memory_sum REAL,observed REAL,PRIMARY KEY(hour,identity));",
        // 3: seconds of CPU coverage where some member processes had no reading (B3).
        "ALTER TABLE app_hours ADD COLUMN cpu_partial REAL NOT NULL DEFAULT 0;"
    ];

    // Writer: owns schema creation and migration. Only the sampling host should construct one.
    public History(string path) : this(path, false)
    {
    }

    History(string path, bool readOnly)
    {
        if (!readOnly)
            Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path)!);
        int open = sqlite3_open_v2(path, out db, readOnly ? OpenReadOnly : OpenReadWrite | OpenCreate, IntPtr.Zero);
        if (open != 0)
        {
            Dispose();
            throw new HistoryException("Cannot open history database", open);
        }

        try
        {
            sqlite3_busy_timeout(db, 1000);
            int version = schema = UserVersion;
            if (version > SchemaVersion)
                throw new HistoryException($"History schema {version} is newer than this application ({SchemaVersion})", 1) { Newer = true };
            if (readOnly)
                return;
            // A damaged file is detected up front so the host can quarantine it instead of failing on every sample.
            if (Query("PRAGMA quick_check(1);") is not [[ "ok" ]])
                throw new HistoryException("History database failed its integrity check", 11);
            // WAL with synchronous=NORMAL stays crash-consistent; it avoids an fsync on every sample.
            Execute("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;");
            Migrate(version);
            schema = SchemaVersion;
            insertReading = Prepare("INSERT OR REPLACE INTO readings VALUES(?1,?2,?3,?4,?5,?6);");
            upsertApp = Prepare("INSERT INTO app_hours(hour,identity,name,cpu_sum,cpu_observed,memory_sum,observed,cpu_partial) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(hour,identity) DO UPDATE SET name=excluded.name,cpu_sum=cpu_sum+excluded.cpu_sum,cpu_observed=cpu_observed+excluded.cpu_observed,memory_sum=memory_sum+excluded.memory_sum,observed=observed+excluded.observed,cpu_partial=cpu_partial+excluded.cpu_partial;");
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    int UserVersion => int.Parse(Query("PRAGMA user_version;")[0][0]!, CultureInfo.InvariantCulture);

    // Applies each pending step in its own transaction, so an interrupted upgrade resumes at the last completed version.
    void Migrate(int from)
    {
        for (int version = from; version < SchemaVersion; version++)
        {
            Execute("BEGIN IMMEDIATE;");
            try
            {
                Execute(Migrations[version] + $" PRAGMA user_version={version + 1};");
                Execute("COMMIT;");
            }
            catch
            {
                TryRollback();
                throw;
            }
        }
    }

    // Reader: never creates, migrates or writes. Returns null when no history has been recorded yet.
    public static History? OpenReader(string path) => File.Exists(path) ? new History(path, true) : null;

    // Opens the writer. A corrupt file (and its WAL/SHM side files) is renamed aside and a fresh database is started;
    // quarantined receives the new name of the damaged file.
    public static History OpenWriter(string path, out string? quarantined, TimeSpan? flushInterval = null)
    {
        quarantined = null;
        try
        {
            return new History(path) { FlushInterval = flushInterval ?? TimeSpan.FromMinutes(1) };
        }
        catch (HistoryException e)when (e.Corrupt)
        {
            quarantined = Quarantine(path);
            return new History(path) { FlushInterval = flushInterval ?? TimeSpan.FromMinutes(1) };
        }
    }

    public static string Quarantine(string path)
    {
        string target = $"{path}.corrupt-{DateTimeOffset.UtcNow:yyyyMMddHHmmss}";
        for (int i = 1; File.Exists(target); i++)
            target = $"{path}.corrupt-{DateTimeOffset.UtcNow:yyyyMMddHHmmss}-{i}";
        if (File.Exists(path))
            File.Move(path, target);
        foreach (var suffix in new[] { "-wal", "-shm" })
            if (File.Exists(path + suffix))
                File.Move(path + suffix, target + suffix, true);
        return target;
    }

    string Error() => Marshal.PtrToStringUTF8(sqlite3_errmsg(db)) ?? "SQLite error";
    HistoryException Failure() => new(Error(), db == IntPtr.Zero ? 1 : sqlite3_extended_errcode(db));

    IntPtr Prepare(string sql)
    {
        if (sqlite3_prepare_v2(db, sql, -1, out var statement, IntPtr.Zero) != 0)
            throw Failure();
        return statement;
    }

    void Execute(string sql, RowCallback? callback = null)
    {
        int code = sqlite3_exec(db, sql, callback, IntPtr.Zero, out var error);
        GC.KeepAlive(callback);
        if (code != 0)
        {
            string message = Marshal.PtrToStringUTF8(error) ?? "SQLite error";
            sqlite3_free(error);
            int extended = sqlite3_extended_errcode(db);
            throw new HistoryException(message, extended != 0 ? extended : code);
        }
    }

    void TryRollback()
    {
        try
        {
            Execute("ROLLBACK;");
        }
        catch (IOException)
        {
        }
    }

    List<string? []> Query(string sql)
    {
        var rows = new List<string? []>();
        RowCallback callback = (_, count, values, _) =>
        {
            if (rows.Count >= 10000)
                return 1;
            var row = new string? [count];
            for (int i = 0; i < count; i++)
                row[i] = Marshal.PtrToStringUTF8(Marshal.ReadIntPtr(values, i * IntPtr.Size));
            rows.Add(row);
            return 0;
        };
        Execute(sql, callback);
        return rows;
    }

    void Bind(IntPtr statement, int index, double? value)
    {
        int code = value is { } v && double.IsFinite(v) ? sqlite3_bind_double(statement, index, v) : sqlite3_bind_null(statement, index);
        if (code != 0)
            throw Failure();
    }

    void Bind(IntPtr statement, int index, long value)
    {
        if (sqlite3_bind_int64(statement, index, value) != 0)
            throw Failure();
    }

    void Bind(IntPtr statement, int index, string value)
    {
        if (sqlite3_bind_text(statement, index, value, -1, Transient) != 0)
            throw Failure();
    }

    void Step(IntPtr statement)
    {
        int code = sqlite3_step(statement);
        sqlite3_reset(statement);
        if (code != Done)
            throw Failure();
    }

    public void Append(Snapshot s, int days)
    {
        if (insertReading == IntPtr.Zero)
            throw new InvalidOperationException("History reader cannot append");
        bool valid = !s.WallClockDiscontinuity && s.Interval > 0 && s.Interval <= 15;
        // Split intervals at UTC hour boundaries; wall-clock gaps have no invented coverage.
        if (valid)
        {
            var start = s.At.AddSeconds(-s.Interval);
            while (start < s.At)
            {
                long hour = start.ToUnixTimeSeconds() / 3600;
                var end = DateTimeOffset.FromUnixTimeSeconds((hour + 1) * 3600);
                if (end > s.At)
                    end = s.At;
                double seconds = (end - start).TotalSeconds;
                foreach (var a in s.Apps)
                {
                    if (!pending.TryGetValue((hour, a.Identity), out var usage))
                        pending[(hour, a.Identity)] = usage = new();
                    double? privateValue = a.MemoryUnavailable == 0 ? a.PrivateBytes : null;
                    usage.Name = a.Name;
                    usage.CpuSum += a.Cpu.GetValueOrDefault() * seconds;
                    usage.CpuObserved += a.Cpu.HasValue ? seconds : 0;
                    usage.CpuPartial += a.CpuPartial ? seconds : 0;
                    usage.MemorySum += privateValue.GetValueOrDefault() * seconds;
                    usage.MemoryObserved += privateValue.HasValue ? seconds : 0;
                }

                start = end;
            }
        }

        bool flush = Environment.TickCount64 - lastFlush >= FlushInterval.TotalMilliseconds || pending.Count > 20000;
        Execute("BEGIN IMMEDIATE;");
        try
        {
            Bind(insertReading, 1, s.At.ToUnixTimeMilliseconds());
            Bind(insertReading, 2, s.Cpu.Value);
            Bind(insertReading, 3, s.MemoryUsed.Value);
            Bind(insertReading, 4, s.Download.Value);
            Bind(insertReading, 5, s.Upload.Value);
            Bind(insertReading, 6, valid ? s.Interval : 0);
            Step(insertReading);
            if (flush)
                WritePending();
            if (writes++ % 30 == 0)
            {
                long cutoff = s.At.AddDays(-Math.Clamp(days, 1, 90)).ToUnixTimeMilliseconds();
                Execute($"DELETE FROM readings WHERE at IN (SELECT at FROM readings WHERE at<{cutoff} LIMIT 2000);DELETE FROM app_hours WHERE hour<{cutoff / 3600000};");
            }

            Execute("COMMIT;");
        }
        catch
        {
            TryRollback();
            throw;
        }

        if (flush)
        {
            pending.Clear();
            lastFlush = Environment.TickCount64;
        }
    }

    void WritePending()
    {
        foreach (var ((hour, identity), u) in pending)
        {
            Bind(upsertApp, 1, hour);
            Bind(upsertApp, 2, identity);
            Bind(upsertApp, 3, u.Name);
            Bind(upsertApp, 4, u.CpuSum);
            Bind(upsertApp, 5, u.CpuObserved);
            Bind(upsertApp, 6, u.MemorySum);
            Bind(upsertApp, 7, u.MemoryObserved);
            Bind(upsertApp, 8, u.CpuPartial);
            Step(upsertApp);
        }
    }

    // Writes accumulated app usage now. Called on shutdown and before the writer reads its own app history.
    public void Flush()
    {
        if (upsertApp == IntPtr.Zero || pending.Count == 0)
            return;
        Execute("BEGIN IMMEDIATE;");
        try
        {
            WritePending();
            Execute("COMMIT;");
        }
        catch
        {
            TryRollback();
            throw;
        }

        pending.Clear();
        lastFlush = Environment.TickCount64;
    }

    static double? D(string? text) => double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var value) ? value : null;

    // Bucket width grows with the range so a reply never exceeds about 1440 rows.
    public static int BucketMinutes(double hours) => Math.Max(1, (int)Math.Ceiling(hours * 60 / 1440));

    public HistoryPoint[] ReadSystem(DateTimeOffset since, int bucketMinutes = 1)
    {
        long width = Math.Clamp(bucketMinutes, 1, 1440) * 60000L;
        return Query($"SELECT (at/{width})*{width}, SUM(cpu*interval)/NULLIF(SUM(CASE WHEN cpu IS NOT NULL THEN interval ELSE 0 END),0), SUM(memory*interval)/NULLIF(SUM(CASE WHEN memory IS NOT NULL THEN interval ELSE 0 END),0), SUM(rx*interval)/NULLIF(SUM(CASE WHEN rx IS NOT NULL THEN interval ELSE 0 END),0), SUM(tx*interval)/NULLIF(SUM(CASE WHEN tx IS NOT NULL THEN interval ELSE 0 END),0),SUM(interval) FROM readings WHERE at>={since.ToUnixTimeMilliseconds()} GROUP BY at/{width} ORDER BY at/{width} LIMIT 10000;").Select(r => new HistoryPoint(long.Parse(r[0]!, CultureInfo.InvariantCulture), D(r[1]), D(r[2]), D(r[3]), D(r[4]), D(r[5]) ?? 0)).ToArray();
    }

    public AppHistory[] ReadApps(DateTimeOffset since, int limit = 1000)
    {
        Flush();
        return Query($"SELECT identity,name,SUM(cpu_sum)/NULLIF(SUM(cpu_observed),0),SUM(memory_sum)/NULLIF(SUM(observed),0),SUM(observed),SUM(cpu_observed),{(schema >= 3 ? "SUM(cpu_partial)" : "0")} FROM app_hours WHERE hour>={since.ToUnixTimeSeconds() / 3600} GROUP BY identity ORDER BY SUM(cpu_sum) DESC LIMIT {Math.Clamp(limit, 1, 1000)};").Select(r => new AppHistory(r[0]!, r[1]!, D(r[2]), D(r[3]), D(r[4]) ?? 0, D(r[5]) ?? 0, D(r[6]) ?? 0)).ToArray();
    }

    public void Dispose()
    {
        if (db != IntPtr.Zero && upsertApp != IntPtr.Zero)
        {
            try
            {
                Flush();
            }
            catch (IOException)
            {
                // Losing at most one flush interval of app usage is preferable to failing shutdown.
            }
        }

        foreach (var statement in new[] { insertReading, upsertApp })
            if (statement != IntPtr.Zero)
                sqlite3_finalize(statement);
        insertReading = upsertApp = IntPtr.Zero;
        if (db != IntPtr.Zero)
        {
            sqlite3_close(db);
            db = IntPtr.Zero;
        }
    }
}
