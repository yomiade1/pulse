using System.Globalization;
using System.Runtime.InteropServices;

namespace Pulse;
public record HistoryPoint(long At, double? Cpu, double? Memory, double? Download, double? Upload, double ObservedSeconds);
public record AppHistory(string Identity, string Name, double? AverageCpu, double? AveragePrivateBytes, double MemoryObservedSeconds, double CpuObservedSeconds);
public sealed class History : IDisposable
{
    const int SchemaVersion = 2, Row = 100, Done = 101, OpenReadOnly = 0x1, OpenReadWrite = 0x2, OpenCreate = 0x4;
    static readonly IntPtr Transient = new(-1);
    IntPtr db, insertReading, upsertApp;
    int writes;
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

    // Writer: owns schema creation and migration. Only the sampling host should construct one.
    public History(string path) : this(path, false)
    {
    }

    History(string path, bool readOnly)
    {
        if (!readOnly)
            Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path)!);
        if (sqlite3_open_v2(path, out db, readOnly ? OpenReadOnly : OpenReadWrite | OpenCreate, IntPtr.Zero) != 0)
        {
            Dispose();
            throw new IOException("Cannot open history database");
        }

        try
        {
            sqlite3_busy_timeout(db, 1000);
            int version = int.Parse(Query("PRAGMA user_version;")[0][0]!, CultureInfo.InvariantCulture);
            if (version > SchemaVersion)
                throw new IOException("History schema is newer than this application");
            if (readOnly)
                return;
            // WAL with synchronous=NORMAL stays crash-consistent; it avoids an fsync on every sample.
            Execute($"PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; CREATE TABLE IF NOT EXISTS readings(at INTEGER PRIMARY KEY,cpu REAL,memory REAL,rx REAL,tx REAL,interval REAL); CREATE TABLE IF NOT EXISTS app_hours(hour INTEGER,identity TEXT,name TEXT,cpu_sum REAL,cpu_observed REAL,memory_sum REAL,observed REAL,PRIMARY KEY(hour,identity)); PRAGMA user_version={SchemaVersion};");
            insertReading = Prepare("INSERT OR REPLACE INTO readings VALUES(?1,?2,?3,?4,?5,?6);");
            upsertApp = Prepare("INSERT INTO app_hours VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(hour,identity) DO UPDATE SET name=excluded.name,cpu_sum=cpu_sum+excluded.cpu_sum,cpu_observed=cpu_observed+excluded.cpu_observed,memory_sum=memory_sum+excluded.memory_sum,observed=observed+excluded.observed;");
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    // Reader: never creates, migrates or writes. Returns null when no history has been recorded yet.
    public static History? OpenReader(string path) => File.Exists(path) ? new History(path, true) : null;

    string Error() => Marshal.PtrToStringUTF8(sqlite3_errmsg(db)) ?? "SQLite error";

    IntPtr Prepare(string sql)
    {
        if (sqlite3_prepare_v2(db, sql, -1, out var statement, IntPtr.Zero) != 0)
            throw new IOException(Error());
        return statement;
    }

    void Execute(string sql, RowCallback? callback = null)
    {
        if (sqlite3_exec(db, sql, callback, IntPtr.Zero, out var error) != 0)
        {
            string message = Marshal.PtrToStringUTF8(error) ?? "SQLite error";
            sqlite3_free(error);
            throw new IOException(message);
        }

        GC.KeepAlive(callback);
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
            throw new IOException(Error());
    }

    void Bind(IntPtr statement, int index, long value)
    {
        if (sqlite3_bind_int64(statement, index, value) != 0)
            throw new IOException(Error());
    }

    void Bind(IntPtr statement, int index, string value)
    {
        if (sqlite3_bind_text(statement, index, value, -1, Transient) != 0)
            throw new IOException(Error());
    }

    void Step(IntPtr statement)
    {
        int code = sqlite3_step(statement);
        sqlite3_reset(statement);
        if (code != Done)
            throw new IOException(Error());
    }

    public void Append(Snapshot s, int days)
    {
        if (insertReading == IntPtr.Zero)
            throw new InvalidOperationException("History reader cannot append");
        bool valid = !s.WallClockDiscontinuity && s.Interval > 0 && s.Interval <= 15;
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
                        double? privateValue = a.MemoryUnavailable == 0 ? a.PrivateBytes : null;
                        Bind(upsertApp, 1, hour);
                        Bind(upsertApp, 2, a.Identity);
                        Bind(upsertApp, 3, a.Name);
                        Bind(upsertApp, 4, a.Cpu.GetValueOrDefault() * seconds);
                        Bind(upsertApp, 5, a.Cpu.HasValue ? seconds : 0);
                        Bind(upsertApp, 6, privateValue.GetValueOrDefault() * seconds);
                        Bind(upsertApp, 7, privateValue.HasValue ? seconds : 0);
                        Step(upsertApp);
                    }

                    start = end;
                }
            }

            if (writes++ % 30 == 0)
            {
                long cutoff = s.At.AddDays(-Math.Clamp(days, 1, 90)).ToUnixTimeMilliseconds();
                Execute($"DELETE FROM readings WHERE at IN (SELECT at FROM readings WHERE at<{cutoff} LIMIT 2000);DELETE FROM app_hours WHERE hour<{cutoff / 3600000};");
            }

            Execute("COMMIT;");
        }
        catch
        {
            try
            {
                Execute("ROLLBACK;");
            }
            catch (IOException)
            {
            }

            throw;
        }
    }

    static double? D(string? text) => double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var value) ? value : null;

    // Bucket width grows with the range so a reply never exceeds about 1440 rows.
    public static int BucketMinutes(double hours) => Math.Max(1, (int)Math.Ceiling(hours * 60 / 1440));

    public HistoryPoint[] ReadSystem(DateTimeOffset since, int bucketMinutes = 1)
    {
        long width = Math.Clamp(bucketMinutes, 1, 1440) * 60000L;
        return Query($"SELECT (at/{width})*{width}, SUM(cpu*interval)/NULLIF(SUM(CASE WHEN cpu IS NOT NULL THEN interval ELSE 0 END),0), SUM(memory*interval)/NULLIF(SUM(CASE WHEN memory IS NOT NULL THEN interval ELSE 0 END),0), SUM(rx*interval)/NULLIF(SUM(CASE WHEN rx IS NOT NULL THEN interval ELSE 0 END),0), SUM(tx*interval)/NULLIF(SUM(CASE WHEN tx IS NOT NULL THEN interval ELSE 0 END),0),SUM(interval) FROM readings WHERE at>={since.ToUnixTimeMilliseconds()} GROUP BY at/{width} ORDER BY at/{width} LIMIT 10000;").Select(r => new HistoryPoint(long.Parse(r[0]!, CultureInfo.InvariantCulture), D(r[1]), D(r[2]), D(r[3]), D(r[4]), D(r[5]) ?? 0)).ToArray();
    }

    public AppHistory[] ReadApps(DateTimeOffset since, int limit = 1000) => Query($"SELECT identity,name,SUM(cpu_sum)/NULLIF(SUM(cpu_observed),0),SUM(memory_sum)/NULLIF(SUM(observed),0),SUM(observed),SUM(cpu_observed) FROM app_hours WHERE hour>={since.ToUnixTimeSeconds() / 3600} GROUP BY identity ORDER BY SUM(cpu_sum) DESC LIMIT {Math.Clamp(limit, 1, 1000)};").Select(r => new AppHistory(r[0]!, r[1]!, D(r[2]), D(r[3]), D(r[4]) ?? 0, D(r[5]) ?? 0)).ToArray();

    public void Dispose()
    {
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
