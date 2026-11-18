using System.Runtime.InteropServices;

namespace Pulse;
public record BluetoothDevice(string Address, string Name, bool Connected, bool Paired, string Battery);
public static class Bluetooth
{
    [StructLayout(LayoutKind.Sequential)]
    struct Search
    {
        public uint Size;
        [MarshalAs(UnmanagedType.Bool)]
        public bool Authenticated, Remembered, Unknown, Connected, Inquiry;
        public byte Timeout;
        public IntPtr Radio;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Time
    {
        public ushort Year, Month, DayOfWeek, Day, Hour, Minute, Second, Milliseconds;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Device
    {
        public uint Size;
        public ulong Address;
        public uint Class;
        [MarshalAs(UnmanagedType.Bool)]
        public bool Connected, Remembered, Authenticated;
        public Time Seen, Used;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 248)]
        public string Name;
    }

    [DllImport("bthprops.cpl", SetLastError = true)]
    static extern IntPtr BluetoothFindFirstDevice(ref Search search, ref Device device);
    [DllImport("bthprops.cpl", SetLastError = true)]
    static extern bool BluetoothFindNextDevice(IntPtr search, ref Device device);
    [DllImport("bthprops.cpl")]
    static extern bool BluetoothFindDeviceClose(IntPtr search);
    public static BluetoothDevice[] Read()
    {
        var search = new Search
        {
            Size = (uint)Marshal.SizeOf<Search>(),
            Authenticated = true,
            Remembered = true,
            Unknown = false,
            Connected = true,
            Inquiry = false
        };
        var device = new Device
        {
            Size = (uint)Marshal.SizeOf<Device>(),
            Name = ""
        };
        var handle = BluetoothFindFirstDevice(ref search, ref device);
        if (handle == IntPtr.Zero)
        {
            int error = Marshal.GetLastWin32Error();
            if (error == 259 || error == 0)
                return[];
            throw new System.ComponentModel.Win32Exception(error);
        }

        var rows = new List<BluetoothDevice>();
        try
        {
            do
            {
                rows.Add(new(device.Address.ToString("X12"), device.Name, device.Connected, device.Authenticated, "Not exposed by classic Bluetooth API"));
                device.Size = (uint)Marshal.SizeOf<Device>();
            }
            while (rows.Count < 1024 && BluetoothFindNextDevice(handle, ref device));
        }
        finally
        {
            BluetoothFindDeviceClose(handle);
        }

        return rows.ToArray();
    }
}
