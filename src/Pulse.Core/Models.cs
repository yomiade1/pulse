using System.Text.Json;
using System.Text.Json.Serialization;

namespace Pulse;
public record Metric(double? Value, string Unit, string Source, string Status = "available", DateTimeOffset? MeasuredAt = null);
public record ProcessRow(int Pid, [property: JsonNumberHandling(JsonNumberHandling.WriteAsString | JsonNumberHandling.AllowReadingFromString)] long Created, string Name, string? Path, double? Cpu, long? WorkingSet, long? PrivateBytes, int? Threads, string Status, ulong? ReadBytes = null, ulong? WriteBytes = null, double? IoRate = null);
// Cpu sums the members with a reading; CpuUnavailable counts members without one (new or exited processes).
// CpuPartial is true when Cpu is a lower bound because some members had no reading. Cpu is null only when no member had one.
public record AppRow(string Identity, string Name, double? Cpu, long? PrivateBytes, int Processes, int MemoryUnavailable = 0, int CpuUnavailable = 0)
{
    public bool CpuPartial => Cpu is not null && CpuUnavailable > 0;
}
public record Snapshot(Guid Id, DateTimeOffset At, double Interval, Metric Cpu, Metric MemoryUsed, Metric MemoryTotal, Metric Download, Metric Upload, Metric DiskFree, Metric DiskTotal, Metric Battery, string PowerState, ProcessRow[] Processes, AppRow[] Apps, string[] Issues, Metric? Gpu = null, Metric? DiskRead = null, Metric? DiskWrite = null, Metric[]? CoreCpu = null, bool WallClockDiscontinuity = false);
public record Settings(bool Integrations = false, int IntervalSeconds = 2, int RetentionDays = 7, string[]? ProjectRoots = null, bool DockerEnabled = false, bool AgentLogsEnabled = false, bool DetailedProcessAccess = false, string Theme = "System", bool ProjectArguments = false, bool Alerts = false);
public static class ProductInfo
{
    // Single source: <Version> in Directory.Build.props.
    public static string Version { get; } = typeof(ProductInfo).Assembly.GetCustomAttributes(typeof(System.Reflection.AssemblyInformationalVersionAttribute), false) is [System.Reflection.AssemblyInformationalVersionAttribute { InformationalVersion: { Length: > 0 } version }, ..] ? version : "0.0.0";
    public const int Protocol = 2;
}
public static class DataPaths
{
    public static string Root => Environment.GetEnvironmentVariable("PULSE_DATA_DIR")is { Length: > 0 } path && System.IO.Path.IsPathFullyQualified(path) ? path : System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "PulseWindows");
    public static string SettingsFile => System.IO.Path.Combine(Root, "settings.json");

    public static Settings Load()
    {
        try
        {
            return JsonSerializer.Deserialize<Settings>(File.ReadAllText(SettingsFile)) ?? new();
        }
        catch (Exception e)when (e is IOException or JsonException or UnauthorizedAccessException)
        {
            return new();
        }
    }

    public static void Save(Settings s)
    {
        Directory.CreateDirectory(Root);
        if (File.Exists(SettingsFile))
            File.Copy(SettingsFile, SettingsFile + ".bak", true);
        File.WriteAllText(SettingsFile + ".tmp", JsonSerializer.Serialize(s));
        File.Move(SettingsFile + ".tmp", SettingsFile, true);
    }
}

public static class Accounting
{
    public static double? Cpu(double previous, double current, double seconds, int cores) => seconds <= 0 || seconds > 15 || current < previous || cores < 1 ? null : Math.Clamp((current - previous) / seconds / cores * 100, 0, 100);
    public static double? Rate(long previous, long current, double seconds) => current < previous || seconds <= 0 || seconds > 15 ? null : (current - previous) / seconds;
    // App identity owner: executable path, or an isolated per-instance key when the path is unknown.
    public static string Identity(ProcessRow p) => p.Path is null ? $"unknown:{p.Pid}:{p.Created}" : p.Path.ToUpperInvariant();
    // Known CPU readings are summed; members without a reading are counted rather than blanking the whole app.
    public static AppRow[] Group(IEnumerable<ProcessRow> rows) => rows.GroupBy(Identity).Select(g => new AppRow(g.Key, g.First().Name, g.All(p => p.Cpu is null) ? null : g.Sum(p => p.Cpu ?? 0), g.All(p => p.PrivateBytes is null) ? null : g.Sum(p => p.PrivateBytes), g.Count(), g.Count(p => p.PrivateBytes is null), g.Count(p => p.Cpu is null))).OrderByDescending(a => a.Cpu ?? -1).ToArray();
}

public record SystemReading(Guid SnapshotId, DateTimeOffset At, double Interval, Metric Cpu, Metric MemoryUsed, Metric Download, Metric Upload);
