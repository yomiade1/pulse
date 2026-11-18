using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Cryptography.X509Certificates;

namespace Pulse;
public record ProcessDetail(ProcessRow Process, string Lifecycle, string? CommandLine, string? Version, string Architecture, ProcessRow? Parent, string Signature, string? Publisher, long? UserTicks, long? KernelTicks, long? PeakWorkingSet, int? Handles, string[] Issues);
public static class ProcessDetails
{
    [StructLayout(LayoutKind.Sequential)]
    struct Basic
    {
        public IntPtr Reserved, Peb, Reserved2, Reserved3, Pid, Parent;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Unicode
    {
        public ushort Length, Maximum;
        public IntPtr Buffer;
    }

    [DllImport("ntdll.dll")]
    static extern int NtQueryInformationProcess(IntPtr process, int kind, IntPtr data, int size, out int returned);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool IsWow64Process2(IntPtr process, out ushort machine, out ushort native);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct FileInfo
    {
        public uint Size;
        [MarshalAs(UnmanagedType.LPWStr)]
        public string Path;
        public IntPtr File, KnownSubject;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct TrustData
    {
        public uint Size;
        public IntPtr Callback, Client;
        public uint Ui, Revocation, Choice;
        public IntPtr File;
        public uint StateAction;
        public IntPtr State, Url;
        public uint Flags, Context;
    }

    [DllImport("wintrust.dll", ExactSpelling = true)]
    static extern int WinVerifyTrust(IntPtr window, ref Guid action, ref TrustData data);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern Microsoft.Win32.SafeHandles.SafeProcessHandle OpenProcess(uint rights, bool inherit, int pid);
    internal static Microsoft.Win32.SafeHandles.SafeProcessHandle QueryHandle(int pid) => OpenProcess(0x1000, false, pid);
    internal static int? ParentId(Process p)
    {
        using var handle = QueryHandle(p.Id);
        if (handle.IsInvalid)
            return null;
        int size = Marshal.SizeOf<Basic>();
        var buffer = Marshal.AllocHGlobal(size);
        try
        {
            return NtQueryInformationProcess(handle.DangerousGetHandle(), 0, buffer, size, out _) == 0 ? checked((int)Marshal.PtrToStructure<Basic>(buffer).Parent) : null;
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }

    [DllImport("kernel32.dll")]
    static extern bool GetProcessTimes(Microsoft.Win32.SafeHandles.SafeProcessHandle process, out long created, out long exited, out long kernel, out long user);
    internal static string? ReadCommandLine(ProcessRow row)
    {
        using var handle = QueryHandle(row.Pid);
        if (handle.IsInvalid || !GetProcessTimes(handle, out long created, out _, out _, out _) || DateTime.FromFileTimeUtc(created).Ticks != row.Created)
            return null;
        NtQueryInformationProcess(handle.DangerousGetHandle(), 60, IntPtr.Zero, 0, out int size);
        if (size <= 0 || size > 128 * 1024)
            return null;
        var buffer = Marshal.AllocHGlobal(size);
        try
        {
            if (NtQueryInformationProcess(handle.DangerousGetHandle(), 60, buffer, size, out _) != 0)
                return null;
            var text = Marshal.PtrToStructure<Unicode>(buffer);
            long start = buffer.ToInt64(), pointer = text.Buffer.ToInt64();
            return text.Length % 2 == 0 && pointer >= start && pointer + text.Length <= start + size ? Marshal.PtrToStringUni(text.Buffer, text.Length / 2) : null;
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }

    public static ProcessDetail Read(ProcessRow row, bool arguments)
    {
        var issues = new List<string>();
        string? command = null, version = null, publisher = null;
        string arch = "Unavailable", signature = "Unavailable";
        ProcessRow? parent = null;
        long? user = null, kernel = null, peak = null;
        int? handles = null;
        try
        {
            using var p = Process.GetProcessById(row.Pid);
            if (p.StartTime.ToUniversalTime().Ticks != row.Created)
                return new(row, "Exited or PID reused", null, null, arch, null, signature, null, null, null, null, null, []);
            user = p.UserProcessorTime.Ticks;
            kernel = p.PrivilegedProcessorTime.Ticks;
            peak = p.PeakWorkingSet64;
            handles = p.HandleCount;
            row = row with
            {
                Threads = p.Threads.Count
            };
            if (IsWow64Process2(p.Handle, out ushort machine, out ushort native))
                arch = Machine(machine == 0 ? native : machine) + (machine == 0 ? " (native)" : " (emulated)");
            if (ParentId(p)is int parentPid)
            {
                try
                {
                    using var pp = Process.GetProcessById(parentPid);
                    long pc = pp.StartTime.ToUniversalTime().Ticks;
                    if (pc <= row.Created)
                        parent = new(parentPid, pc, pp.ProcessName, null, null, 0, 0, 0, "Parent PID and creation ordering verified; historical ancestry not proven");
                }
                catch (Exception e)when (e is ArgumentException or InvalidOperationException or Win32Exception)
                {
                    issues.Add("Parent no longer accessible");
                }
            }

            if (arguments)
            {
                command = ReadCommandLine(row);
                if (command is null)
                    issues.Add("Command line unavailable / access denied");
            }
        }
        catch (Exception e)when (e is ArgumentException or InvalidOperationException or Win32Exception)
        {
            return new(row, "Exited or inaccessible", null, null, arch, null, signature, null, null, null, null, null, [e.Message]);
        }

        if (row.Path is { } path)
        {
            try
            {
                version = FileVersionInfo.GetVersionInfo(path).FileVersion;
                (signature, publisher) = Verify(path);
            }
            catch (Exception e)when (e is IOException or Win32Exception or UnauthorizedAccessException or System.Security.Cryptography.CryptographicException)
            {
                issues.Add(e.Message);
            }
        }

        return new(row, "Live at inspection", command, version, arch, parent, signature, publisher, user, kernel, peak, handles, issues.ToArray());
    }

    static string Machine(ushort value) => value switch
    {
        0x8664 => "x64",
        0x14c => "x86",
        0xaa64 => "ARM64",
        _ => $"0x{value:x}"};
    [DllImport("wintrust.dll")]
    static extern IntPtr WTHelperProvDataFromStateData(IntPtr state);
    [DllImport("wintrust.dll")]
    static extern IntPtr WTHelperGetProvSignerFromChain(IntPtr provider, uint index, [MarshalAs(UnmanagedType.Bool)] bool counterSigner, uint counterIndex);
    [DllImport("wintrust.dll")]
    static extern IntPtr WTHelperGetProvCertFromChain(IntPtr signer, uint index);
    [StructLayout(LayoutKind.Sequential)]
    struct ProviderCertificate
    {
        public uint Size;
        public IntPtr Context;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct CertificateContext
    {
        public uint Encoding;
        public IntPtr Bytes;
        public uint Length;
        public IntPtr Info, Store;
    }

    static (string Trust, string? Publisher) Verify(string path)
    {
        var file = new FileInfo
        {
            Size = (uint)Marshal.SizeOf<FileInfo>(),
            Path = path
        };
        var pointer = Marshal.AllocHGlobal(Marshal.SizeOf<FileInfo>());
        var action = new Guid("00AAC56B-CD44-11d0-8CC2-00C04FC295EE");
        var data = new TrustData
        {
            Size = (uint)Marshal.SizeOf<TrustData>(),
            Ui = 2,
            Choice = 1,
            File = pointer,
            Flags = 0x1000,
            StateAction = 1
        };
        try
        {
            Marshal.StructureToPtr(file, pointer, false);
            int result = WinVerifyTrust(new IntPtr(-1), ref action, ref data);
            string? publisher = null;
            if (data.State != IntPtr.Zero)
            {
                var provider = WTHelperProvDataFromStateData(data.State);
                if (provider != IntPtr.Zero)
                {
                    var signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
                    if (signer != IntPtr.Zero)
                    {
                        var certificate = WTHelperGetProvCertFromChain(signer, 0);
                        if (certificate != IntPtr.Zero)
                        {
                            var context = Marshal.PtrToStructure<ProviderCertificate>(certificate).Context;
                            if (context != IntPtr.Zero)
                            {
                                var encoded = Marshal.PtrToStructure<CertificateContext>(context);
                                if (encoded.Bytes != IntPtr.Zero && encoded.Length > 0 && encoded.Length <= 1024 * 1024)
                                {
                                    var bytes = new byte[encoded.Length];
                                    Marshal.Copy(encoded.Bytes, bytes, 0, bytes.Length);
                                    using var cert = X509CertificateLoader.LoadCertificate(bytes);
                                    publisher = cert.Subject;
                                }
                            }
                        }
                    }
                }
            }

            return (result == 0 ? "On-disk Authenticode trusted (offline; revocation not checked)" : $"On-disk signature not verified: 0x{result:x8} (unsigned or offline trust failure)", publisher);
        }
        finally
        {
            if (data.State != IntPtr.Zero)
            {
                data.StateAction = 2;
                WinVerifyTrust(new IntPtr(-1), ref action, ref data);
            }

            Marshal.DestroyStructure<FileInfo>(pointer);
            Marshal.FreeHGlobal(pointer);
        }
    }
}
