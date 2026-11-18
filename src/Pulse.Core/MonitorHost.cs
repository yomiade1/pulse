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
    public MonitorHost()
    {
        settings = DataPaths.Load();
    }

    public void Configure(Settings value)
    {
        DataPaths.Save(value);
        Volatile.Write(ref settings, value);
        Volatile.Write(ref projects, null);
        Volatile.Write(ref agents, null);
        Volatile.Write(ref containers, null);
    }

    public void Start()
    {
        if (sampling is not null)
            throw new InvalidOperationException("Host already started");
        sampling = Task.Run(SampleLoop);
        ipc = Task.Run(() => Ipc.Serve(new IpcEndpoints(() => Current, () => Settings.Integrations)
        {
            DetailedAccess = () => Settings.DetailedProcessAccess,
            Health = () => Failure,
            Extra = Query,
            Report = (context, e) =>
            {
                ErrorLog.Write(context, e);
                Report("ipc", context + ": " + e.Message);
            }
        }, stop.Token));
        optional = Task.Run(OptionalLoop);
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
                try
                {
                    history ??= new History(HistoryPath);
                    history.Append(s, Settings.RetentionDays);
                    Recovered("history");
                }
                catch (IOException e)
                {
                    Report("history", "History unavailable: " + e.Message);
                    history?.Dispose();
                    history = null;
                }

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

    public async ValueTask DisposeAsync()
    {
        stop.Cancel();
        foreach (var task in new[] { sampling, ipc, optional })
        {
            if (task is null)
                continue;
            try
            {
                await task;
            }
            catch (OperationCanceledException)
            {
            }
            catch (Exception e)
            {
                // Shutdown must complete even if a loop faulted; keep the evidence.
                ErrorLog.Write("Host task faulted during shutdown", e);
            }
        }

        stop.Dispose();
    }
}
