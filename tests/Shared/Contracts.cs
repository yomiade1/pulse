using System.Text.Json;
using System.Text.RegularExpressions;

namespace Pulse.Contracts;

// Validates JSON against the fixtures in tests/contracts. Implements only the JSON Schema 2020-12 keywords listed in
// tests/contracts/README.md; any other keyword is an error so that every host's validator reads the fixtures the same way.
public sealed class ContractSchemas
{
    static readonly HashSet<string> Keywords = ["$schema", "$id", "$defs", "$ref", "$comment", "title", "description", "type", "enum", "const", "pattern", "minimum", "properties", "required", "additionalProperties", "items", "oneOf", "anyOf"];
    readonly string root;
    readonly Dictionary<string, JsonElement> files = new(StringComparer.Ordinal);

    public ContractSchemas(string root) => this.root = root;

    public static string FindRoot()
    {
        for (var dir = new DirectoryInfo(AppContext.BaseDirectory); dir is not null; dir = dir.Parent)
            if (Directory.Exists(Path.Combine(dir.FullName, "tests", "contracts")))
                return Path.Combine(dir.FullName, "tests", "contracts");
        throw new DirectoryNotFoundException("tests/contracts not found above " + AppContext.BaseDirectory);
    }

    public JsonElement Load(string relative)
    {
        relative = relative.Replace('\\', '/');
        if (!files.TryGetValue(relative, out var value))
        {
            using var doc = JsonDocument.Parse(File.ReadAllText(Path.Combine(root, relative)));
            files[relative] = value = doc.RootElement.Clone();
        }

        return value;
    }

    // Returns every violation as "path: message"; empty means valid.
    public List<string> Validate(JsonElement value, JsonElement schema, string file)
    {
        var errors = new List<string>();
        Check(value, schema, file, "$", errors);
        return errors;
    }

    public List<string> Validate(JsonElement value, string file, string pointer = "")
    {
        var schema = Resolve(file, pointer);
        return Validate(value, schema, file);
    }

    JsonElement Resolve(string file, string pointer)
    {
        var node = Load(file);
        foreach (var part in pointer.Split('/', StringSplitOptions.RemoveEmptyEntries))
            node = node.GetProperty(part.Replace("~1", "/").Replace("~0", "~"));
        return node;
    }

    void Check(JsonElement v, JsonElement s, string file, string path, List<string> errors)
    {
        if (s.ValueKind == JsonValueKind.True)
            return;
        if (s.ValueKind != JsonValueKind.Object)
            throw new InvalidDataException($"{file}: schema at {path} must be an object");
        foreach (var keyword in s.EnumerateObject())
            if (!Keywords.Contains(keyword.Name))
                throw new InvalidDataException($"{file}: unsupported keyword '{keyword.Name}' at {path}");
        if (s.TryGetProperty("$ref", out var reference))
        {
            string text = reference.GetString()!;
            int hash = text.IndexOf('#');
            string target = hash == 0 ? file : Path.GetRelativePath(root, Path.Combine(root, Path.GetDirectoryName(file) ?? "", hash < 0 ? text : text[..hash])).Replace('\\', '/');
            Check(v, Resolve(target, hash < 0 ? "" : text[(hash + 1)..]), target, path, errors);
        }

        if (s.TryGetProperty("type", out var type))
        {
            var allowed = type.ValueKind == JsonValueKind.Array ? type.EnumerateArray().Select(t => t.GetString()!).ToArray() : [type.GetString()!];
            if (!allowed.Any(t => Is(v, t)))
            {
                errors.Add($"{path}: expected {string.Join(" or ", allowed)}, got {Describe(v)}");
                return;
            }
        }

        if (s.TryGetProperty("const", out var constant) && !JsonElement.DeepEquals(v, constant))
            errors.Add($"{path}: expected {constant.GetRawText()}, got {Describe(v)}");
        if (s.TryGetProperty("enum", out var options) && !options.EnumerateArray().Any(o => JsonElement.DeepEquals(v, o)))
            errors.Add($"{path}: {Describe(v)} is not one of {options.GetRawText()}");
        if (s.TryGetProperty("pattern", out var pattern) && v.ValueKind == JsonValueKind.String && !Regex.IsMatch(v.GetString()!, pattern.GetString()!))
            errors.Add($"{path}: \"{v.GetString()}\" does not match {pattern.GetString()}");
        if (s.TryGetProperty("minimum", out var minimum) && v.ValueKind == JsonValueKind.Number && v.GetDouble() < minimum.GetDouble())
            errors.Add($"{path}: {v.GetRawText()} is below {minimum.GetRawText()}");
        if (v.ValueKind == JsonValueKind.Object)
        {
            var properties = s.TryGetProperty("properties", out var p) ? p : default;
            if (s.TryGetProperty("required", out var required))
                foreach (var name in required.EnumerateArray().Select(r => r.GetString()!))
                    if (!v.TryGetProperty(name, out _))
                        errors.Add($"{path}: missing required '{name}'");
            foreach (var member in v.EnumerateObject())
            {
                if (properties.ValueKind == JsonValueKind.Object && properties.TryGetProperty(member.Name, out var memberSchema))
                    Check(member.Value, memberSchema, file, path + "." + member.Name, errors);
                else if (s.TryGetProperty("additionalProperties", out var extra))
                {
                    if (extra.ValueKind == JsonValueKind.False)
                        errors.Add($"{path}: unexpected property '{member.Name}'");
                    else
                        Check(member.Value, extra, file, path + "." + member.Name, errors);
                }
            }
        }

        if (v.ValueKind == JsonValueKind.Array && s.TryGetProperty("items", out var items))
        {
            int i = 0;
            foreach (var item in v.EnumerateArray())
                Check(item, items, file, $"{path}[{i++}]", errors);
        }

        foreach (var (keyword, exactlyOne) in new[] { ("oneOf", true), ("anyOf", false) })
        {
            if (!s.TryGetProperty(keyword, out var branches))
                continue;
            var results = branches.EnumerateArray().Select(b =>
            {
                var e = new List<string>();
                Check(v, b, file, path, e);
                return e;
            }).ToArray();
            int matches = results.Count(r => r.Count == 0);
            if (matches == 0)
                errors.Add($"{path}: matches no {keyword} branch; closest: {string.Join("; ", results.OrderBy(r => r.Count).First())}");
            else if (exactlyOne && matches > 1)
                errors.Add($"{path}: matches {matches} oneOf branches");
        }
    }

    static bool Is(JsonElement v, string type) => type switch
    {
        "null" => v.ValueKind == JsonValueKind.Null,
        "boolean" => v.ValueKind is JsonValueKind.True or JsonValueKind.False,
        "string" => v.ValueKind == JsonValueKind.String,
        "number" => v.ValueKind == JsonValueKind.Number,
        "integer" => v.ValueKind == JsonValueKind.Number && v.TryGetDecimal(out var d) && d == Math.Truncate(d),
        "object" => v.ValueKind == JsonValueKind.Object,
        "array" => v.ValueKind == JsonValueKind.Array,
        _ => throw new InvalidDataException("unknown type " + type)
    };

    static string Describe(JsonElement v) => v.ValueKind switch
    {
        JsonValueKind.String => "string",
        JsonValueKind.Number => "number " + v.GetRawText(),
        JsonValueKind.True or JsonValueKind.False => "boolean",
        _ => v.ValueKind.ToString().ToLowerInvariant()
    };
}

// Reads tests/contracts and checks a reply envelope plus its Data against the fixture for its operation.
public sealed class ContractSuite(string root)
{
    public ContractSchemas Schemas { get; } = new(root);
    public string Root => root;
    public string[] FixtureOperations => Directory.GetFiles(Path.Combine(root, "operations"), "*.json").Select(f => Schemas.Load("operations/" + Path.GetFileName(f)).GetProperty("operation").GetString()!).Order(StringComparer.Ordinal).ToArray();

    public List<string> CheckReply(JsonElement reply)
    {
        var errors = Schemas.Validate(reply, "envelope.schema.json");
        if (errors.Count > 0)
            return errors;
        if (reply.GetProperty("Error").ValueKind == JsonValueKind.Null)
            errors.AddRange(CheckData(reply.GetProperty("Operation").GetString()!, reply.GetProperty("Data")));
        return errors;
    }

    public List<string> CheckData(string operation, JsonElement data) => Schemas.Validate(data, $"operations/{operation}.json", "/data");

    public sealed record IpcCase(string Name, bool Integrations, bool Snapshot, bool DetailedAccess, bool InProcessOnly, string Request, string Expect, string? MessageContains);

    public IpcCase[] IpcCases(int selfPid, long selfCreated) => Schemas.Load("errors.json").GetProperty("cases").EnumerateArray().Select(c =>
    {
        var state = c.GetProperty("state");
        bool Flag(string name, bool fallback) => state.TryGetProperty(name, out var v) ? v.GetBoolean() : fallback;
        return new IpcCase(c.GetProperty("name").GetString()!, Flag("integrations", true), Flag("snapshot", true), Flag("detailedAccess", false), c.TryGetProperty("transport", out _), c.GetProperty("request").GetString()!.Replace("{selfPid}", selfPid.ToString(System.Globalization.CultureInfo.InvariantCulture)).Replace("{selfCreated}", selfCreated.ToString(System.Globalization.CultureInfo.InvariantCulture)), c.GetProperty("expect").GetString()!, c.TryGetProperty("messageContains", out var m) ? m.GetString() : null);
    }).ToArray();

    public List<string> CheckCase(IpcCase c, string replyLine)
    {
        using var doc = JsonDocument.Parse(replyLine);
        var reply = doc.RootElement;
        var errors = CheckReply(reply);
        var error = reply.TryGetProperty("Error", out var e) ? e : default;
        string actual = error.ValueKind == JsonValueKind.Object ? error.GetProperty("Code").GetString()! : "ok";
        if (actual != c.Expect)
            errors.Add($"expected {c.Expect}, got {actual}: {replyLine[..Math.Min(300, replyLine.Length)]}");
        if (c.MessageContains is { } text && (error.ValueKind != JsonValueKind.Object || !error.GetProperty("Message").GetString()!.Contains(text, StringComparison.Ordinal)))
            errors.Add($"error message does not contain '{text}'");
        return errors;
    }

    public sealed record McpCase(string Name, string Host, string Line, JsonElement Expect);

    public McpCase[] McpCases(string host) => Schemas.Load("mcp/cases.json").GetProperty("cases").EnumerateArray().Where(c => c.GetProperty("host").GetString() == host).Select(c => new McpCase(c.GetProperty("name").GetString()!, host, c.TryGetProperty("raw", out var raw) ? raw.GetString()! : c.GetProperty("request").GetRawText(), c.GetProperty("expect"))).ToArray();

    // reply is the server's output line for the case, or null when it wrote nothing.
    public List<string> CheckMcp(McpCase c, string? reply)
    {
        var errors = new List<string>();
        var x = c.Expect;
        if (x.TryGetProperty("noReply", out _))
        {
            if (reply is not null)
                errors.Add("expected no reply, got " + reply);
            return errors;
        }

        if (reply is null)
            return ["expected a reply, got none"];
        using var doc = JsonDocument.Parse(reply);
        var r = doc.RootElement;
        if (r.GetProperty("jsonrpc").GetString() != "2.0")
            errors.Add("jsonrpc is not 2.0");
        using var request = c.Line.TrimStart().StartsWith('{') && TryParse(c.Line) is { } parsed ? parsed : null;
        if (request is not null && !x.TryGetProperty("id", out _) && request.RootElement.TryGetProperty("id", out var id) && !JsonElement.DeepEquals(id, r.GetProperty("id")))
            errors.Add($"id {r.GetProperty("id").GetRawText()} does not echo {id.GetRawText()}");
        if (x.TryGetProperty("error", out var code))
        {
            if (!r.TryGetProperty("error", out var error) || error.GetProperty("code").GetInt32() != code.GetInt32())
                errors.Add($"expected error {code.GetInt32()}, got {reply}");
            if (x.TryGetProperty("id", out var expectedId) && !JsonElement.DeepEquals(expectedId, r.GetProperty("id")))
                errors.Add("unexpected id " + r.GetProperty("id").GetRawText());
            return errors;
        }

        if (!r.TryGetProperty("result", out var result))
            return [$"expected a result, got {reply}"];
        if (x.TryGetProperty("resultFile", out var file) && !JsonElement.DeepEquals(result, Schemas.Load("mcp/" + file.GetString())))
            errors.Add($"result differs from mcp/{file.GetString()}");
        if (x.TryGetProperty("result", out var expected))
            foreach (var p in expected.EnumerateObject())
            {
                var node = result;
                foreach (var part in p.Name.Split('.'))
                    node = node.ValueKind == JsonValueKind.Object && node.TryGetProperty(part, out var child) ? child : default;
                if (p.Value.ValueKind == JsonValueKind.Object ? node.ValueKind != JsonValueKind.Object : node.ValueKind == JsonValueKind.Undefined || !JsonElement.DeepEquals(node, p.Value))
                    errors.Add($"result.{p.Name} is {(node.ValueKind == JsonValueKind.Undefined ? "missing" : node.GetRawText())}, expected {p.Value.GetRawText()}");
            }

        if (x.TryGetProperty("isError", out var isError))
        {
            if (result.GetProperty("isError").GetBoolean() != isError.GetBoolean())
                errors.Add($"isError is not {isError.GetBoolean()}: {reply}");
            string text = result.GetProperty("content")[0].GetProperty("text").GetString()!;
            if (x.TryGetProperty("textStartsWith", out var prefix) && !text.StartsWith(prefix.GetString()!, StringComparison.Ordinal))
                errors.Add($"text does not start with '{prefix.GetString()}': {text}");
            if (x.TryGetProperty("textIsDataOf", out var op))
            {
                using var data = JsonDocument.Parse(text);
                errors.AddRange(CheckData(op.GetString()!, data.RootElement));
            }
        }

        return errors;
    }

    static JsonDocument? TryParse(string line)
    {
        try
        {
            return JsonDocument.Parse(line);
        }
        catch (JsonException)
        {
            return null;
        }
    }
}
