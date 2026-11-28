namespace Pulse;

// Exponential retry delay. Ready says whether the next attempt is due; Fail doubles the delay up to Maximum.
public sealed class Backoff(TimeSpan initial, TimeSpan maximum)
{
    DateTimeOffset due = DateTimeOffset.MinValue;
    public int Failures { get; private set; }
    public TimeSpan Initial => initial;
    public TimeSpan Maximum => maximum;
    public bool Ready(DateTimeOffset now) => now >= due;

    public TimeSpan Delay(int failures) => failures <= 0 ? TimeSpan.Zero : TimeSpan.FromTicks(Math.Min(maximum.Ticks, initial.Ticks * (1L << Math.Min(failures - 1, 30))));

    public TimeSpan Fail(DateTimeOffset now)
    {
        var delay = Delay(++Failures);
        due = now + delay;
        return delay;
    }

    // Defers the next attempt by a fixed time without counting a failure (for example, a newer schema).
    public void Defer(DateTimeOffset now, TimeSpan delay) => due = now + delay;

    public void Succeed()
    {
        Failures = 0;
        due = DateTimeOffset.MinValue;
    }
}

// Decides whether a user-facing notice should be shown. The same message is shown at most once per Repeat;
// any notice at most once per Spacing. Suppressed notices are counted so the next shown one can say so.
public sealed class NoticeGate(TimeSpan repeat, TimeSpan spacing)
{
    readonly Dictionary<string, DateTimeOffset> shown = new();
    readonly object gate = new();
    DateTimeOffset last = DateTimeOffset.MinValue;
    int suppressed;

    public NoticeGate() : this(TimeSpan.FromMinutes(10), TimeSpan.FromSeconds(30))
    {
    }

    // Returns true when the notice should be shown; suppressedSince is how many were held back since the last one shown.
    public bool Admit(string key, DateTimeOffset now, out int suppressedSince)
    {
        lock (gate)
        {
            suppressedSince = 0;
            if (shown.TryGetValue(key, out var at) && now - at < repeat || now - last < spacing)
            {
                suppressed++;
                return false;
            }

            if (shown.Count > 256)
                foreach (var old in shown.Where(p => now - p.Value >= repeat).Select(p => p.Key).ToArray())
                    shown.Remove(old);
            shown[key] = last = now;
            suppressedSince = suppressed;
            suppressed = 0;
            return true;
        }
    }
}

public static class Shutdown
{
    // Waits for the tasks up to the timeout. Returns the indexes of tasks that had not finished; their faults are logged.
    public static async Task<int[]> WaitAll(IReadOnlyList<Task?> tasks, TimeSpan timeout, Action<string, Exception>? report = null)
    {
        var pending = tasks.Where(t => t is not null).Select(t => t!).ToArray();
        await Task.WhenAny(Task.WhenAll(pending), Task.Delay(timeout)).ConfigureAwait(false);
        var unfinished = new List<int>();
        for (int i = 0; i < tasks.Count; i++)
        {
            if (tasks[i] is not { } task)
                continue;
            if (!task.IsCompleted)
                unfinished.Add(i);
            else if (task.IsFaulted && task.Exception is { } e && e.InnerExceptions.Any(x => x is not OperationCanceledException))
                report?.Invoke("Host task faulted during shutdown", e);
        }

        return unfinished.ToArray();
    }
}
