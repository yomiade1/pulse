using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using Pulse;
using Pulse.Contracts;

namespace Pulse.Tests;

// Live checks against a real MonitorHost over the real pipe (Windows only):
// contract fixtures for every operation, pipe-reachable error cases, MCP with and without a host,
// the pipe existing only while integrations are on (S4), the request read deadline (S4),
// quarantine of a damaged history file (B9) and bounded shutdown (B13).
internal static class HostContracts
{
    static void Check(bool condition, string message)
    {
        if (!condition)
            throw new Exception(message);
    }

    static async Task<bool> PipeAnswers()
    {
        try
        {
            await Ipc.Query("version", CancellationToken.None);
            return true;
        }
        catch (Exception e)when (e is IOException or TimeoutException or OperationCanceledException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    static async Task Until(Func<Task<bool>> condition, TimeSpan timeout, string message)
    {
        var clock = System.Diagnostics.Stopwatch.StartNew();
        while (!await condition())
        {
            if (clock.Elapsed > timeout)
                throw new Exception(message);
            await Task.Delay(100);
        }
    }

    static async Task<string> Raw(string line)
    {
        using var pipe = new NamedPipeClientStream(".", Ipc.PipeName, PipeDirection.InOut, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
        await pipe.ConnectAsync(2000);
        await pipe.WriteAsync(Encoding.UTF8.GetBytes(line + "\n"));
        using var reader = new StreamReader(pipe, Encoding.UTF8);
        return await reader.ReadLineAsync() ?? throw new IOException("no reply");
    }

    static async Task<string[]> Mcp(params string[] lines)
    {
        var output = new StringWriter();
        await Pulse.Cli.McpServer.Run(new StringReader(string.Join("\n", lines) + "\n"), output, CancellationToken.None);
        return output.ToString().Split('\n', StringSplitOptions.RemoveEmptyEntries);
    }

    static async Task McpCases(ContractSuite suite, string host)
    {
        foreach (var c in suite.McpCases(host))
        {
            var errors = suite.CheckMcp(c, (await Mcp(c.Line)).SingleOrDefault());
            Check(errors.Count == 0, $"MCP case '{c.Name}': {string.Join("; ", errors)}");
        }
    }

    public static async Task Run()
    {
        var suite = new ContractSuite(ContractSchemas.FindRoot());
        string directory = Path.Combine(Path.GetTempPath(), "pulse-host-" + Guid.NewGuid());
        string? previous = Environment.GetEnvironmentVariable("PULSE_DATA_DIR");
        Environment.SetEnvironmentVariable("PULSE_DATA_DIR", directory);
        try
        {
            Directory.CreateDirectory(directory);
            DataPaths.Save(new Settings(Integrations: false, IntervalSeconds: 1));
            File.WriteAllText(MonitorHost.HistoryPath, "not a database: damaged history fixture.........................................");
            var host = new MonitorHost();
            var notices = new List<string>();
            host.Notice += n =>
            {
                lock (notices)
                    notices.Add(n);
            };
            host.Start();
            await Until(() => Task.FromResult(host.Current is not null), TimeSpan.FromSeconds(15), "host produced no snapshot");

            // B9: the damaged file is moved aside and a working history is started.
            await Until(() => Task.FromResult(Directory.GetFiles(directory, "history.db.corrupt-*").Length == 1), TimeSpan.FromSeconds(10), "damaged history was not quarantined");
            await Until(() =>
            {
                lock (notices)
                    return Task.FromResult(notices.Any(n => n.Contains("damaged")));
            }, TimeSpan.FromSeconds(5), "no quarantine notice");
            Check(host.Failure?.Contains("history") != true, "history recovered after quarantine: " + host.Failure);

            // S4: no pipe while integrations are off.
            var clock = System.Diagnostics.Stopwatch.StartNew();
            Check(!await PipeAnswers(), "pipe answered while integrations were off");
            Check(clock.Elapsed < TimeSpan.FromSeconds(4), "connect failure is prompt");
            await McpCases(suite, "absent");

            host.Configure(host.Settings with { Integrations = true });
            await Until(PipeAnswers, TimeSpan.FromSeconds(5), "pipe not created after enabling integrations");

            // Every operation over the pipe validates against its fixture.
            var self = host.Current!.Processes.Single(p => p.Pid == Environment.ProcessId);
            string created = self.Created.ToString(System.Globalization.CultureInfo.InvariantCulture);
            foreach (var op in Ipc.Operations)
            {
                object? args = op.Name switch
                {
                    "process" or "can-quit" => new { pid = self.Pid, created },
                    "history" => new { hours = 1 },
                    _ => null
                };
                string reply = await Ipc.Query(op.Name, CancellationToken.None, args);
                using var doc = JsonDocument.Parse(reply);
                var errors = suite.CheckReply(doc.RootElement);
                Check(errors.Count == 0, $"contract {op.Name}: {string.Join("; ", errors)}");
                Check(doc.RootElement.GetProperty("Error").ValueKind == JsonValueKind.Null || op.Name == "awake", $"{op.Name} failed: {reply[..Math.Min(400, reply.Length)]}");
            }

            foreach (var c in suite.IpcCases(self.Pid, self.Created).Where(c => c.Integrations && c.Snapshot && !c.DetailedAccess && !c.InProcessOnly))
            {
                var errors = suite.CheckCase(c, await Raw(c.Request));
                Check(errors.Count == 0, $"pipe case '{c.Name}': {string.Join("; ", errors)}");
            }

            await McpCases(suite, "running");

            // S4: an idle client is dropped after the read deadline, not the full answer budget.
            using (var idle = new NamedPipeClientStream(".", Ipc.PipeName, PipeDirection.InOut, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly))
            {
                await idle.ConnectAsync(2000);
                clock.Restart();
                int read = await idle.ReadAsync(new byte[16]).AsTask().WaitAsync(TimeSpan.FromSeconds(8));
                Check(read == 0 && clock.Elapsed < Ipc.ReadDeadline + TimeSpan.FromSeconds(2), $"idle client held a listener for {clock.Elapsed.TotalSeconds:0.0} s");
            }

            host.Configure(host.Settings with { Integrations = false });
            await Until(async () => !await PipeAnswers(), TimeSpan.FromSeconds(8), "pipe still answering after disabling integrations");

            // B13: shutdown completes within its bound.
            clock.Restart();
            await host.DisposeAsync();
            Check(clock.Elapsed < MonitorHost.ShutdownTimeout + TimeSpan.FromSeconds(1), $"shutdown took {clock.Elapsed.TotalSeconds:0.0} s");
            Console.WriteLine("PASS: live host contracts for every operation, pipe error cases, MCP with and without a host, integration-gated pipe, read deadline, history quarantine, bounded shutdown.");
        }
        finally
        {
            Environment.SetEnvironmentVariable("PULSE_DATA_DIR", previous);
            try
            {
                Directory.Delete(directory, true);
            }
            catch (IOException)
            {
            }
        }
    }
}
