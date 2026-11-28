using System.Text.Json;
using System.Text.Json.Nodes;
using Pulse.Contracts;

namespace Pulse.UnitTests;

// Checks the C# host against tests/contracts without a pipe: the same fixtures are replayed against a live host
// by tests/Pulse.Tests on Windows, and against the Rust host in later phases.
static class ContractTests
{
    static readonly ContractSuite Suite = new(ContractSchemas.FindRoot());
    static readonly JsonSerializerOptions Indented = new() { WriteIndented = true, NewLine = "\n", Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };

    static void Valid(List<string> errors, string what) => Assert.True(errors.Count == 0, what + ": " + string.Join("; ", errors));
    static JsonElement Json(object? value) => JsonSerializer.SerializeToElement(value);

    // Metadata each operation fixture mirrors from Ipc.Operations. The data schema is written by hand.
    static JsonObject Metadata(OperationSpec o) => new()
    {
        ["operation"] = o.Name,
        ["title"] = o.Title,
        ["description"] = o.Description,
        ["mcp"] = o.Mcp,
        ["arguments"] = new JsonArray(o.Arguments.Select(a =>
        {
            var arg = new JsonObject { ["name"] = a.Name, ["type"] = a.Type, ["description"] = a.Description, ["required"] = a.Required };
            if (a.Minimum is { } min)
                arg["minimum"] = min;
            if (a.Maximum is { } max)
                arg["maximum"] = max;
            if (a.MaxLength is { } length)
                arg["maxLength"] = length;
            if (a.Pattern is { } pattern)
                arg["pattern"] = pattern;
            if (a.Default is { } value)
                arg["default"] = JsonSerializer.SerializeToNode(value);
            return (JsonNode)arg;
        }).ToArray())
    };

    static async Task<string[]> RunMcp(params string[] lines)
    {
        var output = new StringWriter();
        await Pulse.Cli.McpServer.Run(new StringReader(string.Join("\n", lines) + "\n"), output, CancellationToken.None);
        return output.ToString().Split('\n', StringSplitOptions.RemoveEmptyEntries);
    }

    // Rewrites the generated parts of the fixtures. Run deliberately when a contract change is intended, and record it in tests/contracts/README.md.
    public static async Task Write()
    {
        foreach (var o in Ipc.Operations)
        {
            string path = Path.Combine(Suite.Root, "operations", o.Name + ".json");
            var data = File.Exists(path) ? JsonNode.Parse(File.ReadAllText(path))!["data"]?.DeepClone() : null;
            var fixture = Metadata(o);
            fixture["data"] = data ?? new JsonObject { ["$comment"] = "TODO: describe the Data shape" };
            File.WriteAllText(path, fixture.ToJsonString(Indented) + "\n");
        }

        string tools = (await RunMcp("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}")).Single();
        File.WriteAllText(Path.Combine(Suite.Root, "mcp", "tools-list.json"), JsonNode.Parse(tools)!["result"]!.ToJsonString(Indented) + "\n");
        Console.WriteLine("Contract fixtures written to " + Suite.Root);
    }

    [Test]
    static void EveryOperationHasAFixture() => Assert.Equal(string.Join(",", Ipc.Operations.Select(o => o.Name).Order(StringComparer.Ordinal)), string.Join(",", Suite.FixtureOperations), "operations/*.json matches Ipc.Operations");

    [Test]
    static void FixtureMetadataMatchesTheOperationTable()
    {
        foreach (var o in Ipc.Operations)
        {
            var fixture = JsonNode.Parse(File.ReadAllText(Path.Combine(Suite.Root, "operations", o.Name + ".json")))!.AsObject();
            fixture.Remove("data");
            Assert.True(JsonNode.DeepEquals(Metadata(o), fixture), $"{o.Name}: title, description, mcp flag or arguments changed. If intended, run with --write-contracts and record the change in tests/contracts/README.md");
        }
    }

    [Test]
    static async Task McpCasesWithoutAHost()
    {
        foreach (var c in Suite.McpCases("none"))
        {
            var reply = (await RunMcp(c.Line)).SingleOrDefault();
            Valid(Suite.CheckMcp(c, reply), "MCP case '" + c.Name + "'");
        }
    }

    [Test]
    static void ValidatorRejectsShapeChanges()
    {
        var row = JsonNode.Parse(JsonSerializer.Serialize(Samples.Snapshot().Apps[0]))!.AsObject();
        Valid(Suite.Schemas.Validate(JsonSerializer.SerializeToElement(row), "defs.schema.json", "/$defs/AppRow"), "baseline");
        var extra = row.DeepClone().AsObject();
        extra["New"] = 1;
        Assert.True(Suite.Schemas.Validate(JsonSerializer.SerializeToElement(extra), "defs.schema.json", "/$defs/AppRow").Any(e => e.Contains("unexpected property 'New'")), "added field detected");
        var missing = row.DeepClone().AsObject();
        missing.Remove("CpuPartial");
        Assert.True(Suite.Schemas.Validate(JsonSerializer.SerializeToElement(missing), "defs.schema.json", "/$defs/AppRow").Any(e => e.Contains("missing required 'CpuPartial'")), "removed field detected");
        var retyped = row.DeepClone().AsObject();
        retyped["Processes"] = "3";
        Assert.True(Suite.Schemas.Validate(JsonSerializer.SerializeToElement(retyped), "defs.schema.json", "/$defs/AppRow").Count > 0, "type change detected");
        var process = JsonNode.Parse(JsonSerializer.Serialize(Samples.Process(1, null)))!.AsObject();
        process["Created"] = 638000000000000001;
        Assert.True(Suite.Schemas.Validate(JsonSerializer.SerializeToElement(process), "defs.schema.json", "/$defs/ProcessRow").Count > 0, "numeric 64-bit ticks rejected");
    }

    static IpcEndpoints Endpoints(Snapshot? s, bool enabled = true, bool detailed = false) => new(() => s, () => enabled) { DetailedAccess = () => detailed, Health = () => null, Extra = new MonitorHost().Query };

    [Test]
    static async Task ErrorCasesReplay()
    {
        var s = Samples.Snapshot();
        var self = s.Processes[0];
        foreach (var c in Suite.IpcCases(self.Pid, self.Created))
        {
            var reply = await Ipc.Answer(c.Request, Endpoints(c.Snapshot ? s : null, c.Integrations, c.DetailedAccess), CancellationToken.None);
            Valid(Suite.CheckCase(c, JsonSerializer.Serialize(reply)), "case '" + c.Name + "'");
        }
    }

    static async Task<List<string>> Reply(string operation, object? arguments = null, Snapshot? s = null)
    {
        string line = JsonSerializer.Serialize(new { Version = ProductInfo.Protocol, Operation = operation, Arguments = arguments });
        var reply = Json(await Ipc.Answer(line, Endpoints(s ?? Samples.Snapshot()), CancellationToken.None));
        var errors = Suite.CheckReply(reply);
        if (reply.GetProperty("Error").ValueKind != JsonValueKind.Null)
            errors.Add("unexpected error " + reply.GetProperty("Error").GetRawText());
        return errors;
    }

    [Test]
    static async Task CoreOperationsMatchTheirFixtures()
    {
        foreach (var op in new[] { "status", "snapshot", "top", "processes", "battery", "version", "insights" })
            Valid(await Reply(op), op);
        Valid(await Reply("top", new { limit = 1 }), "top with limit");
        var bare = Samples.Snapshot(processes: [], apps: []) with { Gpu = null, DiskRead = null, DiskWrite = null, CoreCpu = null };
        Valid(await Reply("status", s: bare), "status with optional metrics absent");
        Valid(await Reply("snapshot", s: bare), "snapshot with optional metrics absent");
        var hot = Samples.Snapshot(cpu: 99) with { DiskFree = Samples.Metric(1, "bytes") };
        var messages = new ThresholdMonitor().Describe(hot);
        Assert.True(messages.Length == 2, "fixture produces insight messages");
        Valid(Suite.CheckData("insights", Json(messages)), "insights with messages");
    }

    [Test]
    static async Task HostProvidedOperationsMatchTheirFixturesBeforeData()
    {
        // A fresh host: inventories not yet collected, optional providers off, no history recorded.
        foreach (var op in new[] { "ports", "projects", "agents", "containers", "history" })
            Valid(await Reply(op), op);
    }

    [Test]
    static async Task HostProvidedOperationsMatchTheirFixturesWithData()
    {
        var s = Samples.Snapshot();
        var ports = new PortInventory(Samples.At, [new("TCP listen", "127.0.0.1", 8080, 100, s.Processes[0].Created, "app", "loopback", "matched across query window"), new("UDP bind", "::", 53, 4, null, null, "all interfaces", "unresolved")], ["fixture"]);
        Valid(Suite.CheckData("ports", Json(Ipc.Ports(ports, Arguments.Parse(null, Ipc.Operations.Single(o => o.Name == "ports"))))), "ports");
        Valid(Suite.CheckData("projects", Json(new ProjectInventory(Samples.At, [new(@"C:\code", [new(1, 638000000000000001, "node", 2.5, null, "Executable path under configured root")])], 3, "coverage"))), "projects");
        Valid(Suite.CheckData("agents", Json(new AgentInventory(Samples.At, [new("Codex", "id", null, "file.jsonl", Samples.At, "unknown", "session_meta")], []))), "agents");
        Valid(Suite.CheckData("containers", Json(new ContainerInventory(Samples.At, [new("abc", "web", "nginx", "running", "Up 2 hours", "80/tcp")], "ok", 1, 0))), "containers");
        Valid(Suite.CheckData("containers", Json(new { status = "connecting" })), "containers connecting");
        Valid(Suite.CheckData("awake", Json(new WakeReport(Samples.At, "requires_elevation", null, "text"))), "awake");
        Valid(Suite.CheckData("process", Json(new ProcessDetail(s.Processes[0], "Live at inspection", null, "1.0", "x64", s.Processes[1], "Valid", "Publisher", 10, 20, 30, 40, []))), "process");
        Valid(Suite.CheckData("process", Json(new ProcessDetail(s.Processes[2], "Exited", "cmd", null, "unknown", null, "Unsigned", null, null, null, null, null, ["issue"]))), "process with unknowns");
        Valid(Suite.CheckData("can-quit", Json(Actions.Evaluate(s.Processes[0], new(s.Processes[0].Pid, s.Processes[0].Created, 1, false, @"C:\x.exe", false, true, false, false, null, true, @"C:\Windows")))), "can-quit");

        using (var writer = new History(MonitorHost.HistoryPath) { FlushInterval = TimeSpan.Zero })
        {
            var now = DateTimeOffset.UtcNow;
            writer.Append(Samples.Snapshot(now.AddSeconds(-4), 2), 7);
            writer.Append(Samples.Snapshot(now, 2, cpu: null), 7);
        }

        Valid(await Reply("history", new { hours = 1 }), "history with rows");
        var history = Json(MonitorHost.ReadHistory(1));
        Assert.True(history.GetProperty("system").GetArrayLength() > 0 && history.GetProperty("apps").GetArrayLength() > 0, "history rows present");
    }

    [Test]
    static void FixturesUseOnlyTheSupportedKeywords()
    {
        // Loading every schema through the validator once rejects unknown keywords early.
        var empty = JsonSerializer.SerializeToElement(new { });
        foreach (var file in Directory.GetFiles(Path.Combine(Suite.Root, "operations"), "*.json"))
            Suite.Schemas.Validate(empty, "operations/" + Path.GetFileName(file), "/data");
        foreach (var name in new[] { "Metric", "ProcessRow", "AppRow", "Page", "WarmingUp", "Disabled" })
            Suite.Schemas.Validate(empty, "defs.schema.json", "/$defs/" + name);
    }
}
