using Pulse;

namespace Pulse.Tests;
internal static class ProviderFixtures
{
    public static void Run()
    {
        var at = DateTimeOffset.UtcNow;
        var valid = Agents.Metadata("Codex", "{\"type\":\"session_meta\",\"payload\":{\"id\":\"fixture\",\"cwd\":\"C:\\\\demo\"}}", "fixture.jsonl", at);
        if (valid?.Id != "fixture" || valid.Source != "fixture.jsonl" || !valid.State.StartsWith("unknown"))
            throw new Exception("Agent metadata provenance/state");
        foreach (var malformed in new[]
        {
            "[]",
            "{",
            "{\"type\":42}",
            "{\"type\":\"session_meta\",\"payload\":[]}",
            "{\"type\":\"session_meta\",\"payload\":{\"id\":42}}"
        }

        )
            if (Agents.Metadata("Codex", malformed, "fixture", at)is not null)
                throw new Exception("Unknown or malformed session schema accepted");
        Console.WriteLine("PASS: provider metadata shape, provenance, unknown state and malformed/truncated JSON fixtures.");
    }
}
