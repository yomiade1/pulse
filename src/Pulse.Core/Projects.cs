using System.Text.Json.Serialization;
using System.Runtime.InteropServices;

namespace Pulse;
public record ProjectProcess(int Pid, [property: JsonNumberHandling(JsonNumberHandling.WriteAsString | JsonNumberHandling.AllowReadingFromString)] long Created, string Name, double? Cpu, long? PrivateBytes, string Evidence);
public record ProjectRow(string Root, ProjectProcess[] Processes);
public record ProjectInventory(DateTimeOffset At, ProjectRow[] Projects, int Unassociated, string Coverage);
public static class Projects
{
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CommandLineToArgvW(string text, out int count);
    [DllImport("kernel32.dll")]
    static extern IntPtr LocalFree(IntPtr pointer);
    public static string[] Arguments(string command)
    {
        var pointer = CommandLineToArgvW(command, out int count);
        if (pointer == IntPtr.Zero)
            return[];
        try
        {
            if (count < 0 || count > 4096)
                return[];
            return Enumerable.Range(0, count).Select(i => Marshal.PtrToStringUni(Marshal.ReadIntPtr(pointer, i * IntPtr.Size)) ?? "").ToArray();
        }
        finally
        {
            LocalFree(pointer);
        }
    }

    static bool Under(string path, string root)
    {
        try
        {
            string full = Path.GetFullPath(path);
            return full.Equals(root, StringComparison.OrdinalIgnoreCase) || full.StartsWith(root.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase);
        }
        catch (Exception e)when (e is ArgumentException or NotSupportedException or PathTooLongException)
        {
            return false;
        }
    }

    public static ProjectInventory Read(string[] roots, ProcessRow[] processes, bool inspectArguments)
    {
        var normalized = roots.Where(Path.IsPathFullyQualified).Select(Path.GetFullPath).Distinct(StringComparer.OrdinalIgnoreCase).OrderByDescending(r => r.Length).ToArray();
        var members = normalized.ToDictionary(r => r, _ => new List<ProjectProcess>(), StringComparer.OrdinalIgnoreCase);
        int unassociated = 0, inspected = 0;
        foreach (var p in processes)
        {
            string? root = p.Path is null ? null : normalized.FirstOrDefault(r => Under(p.Path, r));
            string evidence = "Executable path under configured root";
            if (root is null && inspectArguments && inspected < 256 && new[]
            {
                "node",
                "python",
                "python3",
                "dotnet",
                "java",
                "ruby",
                "php",
                "bun",
                "deno"
            }.Contains(p.Name, StringComparer.OrdinalIgnoreCase))
            {
                inspected++;
                string? command = ProcessDetails.ReadCommandLine(p);
                if (command is not null)
                {
                    var paths = Arguments(command).Select(a => a.StartsWith("--", StringComparison.Ordinal) && a.Contains('=') ? a[(a.IndexOf('=') + 1)..] : a).Where(Path.IsPathFullyQualified).ToArray();
                    root = normalized.FirstOrDefault(r => paths.Any(path => Under(path, r)));
                    evidence = "Absolute developer command-line argument under configured root (opt-in)";
                }
            }

            if (root is null)
            {
                unassociated++;
                continue;
            }

            members[root].Add(new(p.Pid, p.Created, p.Name, p.Cpu, p.PrivateBytes, evidence));
        }

        return new(DateTimeOffset.UtcNow, members.Select(p => new ProjectRow(p.Key, p.Value.ToArray())).ToArray(), unassociated, $"Executable paths{(inspectArguments ? " and up to 256 developer-process command lines" : " only")}; relative arguments/CWD/ancestry remain unresolved. Nested roots use the deepest matching root; project files are not crawled.");
    }
}
