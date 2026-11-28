using System.Text.Json.Serialization;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text.Json;
using Microsoft.Win32.SafeHandles;

namespace Pulse;
public record ActionAssessment(int Pid, [property: JsonNumberHandling(JsonNumberHandling.WriteAsString | JsonNumberHandling.AllowReadingFromString)] long Created, string Verdict, string[] Reasons, bool GracefulAvailable, bool ForceAvailable);
public record ActionResult(string Status, string Message);
public static class Actions
{
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool OpenProcessToken(IntPtr process, uint access, out SafeAccessTokenHandle token);
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool GetTokenInformation(SafeAccessTokenHandle token, int kind, IntPtr data, int size, out int returned);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool IsProcessCritical(IntPtr process, [MarshalAs(UnmanagedType.Bool)] out bool critical);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr OpenSCManagerW(string? machine, string? database, uint access);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool EnumServicesStatusExW(IntPtr manager, int level, uint type, uint state, IntPtr buffer, uint size, out uint needed, out uint count, ref uint resume, string? group);
    [DllImport("advapi32.dll")]
    static extern bool CloseServiceHandle(IntPtr handle);
    [StructLayout(LayoutKind.Sequential)]
    struct Service
    {
        public IntPtr Name, DisplayName;
        public uint Type, State, Controls, WinExit, ServiceExit, Checkpoint, WaitHint, Pid, Flags;
    }

    static readonly object auditLock = new();
    public static ActionAssessment Assess(ProcessRow row)
    {
        try
        {
            using var process = Process.GetProcessById(row.Pid);
            return Assess(row, process);
        }
        catch (Exception e)when (e is ArgumentException or Win32Exception or InvalidOperationException)
        {
            return new(row.Pid, row.Created, "blocked", ["Process exited or cannot be inspected: " + e.Message], false, false);
        }
    }

    // Facts about the live process the guard rules are evaluated against. Null means "could not be determined".
    // Gathered by Observe on Windows; constructed directly by tests and by other hosts checking the same rules.
    public sealed record GuardFacts(int Pid, long StartTicks, int SelfPid, bool? Critical, string? ExecutablePath, bool ExecutableAccessDenied, bool SameUser, bool? HostsService, bool InRequestingAncestry, string? AncestryProblem, bool HasMainWindow, string WindowsDirectory);

    // The kill-guard rules. Pure: the verdict depends only on the requested row and the observed facts.
    // Every failed rule adds its reason; any reason blocks. Unknown facts block (fail closed).
    public static ActionAssessment Evaluate(ProcessRow row, GuardFacts f)
    {
        var reasons = new List<string>();
        if (f.StartTicks != row.Created)
            reasons.Add("PID now identifies a different process instance");
        if (f.Pid == f.SelfPid || f.Pid <= 4)
            reasons.Add("The monitor and system processes are protected");
        if (f.Critical is null)
            reasons.Add("Critical-process status is unknown");
        else if (f.Critical == true)
            reasons.Add("Windows critical process");
        if (f.ExecutableAccessDenied)
            reasons.Add("Executable access denied");
        else if (f.ExecutablePath is null)
            reasons.Add("Executable identity unavailable");
        else if (f.ExecutablePath.StartsWith(f.WindowsDirectory.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase))
            reasons.Add("Windows system executables are protected");
        if (!f.SameUser)
            reasons.Add("Other-user or unresolved process owner");
        if (f.HostsService is null)
            reasons.Add("Cannot establish whether this process hosts a Windows service");
        else if (f.HostsService == true)
            reasons.Add("Windows service process; manage it through Services");
        if (f.InRequestingAncestry)
            reasons.Add("The monitor's requesting process ancestry is protected");
        if (f.AncestryProblem is { } problem)
            reasons.Add(problem);
        bool blocked = reasons.Count > 0;
        if (!blocked)
            reasons.Add("Unsaved work and impact on child processes are unknown. Human confirmation is required; force can lose data.");
        return new(row.Pid, row.Created, blocked ? "blocked" : "human_review", reasons.ToArray(), !blocked && f.HasMainWindow, !blocked);
    }

    // Checks that need no live process: human confirmation is mandatory and force requires the exact typed name.
    public static ActionResult? Precheck(ProcessRow row, bool force, bool humanConfirmed, string? confirmationName)
    {
        if (!humanConfirmed)
            return new("refused", "Human confirmation is required; noninteractive bypass is not supported");
        if (force && confirmationName != row.Name)
            return new("refused", "Type the exact process name to confirm force termination");
        return null;
    }

    static ActionAssessment Assess(ProcessRow row, Process p) => Evaluate(row, Observe(row, p));

    static GuardFacts Observe(ProcessRow row, Process p)
    {
        bool? critical = IsProcessCritical(p.Handle, out bool isCritical) ? isCritical : null;
        string? path = null;
        bool denied = false;
        try
        {
            path = p.MainModule?.FileName;
        }
        catch (Win32Exception)
        {
            denied = true;
        }

        bool? service;
        try
        {
            service = ServicePids().Contains(p.Id);
        }
        catch (Win32Exception)
        {
            service = null;
        }

        bool inAncestry = false;
        string? ancestryProblem = null;
        try
        {
            using var self = Process.GetCurrentProcess();
            int pid = self.Id;
            long childCreated = long.MaxValue;
            var seen = new HashSet<int>();
            while (pid > 0 && seen.Add(pid))
            {
                using var ancestor = Process.GetProcessById(pid);
                long created = ancestor.StartTime.ToUniversalTime().Ticks;
                if (created > childCreated)
                    break;
                if (pid == p.Id && created == row.Created)
                    inAncestry = true;
                childCreated = created;
                int? parent = ProcessDetails.ParentId(ancestor);
                if (parent is null)
                {
                    ancestryProblem = "Requesting ancestry cannot be verified";
                    break;
                }

                pid = parent.Value;
            }
        }
        catch (ArgumentException)
        { /* Exited ancestor cannot be a live action target. */
        }
        catch (Exception e)when (e is Win32Exception or InvalidOperationException)
        {
            ancestryProblem = "Requesting ancestry cannot be inspected";
        }

        return new(p.Id, p.StartTime.ToUniversalTime().Ticks, Environment.ProcessId, critical, path, denied, SameUser(p), service, inAncestry, ancestryProblem, p.MainWindowHandle != IntPtr.Zero, Environment.GetFolderPath(Environment.SpecialFolder.Windows));
    }

    static bool SameUser(Process p)
    {
        if (!OpenProcessToken(p.Handle, 8, out var token))
            return false;
        using (token)
        {
            GetTokenInformation(token, 1, IntPtr.Zero, 0, out int size);
            if (size <= 0 || size > 65536)
                return false;
            var buffer = Marshal.AllocHGlobal(size);
            try
            {
                return GetTokenInformation(token, 1, buffer, size, out _) && new SecurityIdentifier(Marshal.ReadIntPtr(buffer)).Value == WindowsIdentity.GetCurrent().User!.Value;
            }
            finally
            {
                Marshal.FreeHGlobal(buffer);
            }
        }
    }

    static HashSet<int> ServicePids()
    {
        var manager = OpenSCManagerW(null, null, 4);
        if (manager == IntPtr.Zero)
            throw new Win32Exception();
        try
        {
            uint resume = 0;
            EnumServicesStatusExW(manager, 0, 0x30, 3, IntPtr.Zero, 0, out uint needed, out _, ref resume, null);
            if (needed == 0 || needed > 4 * 1024 * 1024)
                throw new Win32Exception();
            var buffer = Marshal.AllocHGlobal((int)needed);
            try
            {
                resume = 0;
                if (!EnumServicesStatusExW(manager, 0, 0x30, 3, buffer, needed, out _, out uint count, ref resume, null) || resume != 0 || count > needed / Marshal.SizeOf<Service>())
                    throw new Win32Exception();
                var pids = new HashSet<int>();
                for (int i = 0; i < count; i++)
                    pids.Add((int)Marshal.PtrToStructure<Service>(IntPtr.Add(buffer, i * Marshal.SizeOf<Service>())).Pid);
                return pids;
            }
            finally
            {
                Marshal.FreeHGlobal(buffer);
            }
        }
        finally
        {
            CloseServiceHandle(manager);
        }
    }

    public static ActionResult Execute(ProcessRow row, bool force, bool humanConfirmed, string? confirmationName = null)
    {
        if (Precheck(row, force, humanConfirmed, confirmationName) is { } refused)
            return refused;
        try
        {
            using var p = Process.GetProcessById(row.Pid);
            _ = p.Handle;
            var assessment = Assess(row, p);
            Audit(new { at = DateTimeOffset.UtcNow, request = force ? "force" : "graceful", row.Pid, row.Created, assessment });
            if (assessment.Verdict == "blocked")
                return new("refused", string.Join("; ", assessment.Reasons));
            bool sent;
            if (force)
            {
                p.Kill(false);
                sent = true;
            }
            else
                sent = p.CloseMainWindow();
            var result = new ActionResult(sent ? "requested" : "no_window", force ? "Termination requested for the verified process instance only; descendants were not terminated." : sent ? "Window close requested. The app may prompt to save or refuse to close." : "No closeable main window was found.");
            try
            {
                Audit(new { at = DateTimeOffset.UtcNow, row.Pid, row.Created, result });
            }
            catch (Exception e)when (e is IOException or UnauthorizedAccessException)
            {
                return new("action_requested_audit_failed", result.Message + " Audit result failed: " + e.Message);
            }

            return result;
        }
        catch (Exception e)when (e is ArgumentException or InvalidOperationException or Win32Exception or IOException or UnauthorizedAccessException)
        {
            return new("failed", e.Message);
        }
    }

    static void Audit(object value)
    {
        lock (auditLock)
        {
            Directory.CreateDirectory(DataPaths.Root);
            string path = Path.Combine(DataPaths.Root, "action-audit.jsonl");
            if (File.Exists(path) && new FileInfo(path).Length > 1024 * 1024)
                File.Move(path, path + ".1", true);
            File.AppendAllText(path, JsonSerializer.Serialize(value) + Environment.NewLine);
        }
    }
}
