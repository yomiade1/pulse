using System.Collections.Concurrent;

namespace Pulse;
// Owns all sampling, persistence and shared-client state independently of desktop visibility.
public sealed class MonitorHost : IAsyncDisposable
{
    readonly CancellationTokenSource stop = new();
    readonly ConcurrentQueue<SystemReading> recent = new();
    readonly ConcurrentDictionary<string, string> failures = new();
    readonly ThresholdMonitor thresholds = new();
    Snapshot? current;
    Settings settings;
    PortInventory? ports;
    ContainerInventory? containers;
    AgentInventory? agents;
    ProjectInventory? projects;
    Task? sampling, ipc, optional;
    readonly SemaphoreSlim settingsChanged = new(0);
    // History retries back off from 5 seconds to 10 minutes instead of reopening on every sample (B9).
    readonly Backoff historyRetry = new(TimeSpan.FromSeconds(5), TimeSpan.FromMinutes(10));
    public static readonly TimeSpan ShutdownTimeout = TimeSpan.FromSeconds(3);

    // Current health problems by source (collector, history, discovery, ipc); cleared when that source recovers.
    public string? Failure => failures.IsEmpty ? null : string.Join("; ", failures.OrderBy(f => f.Key).Select(f => f.Value));

    void Report(string source, string message)
    {
        failures[source] = message;
        Failed?.Invoke(message);
    }

    void Recovered(string source)
    {
        if (failures.TryRemove(source, out _))
            Failed?.Invoke(Failure ?? "");
    }

    public static string HistoryPath => System.IO.Path.Combine(DataPaths.Root, "history.db");
    public Snapshot? Current => Volatile.Read(ref current);
    public Settings Settings => Volatile.Read(ref settings);
    public PortInventory? Ports => Volatile.Read(ref ports);
    public ContainerInventory? Containers => Volatile.Read(ref containers);
    public AgentInventory? Agents => Volatile.Read(ref agents);
    public ProjectInventory? Projects => Volatile.Read(ref projects);
    public SystemReading[] Recent => recent.ToArray();

    public event Action<Snapshot>? Updated;
    // Empty message means every source has recovered.
    public event Action<string>? Failed;
    public event Action<Alert>? Alerted;
    // One-time messages the user should see once (recovered settings, quarantined history); not a lasting health state.
    public event Action<string>? Notice;
    // Set when settings had to be recovered at startup; shown by the desktop once it is ready.
    public string? StartupNotice { get; }

    public MonitorHost()
    {
        settings = DataPaths.Load();
        StartupNotice = DataPaths.TakeRecoveryNotice();
        if (StartupNotice is not null)
            failures["settings"] = StartupNotice;
    }

    void Notify(string message)
    {
        ErrorLog.Note(message);
        Notice?.Invoke(message);
    }

    public void Configure(Settings value)
    {
        DataPaths.Save(value);
        Volatile.Write(ref settings, value);
        Recovered("settings");
        settingsChanged.Release();
        Volatile.Write(ref projects, null);
        Volatile.Write(ref agents, null);
        Volatile.Write(ref containers, null);
    }

    public void Start()
    {
        if (sampling is not null)
            throw new InvalidOperationException("Host already started");
        sampling = Task.Run(SampleLoop);
        ipc = Task.Run(IpcLoop);
        optional = Task.Run(OptionalLoop);
    }

    // The pipe exists only while integrations are enabled (S4); it is created and removed as settings change.
    async Task IpcLoop()
    {
        var endpoints = new IpcEndpoints(() => Current, () => Settings.Integrations)
        {
            DetailedAccess = () => Settings.DetailedProcessAccess,
            Health = () => Failure,
            Extra = Query,
            Report = (context, e) =>
            {
                ErrorLog.Write(context, e);
                Report("ipc", context + ": " + e.Message);
            }
        };
        while (!stop.IsCancellationRequested)
        {
            if (!Settings.Integrations)
            {
                Recovered("ipc");
                await WaitForSettings();
                continue;
            }

            using var serving = CancellationTokenSource.CreateLinkedTokenSource(stop.Token);
            var server = Ipc.Serve(endpoints, serving.Token);
            while (!stop.IsCancellationRequested && Settings.Integrations && !server.IsCompleted)
                await WaitForSettings();
            serving.Cancel();
            try
            {
                await server;
            }
            catch (OperationCanceledException)
            {
            }
            catch (Exception e)
            {
                ErrorLog.Write("IPC server stopped", e);
                Report("ipc", "Local integration server stopped: " + e.Message);
                await WaitForSettings();
            }
        }
    }

    // Returns when settings change, after a short poll interval, or on shutdown.
    async Task WaitForSettings()
    {
        try
        {
            await settingsChanged.WaitAsync(TimeSpan.FromSeconds(2), stop.Token);
        }
        catch (OperationCanceledException)
        {
        }
    }

    async Task SampleLoop()
    {
        Collector? collector = null;
        History? history = null;
        int cycle = 0, consecutiveFailures = 0;
        try
        {
            await Supervisor.Run("collector", token =>
            {
                // A collector that keeps failing is rebuilt so PDH/query handles are reacquired.
                if (consecutiveFailures >= 3)
                {
                    collector?.Dispose();
                    collector = null;
                    consecutiveFailures = 0;
                }

                collector ??= new Collector();
                Snapshot s;
                try
                {
                    s = collector.Sample();
                }
                catch
                {
                    consecutiveFailures++;
                    throw;
                }

                consecutiveFailures = 0;
                Recovered("collector");
                if (cycle++ % 5 == 0)
                {
                    try
                    {
                        Volatile.Write(ref ports, Pulse.Ports.Read(s.Processes));
                        Recovered("ports");
                    }
                    catch (Exception e)when (e is not OperationCanceledException)
                    {
                        Report("ports", "Port inventory failed: " + e.Message);
                    }
                }

                Volatile.Write(ref current, s);
                recent.Enqueue(new(s.Id, s.At, s.Interval, s.Cpu, s.MemoryUsed, s.Download, s.Upload));
                while (recent.Count > 1800)
                    recent.TryDequeue(out _);
                if (historyRetry.Ready(DateTimeOffset.UtcNow))
                    history = RecordHistory(history, s);

                foreach (var alert in thresholds.Observe(s))
                    Alerted?.Invoke(alert);
                Updated?.Invoke(s);
                return Task.CompletedTask;
            }, () => TimeSpan.FromSeconds(Math.Clamp(Settings.IntervalSeconds, 1, 10)), (_, e) => Report("collector", "Collector failed (retrying): " + e.Message), stop.Token);
        }
        finally
        {
            history?.Dispose();
            collector?.Dispose();
        }
    }

    // One history attempt. Corrupt files are quarantined and replaced; other failures back off; a newer schema pauses recording.
    History? RecordHistory(History? history, Snapshot s)
    {
        var now = DateTimeOffset.UtcNow;
        try
        {
            if (history is null)
            {
                history = History.OpenWriter(HistoryPath, out var quarantined);
                if (quarantined is not null)
                    Notify($"The history database was damaged. It was moved to {quarantined} and a new history was started.");
            }

            history.Append(s, Settings.RetentionDays);
            historyRetry.Succeed();
            Recovered("history");
            return history;
        }
        catch (HistoryException e)when (e.Newer)
        {
            history?.Dispose();
            historyRetry.Defer(now, TimeSpan.FromHours(1));
            Report("history", "History was recorded by a newer Pulse version; recording is paused so that data is not changed. Update Pulse to resume.");
            return null;
        }
        catch (HistoryException e)when (e.Corrupt && history is not null)
        {
            // Damage found while writing: close the handle so the file can be moved, then start fresh on the next sample.
            history.Dispose();
            try
            {
                string moved = History.Quarantine(HistoryPath);
                Notify($"The history database was damaged ({e.Message}). It was moved to {moved} and a new history was started.");
            }
            catch (Exception move)when (move is IOException or UnauthorizedAccessException)
            {
                Report("history", $"History is damaged and could not be moved aside (retrying in {historyRetry.Fail(now).TotalSeconds:0} s): {move.Message}");
            }

            return null;
        }
        catch (Exception e)when (e is IOException or UnauthorizedAccessException)
        {
            history?.Dispose();
            var delay = historyRetry.Fail(now);
            Report("history", $"History unavailable (retrying in {delay.TotalSeconds:0} s): {e.Message}");
            return null;
        }
    }

    async Task OptionalLoop()
    {
        // Each provider is isolated: one failing source neither stops the loop nor blanks the others.
        async Task<T?> Provide<T>(string source, Func<Task<T?>> read)
            where T : class
        {
            try
            {
                var value = await read();
                Recovered(source);
                return value;
            }
            catch (Exception e)when (e is not OperationCanceledException || !stop.IsCancellationRequested)
            {
                Report(source, source + " discovery failed (retrying): " + e.Message);
                return null;
            }
        }

        await Supervisor.Run("discovery", async ct =>
        {
            var configuration = Settings;
            var projectData = await Provide("projects", () => Task.FromResult(Current is { } s ? Pulse.Projects.Read(configuration.ProjectRoots ?? [], s.Processes, configuration.ProjectArguments) : null));
            var agentData = configuration.AgentLogsEnabled ? await Provide("agents", () => Task.FromResult<AgentInventory?>(Pulse.Agents.Read())) : null;
            var containerData = configuration.DockerEnabled ? await Provide("containers", async () => (ContainerInventory?)await Docker.Read(ct)) : null;
            if (ReferenceEquals(configuration, Settings))
            {
                Volatile.Write(ref projects, projectData);
                Volatile.Write(ref agents, agentData);
                Volatile.Write(ref containers, containerData);
            }
        }, () => TimeSpan.FromSeconds(10), (_, e) => Report("discovery", "Optional discovery failed (retrying): " + e.Message), stop.Token);
    }

    public async Task<object?> Query(string operation, Arguments args, CancellationToken ct) => operation switch
    {
        "ports" => Ports is { } p ? Ipc.Ports(p, args) : new
        {
            status = "warming up"
        },
        "containers" => Settings.DockerEnabled ? Containers ?? (object)new
        {
            status = "connecting"
        }

        : new
        {
            status = "disabled",
            message = "Enable Docker Desktop discovery in desktop Settings"
        },
        "projects" => Projects ?? (object)new
        {
            status = "warming up"
        },
        "awake" => await WakeDiagnostics.Read(ct),
        "agents" => Settings.AgentLogsEnabled ? Agents ?? (object)new
        {
            status = "warming up"
        }

        : new
        {
            status = "disabled",
            message = "Enable opt-in local session metadata reading in desktop Settings"
        },
        "history" => ReadHistory((int)(args.Integer("hours") ?? 24)),
        "insights" => Insights(Current),
        _ => null
    };

    public static object ReadHistory(int hours)
    {
        int bucket = History.BucketMinutes(hours);
        var since = DateTimeOffset.UtcNow.AddHours(-hours);
        using var history = History.OpenReader(HistoryPath);
        return new
        {
            hours,
            bucketMinutes = bucket,
            system = history?.ReadSystem(since, bucket) ?? [],
            apps = history?.ReadApps(since, 100) ?? [],
            coverage = history is null ? "No history recorded yet" : $"UTC {bucket}-minute system buckets; app selection includes whole intersecting UTC hours; top 100 apps by CPU time"
        };
    }

    public string[] Insights(Snapshot? s) => thresholds.Describe(s);

    // Shutdown is bounded (B13): a loop stuck in a provider is abandoned after ShutdownTimeout and logged.
    public async ValueTask DisposeAsync()
    {
        stop.Cancel();
        string[] names = ["sampling", "ipc", "discovery"];
        int[] stuck = await Shutdown.WaitAll([sampling, ipc, optional], ShutdownTimeout, ErrorLog.Write);
        if (stuck.Length > 0)
        {
            ErrorLog.Write("Shutdown timed out", new TimeoutException("Did not stop within " + ShutdownTimeout.TotalSeconds + " s: " + string.Join(", ", stuck.Select(i => names[i]))));
            return; // The abandoned loops still observe the token, so it is not disposed.
        }

        stop.Dispose();
        settingsChanged.Dispose();
    }
}
