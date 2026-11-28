using Pulse;
using System.Text.Json;

if (args is ["--wait-child"])
{
    Console.WriteLine("ready");
    await Console.In.ReadLineAsync();
    return;
}

if (args is ["--serve-stdio"])
{
    // Parity mode for the Rust host comparison (crates/pulse-conformance, pulse-parity): an in-process host
    // answers protocol request lines from stdin, one reply line each, until stdin closes. No pipe is created.
    await using var parityHost = new MonitorHost();
    parityHost.Start();
    var endpoints = new IpcEndpoints(() => parityHost.Current, () => true) { DetailedAccess = () => false, Health = () => parityHost.Failure, Extra = parityHost.Query };
    string? request;
    while ((request = await Console.In.ReadLineAsync()) is not null)
    {
        var reply = await Ipc.Answer(request, endpoints, CancellationToken.None);
        Console.Out.WriteLine(JsonSerializer.Serialize(reply));
        Console.Out.Flush();
    }

    return;
}

try
{
    if (args is ["--simulate-failure"])
        throw new InvalidOperationException("Intentional test-runner failure; reported without a crash dialog.");
    Pulse.Tests.ProviderFixtures.Run();
    if (args is ["--provider-fixtures"])
        return;
    if (args is ["--profile-collector"])
    {
        foreach (bool gpu in new[]
        {
            true,
            false
        }

        )
        {
            using var profile = new Collector(gpu, true);
            for (int i = 0; i < 4; i++)
            {
                var sample = profile.Sample();
                Console.WriteLine(JsonSerializer.Serialize(new { gpu, cold = i == 0, processes = sample.Processes.Length, cores = sample.CoreCpu?.Length, stages = profile.Timings.Select(t => new { t.Stage, t.Elapsed, t.Cpu }) }));
                await Task.Delay(2000);
            }
        }

        return;
    }

    static void Check(bool condition, string message)
    {
        if (!condition)
            throw new Exception(message);
    }

    Check(Accounting.Cpu(0, 2, 2, 4) == 25, "machine normalization");
    Check(Accounting.Cpu(2, 1, 2, 4)is null, "counter reset");
    Check(Accounting.Cpu(0, 1, 0, 4)is null, "first interval");
    Check(Accounting.Cpu(0, 1, 20, 4)is null, "sleep gap");
    Check(Accounting.Rate(100, 50, 2)is null, "network reset");
    ProcessRow Row(int id, long created, string? path) => new(id, created, "same", path, 1, 20, 10, 1, "available");
    var groups = Accounting.Group([Row(1, 1, @"C:\a\app.exe"), Row(2, 1, @"C:\b\app.exe"), Row(3, 1, null), Row(3, 2, null)]);
    Check(groups.Length == 4, "identity must not group display names or reused PID");
    Check(Accounting.Group([Row(1, 1, @"C:\a.exe"), Row(2, 1, @"c:\A.exe")]).Length == 1, "Windows path casing");
    using var collector = new Collector();
    var first = collector.Sample();
    Check(first.Cpu.Value is null, "no initial rate");
    Thread.Sleep(1100);
    var second = collector.Sample();
    Check(second.Cpu.Value is >= 0 and <= 100, "live CPU range");
    Check(second.MemoryTotal.Value > 0, "live memory");
    Check(second.Processes.Any(p => p.Pid == Environment.ProcessId), "self inventory");
    Check(second.Id != first.Id, "snapshot identity");
    string temp = Path.Combine(Path.GetTempPath(), "pulse-test-" + Guid.NewGuid(), "history.db");
    using (var history = new History(temp))
    {
        history.Append(second, 7);
        var points = history.ReadSystem(DateTimeOffset.UtcNow.AddHours(-1));
        Check(points.Length > 0, "history query");
        Check(Math.Abs(points.Sum(p => p.ObservedSeconds) - second.Interval) < 0.01, "history coverage");
        Check(history.ReadApps(DateTimeOffset.UtcNow.AddHours(-1)).Length > 0, "app hourly aggregation");
    }

    Check(File.Exists(temp), "SQLite persistence");
    File.Delete(temp);
    Directory.Delete(Path.GetDirectoryName(temp)!);
    string fixturePath = Path.Combine(Path.GetTempPath(), "pulse-history-" + Guid.NewGuid(), "history.db");
    using (var fixture = new History(fixturePath))
    {
        var at = DateTimeOffset.Parse("2026-01-01T01:00:01Z");
        var a = second with
        {
            At = at,
            Interval = 2,
            WallClockDiscontinuity = false,
            Apps = [new AppRow(@"C:\O'Reilly\app.exe", "fixture", 20, 100, 1)]
        };
        fixture.Append(a, 90);
        fixture.Append(a with { At = at.AddSeconds(4), Interval = 4, Apps = [new AppRow(@"C:\O'Reilly\app.exe", "fixture", 60, 200, 1)] }, 90);
        var all = fixture.ReadApps(at.AddMinutes(-1)).Single();
        Check(Math.Abs(all.AverageCpu!.Value - 46.6666666667) < 0.001, "time weighted CPU");
        Check(Math.Abs(all.AveragePrivateBytes!.Value - 166.6666666667) < 0.001, "time weighted private memory");
        Check(Math.Abs(fixture.ReadApps(at).Single().AverageCpu!.Value - 52) < 0.001, "hour boundary splitting");
        fixture.Append(a with { At = at.AddSeconds(10), WallClockDiscontinuity = true }, 90);
        Check(Math.Abs(fixture.ReadApps(at.AddMinutes(-1)).Single().CpuObservedSeconds - 6) < 0.001, "clock adjustment excludes bucket attribution");
    }

    File.Delete(fixturePath);
    Directory.Delete(Path.GetDirectoryName(fixturePath)!);
    var projectRows = Projects.Read([@"C:\demo", @"C:\demo\nested"], [Row(1, 1, @"C:\demo\nested\app.exe"), Row(2, 1, @"C:\demonstration\app.exe")], false);
    Check(projectRows.Projects.Single(p => p.Root.EndsWith("nested")).Processes.Length == 1 && projectRows.Unassociated == 1, "project root boundaries and deepest match");
    Check(Projects.Arguments("node.exe \"C:\\two words\\app.js\"")[1] == @"C:\two words\app.js", "Windows argument parser");
    using (var listener = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0))
    {
        listener.Start();
        int port = ((System.Net.IPEndPoint)listener.LocalEndpoint).Port;
        var ports = Ports.Read(second.Processes);
        for (int attempt = 0; attempt < 30 && !ports.Rows.Any(p => p.Port == port); attempt++)
        {
            Thread.Sleep(100);
            ports = Ports.Read(second.Processes);
        }

        if (!ports.Rows.Any(p => p.Port == port))
        {
            using var native = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "netstat.exe"), "-ano -p tcp") { RedirectStandardOutput = true, UseShellExecute = false, CreateNoWindow = true })!;
            string nativeText = await native.StandardOutput.ReadToEndAsync();
            Console.WriteLine("Native comparison: " + string.Join(";", nativeText.Split('\n').Where(l => l.Contains(":" + port) || l.TrimEnd().EndsWith(" " + Environment.ProcessId))));
            Console.WriteLine("Own parsed rows: " + JsonSerializer.Serialize(ports.Rows.Where(p => p.Pid == Environment.ProcessId)));
        }

        Check(ports.Rows.Any(p => p.Port == port && p.Pid == Environment.ProcessId && p.Created.HasValue), "TCP owner identity: " + JsonSerializer.Serialize(new { port, expected = second.Processes.Single(p => p.Pid == Environment.ProcessId), matches = ports.Rows.Where(p => p.Port == port), ports.Issues }));
    }

    using (var udp = new System.Net.Sockets.UdpClient(new System.Net.IPEndPoint(System.Net.IPAddress.IPv6Loopback, 0)))
    {
        int port = ((System.Net.IPEndPoint)udp.Client.LocalEndPoint!).Port;
        Check(Ports.Read(second.Processes).Rows.Any(p => p.Port == port && p.Protocol == "UDP bind" && p.Address == "::1"), "IPv6 UDP binding");
    }

    var self = second.Processes.Single(p => p.Pid == Environment.ProcessId);
    using (var identityJson = JsonDocument.Parse(JsonSerializer.Serialize(self)))
        Check(identityJson.RootElement.GetProperty("Created").GetString() == self.Created.ToString(System.Globalization.CultureInfo.InvariantCulture), "64-bit JSON identity is exact string");
    var detail = ProcessDetails.Read(self, true);
    Check(detail.Lifecycle == "Live at inspection", "process detail identity");
    Check(detail.Architecture.Contains("64"), "process architecture");
    Check(ProcessDetails.Read(self with { Created = 1 }, false).Lifecycle.Contains("reused"), "detail PID reuse rejection");
    Check(Actions.Assess(self).Verdict == "blocked", "self action protection");
    Check(Actions.Execute(self, true, false, self.Name).Status == "refused", "no noninteractive bypass");
    string actionDirectory = Path.Combine(Path.GetTempPath(), "pulse-actions-" + Guid.NewGuid());
    string? previousData = Environment.GetEnvironmentVariable("PULSE_DATA_DIR");
    Environment.SetEnvironmentVariable("PULSE_DATA_DIR", actionDirectory);
    var childStart = new System.Diagnostics.ProcessStartInfo(Environment.ProcessPath!, "--wait-child")
    {
        UseShellExecute = false,
        CreateNoWindow = true,
        RedirectStandardInput = true,
        RedirectStandardOutput = true
    };
    childStart.Environment["DOTNET_ROOT"] = new DirectoryInfo(Path.GetDirectoryName(typeof(object).Assembly.Location)!).Parent!.Parent!.Parent!.FullName;
    using (var child = System.Diagnostics.Process.Start(childStart)!)
    {
        try
        {
            Check(await child.StandardOutput.ReadLineAsync() == "ready", "disposable child handshake");
            var target = new ProcessRow(child.Id, child.StartTime.ToUniversalTime().Ticks, child.ProcessName, Environment.ProcessPath, null, 0, 0, 1, "available");
            var assessment = Actions.Assess(target);
            Check(assessment.ForceAvailable, "disposable action assessment: " + string.Join(";", assessment.Reasons));
            Check(Actions.Execute(target, true, true, "wrong").Status == "refused", "force name confirmation");
            Check(Actions.Execute(target with { Created = 1 }, true, true, target.Name).Status == "refused", "action identity reuse check");
            Check(Actions.Execute(target, true, true, target.Name).Status == "requested", "confirmed disposable force action");
            Check(child.WaitForExit(2000), "owned child exited");
            Check(File.ReadAllText(Path.Combine(actionDirectory, "action-audit.jsonl")).Contains("requested"), "action audit");
        }
        finally
        {
            if (!child.HasExited)
            {
                await child.StandardInput.WriteLineAsync();
                if (!child.WaitForExit(2000))
                    child.Kill();
            }

            Environment.SetEnvironmentVariable("PULSE_DATA_DIR", previousData);
        }
    }

    // Pure contracts: CSV escaping, version source, argument parsing, staleness, bucket sizing.
    Check(Csv.Field("=cmd|' /C calc'!A0") == "\"'=cmd|' /C calc'!A0\"", "CSV formula neutralized");
    Check(Csv.Field("-5.5") == "\"-5.5\"" && Csv.Field("say \"hi\"") == "\"say \"\"hi\"\"\"", "CSV numbers kept and quotes doubled");
    Check(ProductInfo.Version == "0.2.1", "single-source product version: " + ProductInfo.Version);
    var processSpec = Ipc.Operations.Single(o => o.Name == "process");
    static bool Rejects(Action action)
    {
        try
        {
            action();
            return false;
        }
        catch (ArgumentException)
        {
            return true;
        }
    }

    Check(Rejects(() => Arguments.Parse(JsonDocument.Parse("{\"created\":\"5\"}").RootElement, processSpec)), "required pid");
    Check(Rejects(() => Arguments.Parse(JsonDocument.Parse("{\"pid\":1,\"created\":5}").RootElement, processSpec)), "created must be a string");
    Check(Rejects(() => Arguments.Parse(JsonDocument.Parse("{\"limit\":0}").RootElement, Ipc.Operations.Single(o => o.Name == "top"))), "limit lower bound");
    Check(Arguments.Parse(JsonDocument.Parse("{\"limit\":3,\"filter\":\"x\"}").RootElement, Ipc.Operations.Single(o => o.Name == "top")).Integer("limit") == 3, "valid top arguments");
    Check(!Ipc.Stale(second with { At = DateTimeOffset.UtcNow }, DateTimeOffset.UtcNow) && Ipc.Stale(second with { At = DateTimeOffset.UtcNow.AddMinutes(-2) }, DateTimeOffset.UtcNow), "snapshot staleness");
    Check(History.BucketMinutes(24) == 1 && History.BucketMinutes(720) == 30, "history bucket sizing");
    Check(History.OpenReader(Path.Combine(Path.GetTempPath(), "pulse-missing-" + Guid.NewGuid(), "history.db")) is null, "reader does not create a database");

    // Sustained thresholds: only observed interval time counts, unknown readings reset the run, cooldown suppresses repeats.
    var monitor = new ThresholdMonitor();
    var hot = second with { Cpu = second.Cpu with { Value = 95 }, Interval = 10, WallClockDiscontinuity = false, MemoryUsed = second.MemoryUsed with { Value = 1 }, DiskFree = second.DiskFree with { Value = 1e12 } };
    var alertsRaised = new List<Alert>();
    for (int i = 0; i < 11; i++)
        alertsRaised.AddRange(monitor.Observe(hot with { At = DateTimeOffset.UtcNow.AddSeconds(i * 10) }));
    Check(alertsRaised.Count == 0, "no alert before two sustained minutes");
    alertsRaised.AddRange(monitor.Observe(hot with { At = DateTimeOffset.UtcNow.AddSeconds(110) }));
    Check(alertsRaised.Count(a => a.Kind == "cpu") == 1, "sustained CPU alert");
    for (int i = 12; i < 40; i++)
        alertsRaised.AddRange(monitor.Observe(hot with { At = DateTimeOffset.UtcNow.AddSeconds(i * 10) }));
    Check(alertsRaised.Count(a => a.Kind == "cpu") == 1, "alert cooldown");
    monitor.Observe(hot with { Cpu = hot.Cpu with { Value = null } });
    Check(monitor.SustainedSeconds("cpu") == 0, "unknown reading resets sustained run");

    // Supervised loops survive failing iterations.
    using (var loopStop = new CancellationTokenSource())
    {
        int runs = 0, reports = 0;
        await Supervisor.Run("fixture", _ =>
        {
            if (++runs < 3)
                throw new NotImplementedException("iteration failure");
            loopStop.Cancel();
            return Task.CompletedTask;
        }, () => TimeSpan.FromMilliseconds(10), (_, _) => reports++, loopStop.Token);
        Check(runs == 3 && reports == 2, "supervisor retries after failures");
    }

    using var stop = new CancellationTokenSource();
    var reported = new List<string>();
    var server = Ipc.Serve(new IpcEndpoints(() => second, () => true)
    {
        Report = (context, e) =>
        {
            lock (reported)
                reported.Add(context + ": " + e.GetType().Name);
        },
        Extra = async (operation, _, ct) =>
        {
            if (operation == "insights")
                throw new NotImplementedException("handler bug");
            if (operation == "awake")
            {
                await Task.Delay(2000, ct);
                return new { slow = true };
            }

            return null;
        }
    }, stop.Token);
    var reply = await Ipc.Query("snapshot", stop.Token);
    using var replyDoc = System.Text.Json.JsonDocument.Parse(reply);
    var result = replyDoc.RootElement.GetProperty("Data").Deserialize<Snapshot>()!;
    Check(result.Id == second.Id, "IPC same snapshot");
    using (var status = JsonDocument.Parse(await Ipc.Query("status", stop.Token)))
    {
        var data = status.RootElement.GetProperty("Data");
        Check(data.GetProperty("processes").GetInt32() == second.Processes.Length && !data.TryGetProperty("Processes", out _), "compact status summary");
        Check(data.GetProperty("stale").ValueKind is JsonValueKind.True or JsonValueKind.False, "status reports staleness");
    }

    Check((await Ipc.Query("invalid", stop.Token)).Contains("Unknown command"), "unknown operation");
    Check((await Ipc.Query("insights", stop.Token)).Contains("internal_error"), "handler exception becomes an error reply");
    Check((await Ipc.Query("status", stop.Token)).Contains("\"Error\":null"), "server survives handler exception");
    Check(reported.Any(r => r.Contains("NotImplementedException")), "handler exception reported");
    using (var top = JsonDocument.Parse(await Ipc.Query("top", stop.Token, new { limit = 1 })))
    {
        var data = top.RootElement.GetProperty("Data");
        Check(data.GetProperty("rows").GetArrayLength() == Math.Min(1, second.Apps.Length) && data.GetProperty("total").GetInt32() == second.Apps.Length, "top limit and total");
    }

    Check((await Ipc.Query("processes", stop.Token, new { filter = "no-such-process-" + Guid.NewGuid() })).Contains("\"total\":0"), "process filter");
    Check((await Ipc.Query("top", stop.Token, new { limit = 0 })).Contains("invalid_request"), "host validates bounds");
    // A slow request must not block other clients.
    var slow = Ipc.Query("awake", stop.Token);
    await Task.Delay(200);
    var clock = System.Diagnostics.Stopwatch.StartNew();
    await Ipc.Query("version", stop.Token);
    Check(clock.ElapsedMilliseconds < 1500 && !slow.IsCompleted, "concurrent IPC listeners");
    Check((await slow).Contains("slow"), "slow request completes");
    var input = new StringReader("{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"tools/call\",\"params\":{\"name\":\"status\"}}\n{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"tools/call\",\"params\":{\"name\":\"top\",\"arguments\":{\"bad\":true}}}\n{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"tools/call\",\"params\":{\"name\":\"snapshot\"}}\n");
    var output = new StringWriter();
    await Pulse.Cli.McpServer.Run(input, output, stop.Token);
    var messages = output.ToString().Split('\n', StringSplitOptions.RemoveEmptyEntries).Select(l => JsonDocument.Parse(l)).ToArray();
    try
    {
        Check(messages.Length == 5, "MCP response count");
        Check(messages[0].RootElement.GetProperty("id").GetInt32() == 7, "MCP id preservation");
        Check(messages[0].RootElement.GetProperty("result").GetProperty("protocolVersion").GetString() == "2025-06-18", "MCP protocol negotiation");
        var tools = messages[1].RootElement.GetProperty("result").GetProperty("tools").EnumerateArray().ToArray();
        Check(tools.Length == Ipc.Operations.Count(o => o.Mcp) && tools.Any(t => t.GetProperty("name").GetString() == "awake"), "named MCP contracts include awake");
        Check(tools.All(t => t.GetProperty("annotations").GetProperty("readOnlyHint").GetBoolean()), "MCP tools are annotated read-only");
        Check(tools.Single(t => t.GetProperty("name").GetString() == "top").GetProperty("inputSchema").GetProperty("properties").TryGetProperty("limit", out _), "MCP schema derived from host contract");
        var call = messages[2].RootElement.GetProperty("result");
        Check(!call.GetProperty("isError").GetBoolean(), "MCP shared host query");
        using (var text = JsonDocument.Parse(call.GetProperty("content")[0].GetProperty("text").GetString()!))
            Check(text.RootElement.TryGetProperty("stale", out _) && !text.RootElement.TryGetProperty("Version", out _), "MCP returns data without IPC envelope");
        Check(messages[3].RootElement.GetProperty("error").GetProperty("code").GetInt32() == -32602, "MCP rejects unknown args");
        Check(messages[4].RootElement.GetProperty("error").GetProperty("code").GetInt32() == -32602, "CLI-only operations are not MCP tools");
    }
    finally
    {
        foreach (var message in messages)
            message.Dispose();
    }

    var denied = await Ipc.Query("process", stop.Token, new { pid = self.Pid, created = self.Created.ToString(System.Globalization.CultureInfo.InvariantCulture), arguments = true });
    Check(denied.Contains("disabled"), "argument permission");
    stop.Cancel();
    try
    {
        await server;
    }
    catch (OperationCanceledException)
    {
    }

    using (var disabledStop = new CancellationTokenSource())
    {
        var disabled = Ipc.Serve(new IpcEndpoints(() => second, () => false), disabledStop.Token);
        Check((await Ipc.Query("status", disabledStop.Token)).Contains("disabled"), "integration opt-in");
        disabledStop.Cancel();
        try
        {
            await disabled;
        }
        catch (OperationCanceledException)
        {
        }
    }

    await Pulse.Tests.HostContracts.Run();
    try
    {
        Console.WriteLine($"Audio capability: {Audio.Read().Length} sessions");
    }
    catch (System.Runtime.InteropServices.COMException e)
    {
        Console.WriteLine($"Audio unavailable on test environment: 0x{e.HResult:x}");
    }

    try
    {
        Console.WriteLine($"Bluetooth capability: {Bluetooth.Read().Length} devices");
    }
    catch (Exception e)when (e is System.ComponentModel.Win32Exception or DllNotFoundException or EntryPointNotFoundException)
    {
        Console.WriteLine($"Bluetooth unavailable on test environment: {e.Message}");
    }

    Console.WriteLine("PASS: accounting, reset/gap, grouping identity, live Windows collector, SQLite coverage/rollups, IPv4 TCP/IPv6 UDP ownership, process inspection/reuse, integration opt-in, IPC consistency/unknown operation/summary/paging/filter, handler-failure survival, concurrent listeners, weighted history/hour split/clock gap, read-only history reader, sustained alerts/cooldown, supervisor retry, CSV formula escaping, project boundaries, guarded disposable actions, MCP negotiation/annotated derived schemas/data-only replies and argument rejection.");
}
catch (Exception error)
{
    Console.Error.WriteLine(error);
    Environment.ExitCode = 1;
}
