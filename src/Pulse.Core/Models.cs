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

    public static Settings Load() => Load(out _);

    // Reads settings.json; when it is damaged, falls back to settings.json.bak and then to defaults.
    // A damaged file is kept as settings.json.damaged so the next Save cannot overwrite the good backup with it.
    // notice describes what was recovered and is null when the file was readable or simply absent.
    public static Settings Load(out string? notice)
    {
        notice = null;
        string? failure = null;
        if (Read(SettingsFile, ref failure) is { } current)
            return current;
        if (failure is null)
            return new(); // First run: no file yet.
        var backup = Read(SettingsFile + ".bak", ref failure);
        try
        {
            File.Copy(SettingsFile, SettingsFile + ".damaged", true);
            if (backup is not null)
                File.Copy(SettingsFile + ".bak", SettingsFile, true);
            else
                File.Delete(SettingsFile);
        }
        catch (Exception e)when (e is IOException or UnauthorizedAccessException)
        {
            // Recovery is best effort; the reading below is still correct for this run.
        }

        notice = backup is not null ? $"Settings could not be read ({failure}); restored the previous saved settings from settings.json.bak. The damaged file was kept as settings.json.damaged." : $"Settings could not be read ({failure}) and no usable backup exists; default settings are in use. The damaged file was kept as settings.json.damaged.";
        lock (noticeGate)
            pendingNotice = notice;
        return backup ?? new();
    }

    static readonly object noticeGate = new();
    static string? pendingNotice;

    // Returns the last recovery notice once, so whichever component shows it first consumes it.
    public static string? TakeRecoveryNotice()
    {
        lock (noticeGate)
        {
            var notice = pendingNotice;
            pendingNotice = null;
            return notice;
        }
    }

    // Null with failure unset means the file does not exist; null with failure set means it exists but is unusable.
    static Settings? Read(string path, ref string? failure)
    {
        try
        {
            if (!File.Exists(path))
                return null;
            return JsonSerializer.Deserialize<Settings>(File.ReadAllText(path)) ?? throw new JsonException("file contains null");
        }
        catch (Exception e)when (e is IOException or JsonException or UnauthorizedAccessException or NotSupportedException)
        {
            failure ??= e is JsonException ? "invalid JSON" : e.Message;
            return null;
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
