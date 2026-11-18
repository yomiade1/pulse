using System.Globalization;
using System.Text.Json;
using Pulse;
using Pulse.Cli;

using var stop = new CancellationTokenSource();
Console.CancelKeyPress += (_, e) =>
{
    e.Cancel = true;
    stop.Cancel();
};
if (args.Contains("--mcp"))
{
    await McpServer.Run(Console.In, Console.Out, stop.Token);
    return;
}

if (args.Length == 0 || args[0] is "help" or "--help" or "-h")
{
    Console.WriteLine($"""
        Pulse Windows {ProductInfo.Version} (IPC v{ProductInfo.Protocol})

        Commands:
          status                       Compact live summary with staleness and health
          snapshot                     Full collector record (large)
          top        [--limit N] [--filter TEXT]   App CPU ranking (default 25 rows)
          processes  [--limit N] [--filter TEXT]   Process instances (default 200 rows)
          ports      [--limit N] [--filter TEXT]   TCP listeners and UDP bindings
          history    [--hours N]       Stored history, 1-720 hours (default 24)
          projects | agents | containers | battery | insights | awake | version
          process  --pid PID --created UTC_TICKS [--arguments]
          can-quit --pid PID --created UTC_TICKS

        Options: --watch (refresh every 2 s), --csv (top/processes/ports), --json (default), --mcp (stdio MCP server)
        Start Pulse Desktop and enable local integrations in Settings first. --arguments needs separate permission.
        """);
    return;
}

if (args[0] is "version" or "--version")
{
    // Answered locally so it works without a running host.
    Console.WriteLine($"Pulse Windows {ProductInfo.Version}; IPC v{ProductInfo.Protocol}");
    return;
}

try
{
    string command = args[0];
    var spec = Ipc.Operations.FirstOrDefault(o => o.Name == command) ?? throw new ArgumentException($"Unknown command '{command}'. Run 'Pulse.Cli help'.");
    string? Value(string key)
    {
        int index = Array.IndexOf(args, key);
        if (index < 0)
            return null;
        return index + 1 < args.Length && !args[index + 1].StartsWith("--", StringComparison.Ordinal) ? args[index + 1] : throw new ArgumentException("Missing value for " + key);
    }

    // Translate flags into the host contract; the host validates bounds and permissions.
    var arguments = new Dictionary<string, object>();
    foreach (var arg in spec.Arguments)
    {
        string flag = "--" + arg.Name;
        if (arg.Type == "boolean")
        {
            if (args.Contains(flag))
                arguments[arg.Name] = true;
            continue;
        }

        if (Value(flag) is not { } text)
        {
            if (arg.Required)
                throw new ArgumentException($"{command} requires {flag}");
            continue;
        }

        arguments[arg.Name] = arg.Type == "integer" ? long.Parse(text, NumberStyles.Integer, CultureInfo.InvariantCulture) : arg.Name == "created" ? long.Parse(text, NumberStyles.None, CultureInfo.InvariantCulture).ToString(CultureInfo.InvariantCulture) : text;
    }

    do
    {
        string json = await Ipc.Query(command, stop.Token, arguments.Count > 0 ? arguments : null);
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        if (root.GetProperty("Error").ValueKind != JsonValueKind.Null)
        {
            Console.WriteLine(json);
            Environment.ExitCode = 2;
            break;
        }

        if (args.Contains("--csv"))
        {
            var data = root.GetProperty("Data");
            if (data.ValueKind == JsonValueKind.Object && data.TryGetProperty("rows", out var rows))
                data = rows;
            else if (data.ValueKind == JsonValueKind.Object && data.TryGetProperty("Rows", out rows))
                data = rows;
            if (data.ValueKind != JsonValueKind.Array)
                throw new ArgumentException("CSV requires an operation returning rows");
            var array = data.EnumerateArray().ToArray();
            if (array.Length > 0)
            {
                Console.WriteLine(Csv.Row(array[0].EnumerateObject().Select(p => p.Name)));
                foreach (var row in array)
                    Console.WriteLine(Csv.Row(row.EnumerateObject().Select(p => p.Value.ValueKind == JsonValueKind.Null ? "" : p.Value.ToString())));
            }
        }
        else
            Console.WriteLine(json);
        if (!args.Contains("--watch"))
            break;
        await Task.Delay(2000, stop.Token);
    }
    while (!stop.IsCancellationRequested);
}
catch (OperationCanceledException)when (stop.IsCancellationRequested)
{
}
catch (Exception e)when (e is IOException or TimeoutException or OperationCanceledException or UnauthorizedAccessException)
{
    Console.Error.WriteLine("Cannot query Pulse: " + e.Message + ". Start Desktop and enable integrations.");
    Environment.ExitCode = 3;
}
catch (Exception e)when (e is ArgumentException or FormatException or OverflowException)
{
    Console.Error.WriteLine(e.Message);
    Environment.ExitCode = 2;
}
