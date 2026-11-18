using System.Diagnostics;

namespace Pulse;
public record WakeReport(DateTimeOffset At, string Status, int? ExitCode, string Output);
public static class WakeDiagnostics
{
    public static bool Elevated
    {
        get
        {
            using var identity = System.Security.Principal.WindowsIdentity.GetCurrent();
            return new System.Security.Principal.WindowsPrincipal(identity).IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator);
        }
    }

    public static async Task<WakeReport> Read(CancellationToken ct)
    {
        // powercfg /requests refuses non-elevated callers; report that directly instead of spawning a process that must fail.
        if (!Elevated)
            return new(DateTimeOffset.UtcNow, "requires_elevation", null, "Windows only reports power requests to administrators. Run 'powercfg /requests' from an elevated terminal. Pulse does not request elevation.");
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(3000);
        using var p = new Process
        {
            StartInfo = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "powercfg.exe"), "/requests")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true
            }
        };
        try
        {
            p.Start();
            _ = p.Handle;
            var stdout = ReadBounded(p.StandardOutput, timeout.Token);
            var stderr = ReadBounded(p.StandardError, timeout.Token);
            await p.WaitForExitAsync(timeout.Token);
            string output = await stdout + "\n" + await stderr;
            return new(DateTimeOffset.UtcNow, p.ExitCode == 0 ? "available" : "unavailable (may require administrator inspection)", p.ExitCode, output);
        }
        catch (Exception e)when (e is IOException or System.ComponentModel.Win32Exception or OperationCanceledException)
        {
            return new(DateTimeOffset.UtcNow, "unavailable", null, e.Message);
        }
        finally
        {
            try
            {
                if (p.Id > 0 && !p.HasExited)
                    p.Kill();
            }
            catch (InvalidOperationException)
            {
            }
        }
    }

    static async Task<string> ReadBounded(StreamReader reader, CancellationToken ct)
    {
        var buffer = new char[2048];
        var text = new System.Text.StringBuilder();
        int n;
        while ((n = await reader.ReadAsync(buffer.AsMemory(), ct)) > 0)
        {
            if (text.Length + n > 65536)
                throw new IOException("Diagnostic output exceeds 64 KiB limit");
            text.Append(buffer, 0, n);
        }

        return text.ToString();
    }
}
