using System.Text;
using System.Text.Json;
using Pulse;

namespace Pulse.Cli;
public static class McpServer
{
    static readonly string[] ProtocolVersions = ["2025-06-18", "2025-03-26", "2024-11-05"];
    static OperationSpec[] Tools => Ipc.Operations.Where(o => o.Mcp).ToArray();

    public static async Task Run(TextReader input, TextWriter output, CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            string? line;
            try
            {
                line = await ReadLine(input, 65536, ct);
            }
            catch (IOException e)
            {
                await Reply(output, null, null, new { code = -32700, message = e.Message });
                break;
            }
            catch (OperationCanceledException)
            {
                break;
            }

            if (line is null)
                break;
            if (string.IsNullOrWhiteSpace(line))
                continue;
            object? id = null;
            try
            {
                using var json = JsonDocument.Parse(line, new JsonDocumentOptions { MaxDepth = 32 });
                var request = json.RootElement;
                if (request.ValueKind != JsonValueKind.Object || !request.TryGetProperty("jsonrpc", out var version) || version.ValueKind != JsonValueKind.String || version.GetString() != "2.0")
                    throw new ArgumentException("Expected JSON-RPC 2.0 object");
                if (!request.TryGetProperty("id", out var requestId))
                    continue; // Notification: no reply.
                if (requestId.ValueKind is not (JsonValueKind.String or JsonValueKind.Number or JsonValueKind.Null))
                    throw new ArgumentException("Invalid request id");
                id = requestId.Clone();
                string? method = request.TryGetProperty("method", out var m) && m.ValueKind == JsonValueKind.String ? m.GetString() : throw new ArgumentException("Missing method");
                var parameters = request.TryGetProperty("params", out var p) && p.ValueKind == JsonValueKind.Object ? p : default;
                object? result;
                switch (method)
                {
                    case "initialize":
                        string requested = parameters.ValueKind == JsonValueKind.Object && parameters.TryGetProperty("protocolVersion", out var pv) && pv.ValueKind == JsonValueKind.String ? pv.GetString()! : "";
                        result = new
                        {
                            protocolVersion = ProtocolVersions.Contains(requested) ? requested : ProtocolVersions[0],
                            capabilities = new
                            {
                                tools = new
                                {
                                }
                            },
                            serverInfo = new
                            {
                                name = "pulse-windows",
                                title = "Pulse Windows",
                                version = ProductInfo.Version
                            },
                            instructions = "Read-only local Windows monitoring. Desktop integrations must be enabled. Missing metrics remain unknown. Start with status; use top/processes with limit/filter for rows; identify processes by pid plus the Created string."
                        };
                        break;
                    case "ping":
                        result = new
                        {
                        };
                        break;
                    case "tools/list":
                        result = new
                        {
                            tools = Tools.Select(t => new
                            {
                                name = t.Name,
                                title = t.Title,
                                description = t.Description,
                                inputSchema = Schema(t),
                                annotations = new
                                {
                                    title = t.Title,
                                    readOnlyHint = true,
                                    destructiveHint = false,
                                    idempotentHint = true,
                                    openWorldHint = false
                                }
                            }).ToArray()
                        };
                        break;
                    case "tools/call":
                        if (parameters.ValueKind != JsonValueKind.Object)
                            throw new ArgumentException("tools/call requires params");
                        string? operation = parameters.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() : null;
                        if (operation is null || !Tools.Any(t => t.Name == operation))
                            throw new ArgumentException("Unknown tool");
                        JsonElement? arguments = parameters.TryGetProperty("arguments", out var a) && a.ValueKind != JsonValueKind.Null ? a.Clone() : null;
                        string response;
                        try
                        {
                            response = await Ipc.Query(operation, ct, arguments);
                        }
                        catch (Exception e)when (e is IOException or TimeoutException or OperationCanceledException or UnauthorizedAccessException)
                        {
                            result = Text(true, "Cannot query Pulse Desktop: " + e.Message + ". Start Pulse Desktop and enable local integrations in Settings.");
                            break;
                        }

                        using (var data = JsonDocument.Parse(response))
                        {
                            var root = data.RootElement;
                            if (root.GetProperty("Error") is { ValueKind: JsonValueKind.Object } error)
                            {
                                string code = error.GetProperty("Code").GetString() ?? "error", message = error.GetProperty("Message").GetString() ?? "";
                                // Argument validation is owned by the host contract; surface it as a JSON-RPC parameter error.
                                if (code == "invalid_request")
                                    throw new ArgumentException(message);
                                result = Text(true, code + ": " + message);
                            }
                            else
                                result = Text(false, root.GetProperty("Data").GetRawText());
                        }

                        break;
                    default:
                        await Reply(output, id, null, new { code = -32601, message = "Method not found" });
                        continue;
                }

                await Reply(output, id, result, null);
            }
            catch (JsonException e)
            {
                await Reply(output, id, null, new { code = -32700, message = e.Message });
            }
            catch (Exception e)when (e is ArgumentException or InvalidOperationException or KeyNotFoundException or FormatException or OverflowException)
            {
                await Reply(output, id, null, new { code = -32602, message = e.Message });
            }
        }
    }

    static object Text(bool isError, string text) => new
    {
        isError,
        content = new[]
        {
            new
            {
                type = "text",
                text
            }
        }
    };

    static object Schema(OperationSpec spec)
    {
        var properties = new Dictionary<string, object>();
        foreach (var arg in spec.Arguments)
        {
            var property = new Dictionary<string, object>
            {
                ["type"] = arg.Type,
                ["description"] = arg.Description
            };
            if (arg.Minimum is { } min)
                property["minimum"] = min;
            if (arg.Maximum is { } max)
                property["maximum"] = max;
            if (arg.MaxLength is { } length)
                property["maxLength"] = length;
            if (arg.Pattern is { } pattern)
                property["pattern"] = pattern;
            if (arg.Default is { } value)
                property["default"] = value;
            properties[arg.Name] = property;
        }

        return new
        {
            type = "object",
            properties,
            required = spec.Arguments.Where(a => a.Required).Select(a => a.Name).ToArray(),
            additionalProperties = false
        };
    }

    static async Task<string?> ReadLine(TextReader reader, int maximum, CancellationToken ct)
    {
        var text = new StringBuilder();
        var one = new char[1];
        while (await reader.ReadAsync(one.AsMemory(), ct) > 0)
        {
            if (one[0] == '\n')
                return text.ToString().TrimEnd('\r');
            if (text.Length >= maximum)
                throw new IOException("MCP request exceeds 64 KiB limit");
            text.Append(one[0]);
        }

        return text.Length == 0 ? null : text.ToString();
    }

    static async Task Reply(TextWriter output, object? id, object? result, object? error)
    {
        await output.WriteLineAsync(error is null ? JsonSerializer.Serialize(new { jsonrpc = "2.0", id, result }) : JsonSerializer.Serialize(new { jsonrpc = "2.0", id, error }));
        await output.FlushAsync();
    }
}
