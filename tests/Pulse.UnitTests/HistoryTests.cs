namespace Pulse.UnitTests;

// History runs against a temporary SQLite file (winsqlite3 on Windows, the system SQLite elsewhere).
static class HistoryTests
{
    static string DbPath => Path.Combine(TempData.Directory, "history.db");
    static AppRow App(double? cpu, long? memory, int cpuUnavailable = 0) => new(@"C:\O'Reilly\app.exe", "fixture", cpu, memory, 1 + cpuUnavailable, 0, cpuUnavailable);
    static History Writer(TimeSpan? flush = null) => new(DbPath) { FlushInterval = flush ?? TimeSpan.Zero };

    [Test]
    static void AppAveragesAreTimeWeighted()
    {
        using var h = Writer();
        h.Append(Samples.Snapshot(Samples.At, 2, apps: [App(20, 100)]), 90);
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(4), 4, apps: [App(60, 200)]), 90);
        var all = h.ReadApps(Samples.At.AddMinutes(-1)).Single();
        Assert.Near(46.6666666667, all.AverageCpu, "CPU weighted by interval", 1e-6);
        Assert.Near(166.6666666667, all.AveragePrivateBytes, "memory weighted by interval", 1e-6);
        Assert.Near(6, all.CpuObservedSeconds, "observed CPU seconds");
    }

    [Test]
    static void IntervalsSplitAtUtcHourBoundaries()
    {
        using var h = Writer();
        // 01:00:01 with a 2 s interval starts at 00:59:59: 1 s in each hour.
        h.Append(Samples.Snapshot(Samples.At, 2, apps: [App(20, 100)]), 90);
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(4), 4, apps: [App(60, 200)]), 90);
        Assert.Near(52, h.ReadApps(Samples.At).Single().AverageCpu, "current hour only", 1e-6);
    }

    [Test]
    static void ClockDiscontinuityAddsNoCoverage()
    {
        using var h = Writer();
        h.Append(Samples.Snapshot(Samples.At, 2, apps: [App(20, 100)]), 90);
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(10), 2, apps: [App(20, 100)], discontinuity: true), 90);
        Assert.Near(2, h.ReadApps(Samples.At.AddMinutes(-1)).Single().CpuObservedSeconds, "gap excluded");
        Assert.Near(2, h.ReadSystem(Samples.At.AddMinutes(-1)).Sum(p => p.ObservedSeconds), "system coverage excludes gap");
    }

    // B3: partial app CPU is recorded with its coverage instead of being dropped.
    [Test]
    static void PartialCpuIsRecordedHonestly()
    {
        using var h = Writer();
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(10), 2, apps: [App(10, 100, cpuUnavailable: 1)]), 90);
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(12), 2, apps: [App(30, 100)]), 90);
        var app = h.ReadApps(Samples.At.AddMinutes(-1)).Single();
        Assert.Near(4, app.CpuObservedSeconds, "partial interval still observed");
        Assert.Near(2, app.CpuPartialSeconds, "partial share reported");
        Assert.Near(20, app.AverageCpu, "lower-bound average");
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(14), 2, apps: [App(null, 100, cpuUnavailable: 1)]), 90);
        Assert.Near(4, h.ReadApps(Samples.At.AddMinutes(-1)).Single().CpuObservedSeconds, "no reading adds no CPU coverage");
    }

    [Test]
    static void SystemBucketsAreTimeWeighted()
    {
        using var h = Writer();
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(10), 2, cpu: 10), 90);
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(16), 6, cpu: 50), 90);
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(18), 2, cpu: null), 90);
        var point = h.ReadSystem(Samples.At.AddMinutes(-1)).Single();
        Assert.Near(40, point.Cpu, "unknown CPU excluded from the weight");
        Assert.Near(10, point.ObservedSeconds, "every valid interval is observed");
    }

    [Test]
    static void BucketSizingKeepsRepliesNearFourteenHundredRows()
    {
        Assert.Equal(1, History.BucketMinutes(1), "1 hour");
        Assert.Equal(1, History.BucketMinutes(24), "24 hours");
        Assert.Equal(2, History.BucketMinutes(25), "25 hours");
        Assert.Equal(30, History.BucketMinutes(720), "30 days");
    }

    // B8: app usage is held in memory and written once per flush interval.
    [Test]
    static void AppUsageIsBatchedUntilTheFlushInterval()
    {
        using (var h = Writer(TimeSpan.FromHours(1)))
        {
            for (int i = 0; i < 5; i++)
                h.Append(Samples.Snapshot(Samples.At.AddSeconds(10 + 2 * i), 2, apps: [App(10, 100)]), 90);
            Assert.Equal(1, h.PendingApps, "one pending row per app and hour");
            using var reader = History.OpenReader(DbPath)!;
            Assert.Equal(0, reader.ReadApps(Samples.At.AddMinutes(-1)).Length, "nothing written before the flush");
            Assert.Near(10, reader.ReadSystem(Samples.At.AddMinutes(-1)).Sum(p => p.ObservedSeconds), "system readings are written each sample");
        }

        using var after = History.OpenReader(DbPath)!;
        Assert.Near(10, after.ReadApps(Samples.At.AddMinutes(-1)).Single().CpuObservedSeconds, "dispose flushes pending usage");
    }

    [Test]
    static void ReaderNeverCreatesADatabase()
    {
        Assert.Equal(null, History.OpenReader(DbPath), "missing file");
        Assert.True(!File.Exists(DbPath), "no file created");
    }

    [Test]
    static void FreshDatabaseIsAtCurrentSchema()
    {
        using (Writer())
        {
        }

        Assert.Equal(History.SchemaVersion, Sqlite.UserVersion(DbPath), "user_version");
    }

    // B9: a 0.2.0 (schema 2) database migrates in place and keeps its rows.
    [Test]
    static void SchemaTwoMigratesAndKeepsData()
    {
        Sqlite.Exec(DbPath, "CREATE TABLE readings(at INTEGER PRIMARY KEY,cpu REAL,memory REAL,rx REAL,tx REAL,interval REAL); CREATE TABLE app_hours(hour INTEGER,identity TEXT,name TEXT,cpu_sum REAL,cpu_observed REAL,memory_sum REAL,observed REAL,PRIMARY KEY(hour,identity)); " + $"INSERT INTO app_hours VALUES({Samples.At.ToUnixTimeSeconds() / 3600},'X','old',100,10,0,0); PRAGMA user_version=2;");
        using var h = Writer();
        Assert.Equal(History.SchemaVersion, Sqlite.UserVersion(DbPath), "migrated");
        var old = h.ReadApps(Samples.At.AddMinutes(-1)).Single();
        Assert.Near(10, old.AverageCpu, "existing row kept");
        Assert.Near(0, old.CpuPartialSeconds, "new column defaults to zero");
    }

    [Test]
    static void NewerSchemaIsRejectedWithoutChanges()
    {
        Sqlite.Exec(DbPath, $"CREATE TABLE marker(x); PRAGMA user_version={History.SchemaVersion + 1};");
        var e = Assert.Throws<HistoryException>(() => Writer().Dispose(), "newer schema");
        Assert.True(e.Newer && !e.Corrupt, "reported as newer, not corrupt");
        Assert.Equal(History.SchemaVersion + 1, Sqlite.UserVersion(DbPath), "not downgraded");
    }

    // B9: a damaged file is moved aside and a fresh database is started.
    [Test]
    static void CorruptDatabaseIsQuarantined()
    {
        File.WriteAllText(DbPath, "this is not a database, just some bytes that are long enough to look like a header....");
        Assert.True(Assert.Throws<HistoryException>(() => Writer().Dispose(), "direct open fails").Corrupt, "classified corrupt");
        using var h = History.OpenWriter(DbPath, out var quarantined, TimeSpan.Zero);
        Assert.True(quarantined is not null && File.Exists(quarantined), "damaged file kept: " + quarantined);
        Assert.True(File.ReadAllText(quarantined!).StartsWith("this is not", StringComparison.Ordinal), "original bytes preserved");
        h.Append(Samples.Snapshot(), 7);
        Assert.Equal(1, h.ReadSystem(Samples.At.AddMinutes(-1)).Length, "fresh database works");
    }

    [Test]
    static void HealthyDatabaseIsNotQuarantined()
    {
        using (Writer())
        {
        }

        using var h = History.OpenWriter(DbPath, out var quarantined);
        Assert.Equal(null, quarantined, "no quarantine");
    }

    [Test]
    static void RetentionPrunesOldReadings()
    {
        using var h = Writer();
        h.Append(Samples.Snapshot(Samples.At.AddDays(-10), 2), 7);
        h.Append(Samples.Snapshot(Samples.At, 2), 7);
        for (int i = 1; i < 30; i++)
            h.Append(Samples.Snapshot(Samples.At.AddSeconds(2 * i), 2), 7);
        h.Append(Samples.Snapshot(Samples.At.AddSeconds(100), 2), 7);
        Assert.Equal(0, h.ReadSystem(Samples.At.AddDays(-30)).Count(p => p.At < Samples.At.AddDays(-7).ToUnixTimeMilliseconds()), "readings older than retention removed");
    }

    [Test]
    static void HostHistoryReplyReportsMissingHistory()
    {
        var reply = System.Text.Json.JsonSerializer.SerializeToElement(MonitorHost.ReadHistory(24));
        Assert.Equal("No history recorded yet", reply.GetProperty("coverage").GetString(), "coverage text");
        Assert.Equal(0, reply.GetProperty("system").GetArrayLength(), "no rows");
    }
}

// Minimal direct SQLite access for building fixture databases.
static class Sqlite
{
    [System.Runtime.InteropServices.DllImport("winsqlite3.dll")]
    static extern int sqlite3_open([System.Runtime.InteropServices.MarshalAs(System.Runtime.InteropServices.UnmanagedType.LPUTF8Str)] string path, out IntPtr db);
    [System.Runtime.InteropServices.DllImport("winsqlite3.dll")]
    static extern int sqlite3_exec(IntPtr db, [System.Runtime.InteropServices.MarshalAs(System.Runtime.InteropServices.UnmanagedType.LPUTF8Str)] string sql, Callback? callback, IntPtr arg, IntPtr error);
    [System.Runtime.InteropServices.DllImport("winsqlite3.dll")]
    static extern int sqlite3_close(IntPtr db);
    delegate int Callback(IntPtr arg, int count, IntPtr values, IntPtr names);

    public static void Exec(string path, string sql)
    {
        if (sqlite3_open(path, out var db) != 0)
            throw new IOException("open " + path);
        try
        {
            if (sqlite3_exec(db, sql, null, IntPtr.Zero, IntPtr.Zero) != 0)
                throw new IOException("exec failed: " + sql);
        }
        finally
        {
            sqlite3_close(db);
        }
    }

    public static int UserVersion(string path)
    {
        if (sqlite3_open(path, out var db) != 0)
            throw new IOException("open " + path);
        try
        {
            int version = -1;
            Callback callback = (_, _, values, _) =>
            {
                version = int.Parse(System.Runtime.InteropServices.Marshal.PtrToStringUTF8(System.Runtime.InteropServices.Marshal.ReadIntPtr(values))!, System.Globalization.CultureInfo.InvariantCulture);
                return 0;
            };
            sqlite3_exec(db, "PRAGMA user_version;", callback, IntPtr.Zero, IntPtr.Zero);
            GC.KeepAlive(callback);
            return version;
        }
        finally
        {
            sqlite3_close(db);
        }
    }
}
