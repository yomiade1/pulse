using System.Text;

namespace Pulse;

// Bounded local error log shared by the desktop and host. Rotates once at 1 MiB.
public static class ErrorLog
{
    static readonly object gate = new();
    public static string PathName => System.IO.Path.Combine(DataPaths.Root, "error.log");

    public static void Write(string context, Exception error) => Append($"{DateTimeOffset.UtcNow:O} {context}{Environment.NewLine}{error}{Environment.NewLine}");

    // Records a recovered condition that has no exception (for example, a quarantined file).
    public static void Note(string message) => Append($"{DateTimeOffset.UtcNow:O} {message}{Environment.NewLine}");

    static void Append(string text)
    {
        try
        {
            lock (gate)
            {
                Directory.CreateDirectory(DataPaths.Root);
                if (File.Exists(PathName) && new FileInfo(PathName).Length > 1024 * 1024)
                    File.Move(PathName, PathName + ".1", true);
                File.AppendAllText(PathName, text);
            }
        }
        catch (Exception e)when (e is IOException or UnauthorizedAccessException)
        {
            // Logging must never take down the monitor.
        }
    }
}

public static class Csv
{
    // Quotes every field and neutralizes spreadsheet formula prefixes; process names and paths are chosen by arbitrary local programs.
    public static string Field(string? value)
    {
        string text = value ?? "";
        if (text.Length > 0 && text[0] is '=' or '+' or '-' or '@' or '\t' or '\r' && !double.TryParse(text, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out _))
            text = "'" + text;
        return "\"" + text.Replace("\"", "\"\"") + "\"";
    }

    public static string Row(IEnumerable<string?> values) => string.Join(",", values.Select(Field));
}

public static class Supervisor
{
    // Runs one iteration at a time until cancelled. A failed iteration is reported and retried after the delay;
    // it never ends the loop. onSuccess runs after each completed iteration so callers can clear stale failures.
    public static async Task Run(string name, Func<CancellationToken, Task> iteration, Func<TimeSpan> delay, Action<string, Exception> report, CancellationToken ct, Action? onSuccess = null)
    {
        while (!ct.IsCancellationRequested)
        {
            try
            {
                await iteration(ct);
                onSuccess?.Invoke();
            }
            catch (OperationCanceledException)when (ct.IsCancellationRequested)
            {
                break;
            }
            catch (Exception e)
            {
                report(name, e);
            }

            try
            {
                await Task.Delay(delay(), ct);
            }
            catch (OperationCanceledException)
            {
                break;
            }
        }
    }
}

public record Alert(string Kind, string Title, string Message);

// Sustained threshold classification with per-kind cooldown. Only observed interval time counts toward duration.
public sealed class ThresholdMonitor
{
    public static readonly TimeSpan Sustain = TimeSpan.FromMinutes(2), Cooldown = TimeSpan.FromMinutes(30);
    readonly Dictionary<string, double> sustained = new();
    readonly Dictionary<string, DateTimeOffset> lastAlert = new();
    readonly object gate = new();

    public double SustainedSeconds(string kind)
    {
        lock (gate)
            return sustained.GetValueOrDefault(kind);
    }

    public Alert[] Observe(Snapshot s)
    {
        lock (gate)
            return ObserveLocked(s);
    }

    Alert[] ObserveLocked(Snapshot s)
    {
        bool valid = !s.WallClockDiscontinuity && s.Interval > 0 && s.Interval <= 15;
        var raised = new List<Alert>();
        void Track(string kind, bool? over, string title, Func<double, string> message)
        {
            if (over != true || !valid)
            {
                // Unknown readings or gaps break the run; they are not counted as either side of the threshold.
                sustained[kind] = 0;
                return;
            }

            double seconds = sustained[kind] = sustained.GetValueOrDefault(kind) + s.Interval;
            if (seconds >= Sustain.TotalSeconds && (!lastAlert.TryGetValue(kind, out var at) || s.At - at >= Cooldown))
            {
                lastAlert[kind] = s.At;
                raised.Add(new(kind, title, message(seconds)));
            }
        }

        Track("cpu", s.Cpu.Value is { } cpu ? cpu > 85 : null, "Sustained high CPU", t => $"Machine CPU has stayed above 85% for {t / 60:0} minutes.");
        Track("memory", s.MemoryUsed.Value is { } used && s.MemoryTotal.Value is > 0 and { } total ? used / total > 0.9 : null, "Sustained high memory", t => $"Over 90% of physical memory has been in use for {t / 60:0} minutes.");
        Track("disk", s.DiskFree.Value is { } free ? free < 10L * 1024 * 1024 * 1024 : null, "Low disk space", _ => "The system volume has less than 10 GB available.");
        return raised.ToArray();
    }

    public string[] Describe(Snapshot? s)
    {
        if (s is null)
            return [];
        var messages = new List<string>();
        if (s.Cpu.Value > 85)
            messages.Add(SustainedSeconds("cpu") >= Sustain.TotalSeconds ? $"CPU has stayed above 85% for {SustainedSeconds("cpu"):0} observed seconds; inspect contributors." : "CPU exceeded 85% in the current interval; not yet sustained.");
        if (s.MemoryTotal.Value > 0 && s.MemoryUsed.Value / s.MemoryTotal.Value > 0.9)
            messages.Add(SustainedSeconds("memory") >= Sustain.TotalSeconds ? $"Over 90% physical memory in use for {SustainedSeconds("memory"):0} observed seconds." : "Over 90% physical memory is in use.");
        if (s.DiskFree.Value < 10L * 1024 * 1024 * 1024)
            messages.Add("System volume has less than 10 GB available.");
        return messages.ToArray();
    }
}
