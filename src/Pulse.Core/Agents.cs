using System.Text;
using System.Text.Json;

namespace Pulse;
public record AgentSession(string Provider, string Id, string? Project, string Source, DateTimeOffset Modified, string State, string Schema);
public record AgentInventory(DateTimeOffset At, AgentSession[] Sessions, string[] Issues);
public static class Agents
{
    public static AgentInventory Read()
    {
        var rows = new List<AgentSession>();
        var issues = new List<string>();
        string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        foreach (var(provider, root)in new[]
        {
            ("Codex", Path.Combine(home, ".codex", "sessions")),
            ("Claude", Path.Combine(home, ".claude", "projects"))
        }

        )
        {
            if (!Directory.Exists(root))
                continue;
            var files = new List<FileInfo>();
            var directories = new Queue<(string Path, int Depth)>();
            directories.Enqueue((root, 0));
            int visited = 0;
            while (directories.Count > 0 && visited++ < 2000 && files.Count < 10000)
            {
                var(directory, depth) = directories.Dequeue();
                try
                {
                    foreach (var f in Directory.EnumerateFiles(directory, "*.jsonl").Take(10000 - files.Count))
                    {
                        var info = new FileInfo(f);
                        if ((info.Attributes & FileAttributes.ReparsePoint) == 0)
                            files.Add(info);
                    }

                    if (depth < 4)
                        foreach (var sub in Directory.EnumerateDirectories(directory).Take(2000 - directories.Count))
                        {
                            if ((File.GetAttributes(sub) & FileAttributes.ReparsePoint) == 0)
                                directories.Enqueue((sub, depth + 1));
                        }
                }
                catch (Exception e)when (e is IOException or UnauthorizedAccessException)
                {
                    issues.Add(provider + ": " + e.Message);
                }
            }

            if (visited >= 2000 || files.Count >= 10000)
                issues.Add(provider + ": scan truncated by directory/file bound");
            if (files.Count > 32)
                issues.Add(provider + ": only newest 32 of " + files.Count + " candidate logs examined");
            foreach (var file in files.OrderByDescending(f => f.LastWriteTimeUtc).Take(32))
            {
                try
                {
                    using var stream = new FileStream(file.FullName, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                    var bytes = new byte[(int)Math.Min(128 * 1024, stream.Length)];
                    int length = stream.Read(bytes);
                    string text = Encoding.UTF8.GetString(bytes, 0, length);
                    bool recognized = false;
                    foreach (var line in text.Split('\n').Take(64))
                    {
                        if (Metadata(provider, line, file.FullName, new DateTimeOffset(file.LastWriteTimeUtc))is { } session)
                        {
                            rows.Add(session);
                            recognized = true;
                            break;
                        }
                    }

                    if (!recognized)
                        issues.Add(file.FullName + ": no supported session metadata in the examined prefix; schema/coverage unknown");
                }
                catch (Exception e)when (e is IOException or UnauthorizedAccessException)
                {
                    issues.Add(file.FullName + ": " + e.Message);
                }
            }
        }

        return new(DateTimeOffset.UtcNow, rows.DistinctBy(r => (r.Provider, r.Id)).ToArray(), issues.ToArray());
    }

    public static AgentSession? Metadata(string provider, string line, string source, DateTimeOffset modified)
    {
        if (string.IsNullOrWhiteSpace(line))
            return null;
        try
        {
            using var json = JsonDocument.Parse(line);
            var root = json.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
                return null;
            string? id, cwd;
            string schema;
            if (provider == "Codex")
            {
                if (!root.TryGetProperty("type", out var type) || type.ValueKind != JsonValueKind.String || type.GetString() != "session_meta" || !root.TryGetProperty("payload", out var payload) || payload.ValueKind != JsonValueKind.Object)
                    return null;
                id = String(payload, "id");
                cwd = String(payload, "cwd");
                schema = "Codex session_meta payload; metadata only";
            }
            else if (provider == "Claude")
            {
                id = String(root, "sessionId");
                cwd = String(root, "cwd");
                schema = "Claude JSONL sessionId/cwd metadata only";
            }
            else
                return null;
            return string.IsNullOrEmpty(id) ? null : new(provider, id, cwd, source, modified, "unknown (log metadata does not prove active work)", schema);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    static string? String(JsonElement root, string key) => root.TryGetProperty(key, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;
}
