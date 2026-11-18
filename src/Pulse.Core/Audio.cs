using System.Runtime.InteropServices;

namespace Pulse;
public record AudioSession(string Id, uint Pid, string Name, float Volume, bool Muted);
public static class Audio
{
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    class Enumerator
    {
    }

    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevices
    {
        void EnumAudioEndpoints(int flow, uint mask, out IntPtr devices);
        void GetDefaultAudioEndpoint(int flow, int role, out IDevice endpoint);
        void GetDevice([MarshalAs(UnmanagedType.LPWStr)] string id, out IDevice endpoint);
        void RegisterEndpointNotificationCallback(IntPtr client);
        void UnregisterEndpointNotificationCallback(IntPtr client);
    }

    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevice
    {
        void Activate(ref Guid iid, uint context, IntPtr parameters, [MarshalAs(UnmanagedType.IUnknown)] out object instance);
        void OpenPropertyStore(uint access, out IntPtr store);
        void GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
        void GetState(out uint state);
    }

    [ComImport, Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IManager
    {
        void GetAudioSessionControl(IntPtr id, uint flags, out IntPtr control);
        void GetSimpleAudioVolume(IntPtr id, uint flags, out IntPtr volume);
        void GetSessionEnumerator(out ISessions sessions);
    }

    [ComImport, Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface ISessions
    {
        void GetCount(out int count);
        void GetSession(int index, out IControl control);
    }

    [ComImport, Guid("F4B1A599-7266-4319-A8CA-E70ACB11E8CD"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IControl
    {
        void GetState(out int state);
        void GetDisplayName([MarshalAs(UnmanagedType.LPWStr)] out string name);
        void SetDisplayName([MarshalAs(UnmanagedType.LPWStr)] string name, ref Guid context);
        void GetIconPath([MarshalAs(UnmanagedType.LPWStr)] out string path);
        void SetIconPath([MarshalAs(UnmanagedType.LPWStr)] string path, ref Guid context);
        void GetGroupingParam(out Guid group);
        void SetGroupingParam(ref Guid group, ref Guid context);
        void RegisterAudioSessionNotification(IntPtr events);
        void UnregisterAudioSessionNotification(IntPtr events);
    }

    [ComImport, Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IControl2
    {
        void GetState(out int state);
        void GetDisplayName([MarshalAs(UnmanagedType.LPWStr)] out string name);
        void SetDisplayName([MarshalAs(UnmanagedType.LPWStr)] string name, ref Guid context);
        void GetIconPath([MarshalAs(UnmanagedType.LPWStr)] out string path);
        void SetIconPath([MarshalAs(UnmanagedType.LPWStr)] string path, ref Guid context);
        void GetGroupingParam(out Guid group);
        void SetGroupingParam(ref Guid group, ref Guid context);
        void RegisterAudioSessionNotification(IntPtr events);
        void UnregisterAudioSessionNotification(IntPtr events);
        void GetSessionIdentifier([MarshalAs(UnmanagedType.LPWStr)] out string id);
        void GetSessionInstanceIdentifier([MarshalAs(UnmanagedType.LPWStr)] out string id);
        void GetProcessId(out uint pid);
        [PreserveSig]
        int IsSystemSoundsSession();
        void SetDuckingPreference([MarshalAs(UnmanagedType.Bool)] bool optOut);
    }

    [ComImport, Guid("87CE5498-68D6-44E5-9215-6DA47EF883D8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IVolume
    {
        void SetMasterVolume(float level, ref Guid context);
        void GetMasterVolume(out float level);
        void SetMute([MarshalAs(UnmanagedType.Bool)] bool mute, ref Guid context);
        void GetMute([MarshalAs(UnmanagedType.Bool)] out bool mute);
    }

    static void Visit(Action<IControl2, IVolume> action)
    {
        IDevices? enumerator = null;
        IDevice? endpoint = null;
        IManager? manager = null;
        ISessions? sessions = null;
        try
        {
            enumerator = (IDevices)new Enumerator();
            enumerator.GetDefaultAudioEndpoint(0, 1, out endpoint);
            var iid = new Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F");
            endpoint.Activate(ref iid, 23, IntPtr.Zero, out var obj);
            manager = (IManager)obj;
            manager.GetSessionEnumerator(out sessions);
            sessions.GetCount(out int count);
            for (int i = 0; i < Math.Min(count, 1024); i++)
            {
                IControl? control = null;
                try
                {
                    sessions.GetSession(i, out control);
                    action((IControl2)control, (IVolume)control);
                }
                finally
                {
                    if (control is not null)
                        Marshal.ReleaseComObject(control);
                }
            }
        }
        finally
        {
            if (sessions is not null)
                Marshal.ReleaseComObject(sessions);
            if (manager is not null)
                Marshal.ReleaseComObject(manager);
            if (endpoint is not null)
                Marshal.ReleaseComObject(endpoint);
            if (enumerator is not null)
                Marshal.ReleaseComObject(enumerator);
        }
    }

    public static AudioSession[] Read()
    {
        var rows = new List<AudioSession>();
        Visit((control, volume) =>
        {
            control.GetSessionInstanceIdentifier(out string id);
            control.GetProcessId(out uint pid);
            control.GetDisplayName(out string name);
            volume.GetMasterVolume(out float level);
            volume.GetMute(out bool mute);
            if (string.IsNullOrEmpty(name))
            {
                try
                {
                    using var p = System.Diagnostics.Process.GetProcessById((int)pid);
                    name = p.ProcessName;
                }
                catch (ArgumentException)
                {
                    name = pid == 0 ? "System sounds" : $"Process {pid}";
                }
            }

            rows.Add(new(id, pid, name, level, mute));
        });
        return rows.ToArray();
    }

    public static void Set(string instanceId, float level, bool mute)
    {
        bool found = false;
        Visit((control, volume) =>
        {
            control.GetSessionInstanceIdentifier(out string id);
            if (id != instanceId)
                return;
            var context = Guid.Empty;
            volume.SetMasterVolume(Math.Clamp(level, 0, 1), ref context);
            volume.SetMute(mute, ref context);
            found = true;
        });
        if (!found)
            throw new InvalidOperationException("Audio session exited; refresh before retrying");
    }
}
