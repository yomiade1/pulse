namespace Pulse.UnitTests;

// Synthetic collector records. Values are arbitrary but every field is populated so serialization covers each shape.
static class Samples
{
    public static readonly DateTimeOffset At = DateTimeOffset.Parse("2026-01-01T01:00:01Z", System.Globalization.CultureInfo.InvariantCulture);

    public static ProcessRow Process(int pid, string? path, double? cpu = 1, long? privateBytes = 20, long created = 638_000_000_000_000_000, string name = "app") => new(pid, created + pid, name, path, cpu, 10, privateBytes, 1, "available", 100, 200, 3.5);

    public static Metric Metric(double? value, string unit = "%") => new(value, unit, "fixture", value is null ? "unavailable" : "available", value is null ? null : At);

    public static Snapshot Snapshot(DateTimeOffset? at = null, double interval = 2, double? cpu = 12.5, AppRow[]? apps = null, ProcessRow[]? processes = null, bool discontinuity = false)
    {
        processes ??= [Process(100, @"C:\Tools\app.exe"), Process(101, @"C:\Tools\app.exe", cpu: null), Process(102, null, privateBytes: null)];
        return new(Guid.Parse("11111111-2222-3333-4444-555555555555"), at ?? At, interval, Metric(cpu), Metric(8e9, "bytes"), Metric(16e9, "bytes"), Metric(1000, "bytes/s"), Metric(500, "bytes/s"), Metric(2e11, "bytes"), Metric(5e11, "bytes"), Metric(null), "AC", processes, apps ?? Accounting.Group(processes), ["fixture issue"], Metric(3), Metric(10, "bytes/s"), Metric(20, "bytes/s"), [Metric(10), Metric(null)], discontinuity);
    }
}
