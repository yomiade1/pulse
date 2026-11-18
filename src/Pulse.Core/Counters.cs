using System.Runtime.InteropServices;

namespace Pulse;
public sealed class Counters : IDisposable
{
    IntPtr query;
    readonly Dictionary<string, IntPtr> counters = new();
    bool sampled;
    public Metric[] CoreCpu { get; private set; } = [];

    [DllImport("pdh.dll")]
    static extern uint PdhOpenQueryW(IntPtr source, IntPtr user, out IntPtr query);
    [DllImport("pdh.dll", CharSet = CharSet.Unicode)]
    static extern uint PdhAddEnglishCounterW(IntPtr query, string path, IntPtr user, out IntPtr counter);
    [DllImport("pdh.dll")]
    static extern uint PdhCollectQueryData(IntPtr query);
    [DllImport("pdh.dll")]
    static extern uint PdhGetFormattedCounterValue(IntPtr counter, uint format, IntPtr type, out CounterValue value);
    [DllImport("pdh.dll")]
    static extern uint PdhGetFormattedCounterArrayW(IntPtr counter, uint format, ref uint size, out uint count, IntPtr values);
    [DllImport("pdh.dll")]
    static extern uint PdhCloseQuery(IntPtr query);
    [StructLayout(LayoutKind.Sequential)]
    struct CounterValue
    {
        public uint Status;
        public double Value;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Item
    {
        public IntPtr Name;
        public CounterValue Value;
    }

    public Counters(bool includeGpu = true)
    {
        if (PdhOpenQueryW(IntPtr.Zero, IntPtr.Zero, out query) != 0)
            return;
        if (includeGpu)
            Add("gpu", @"\GPU Engine(*)\Utilization Percentage");
        Add("read", @"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
        Add("write", @"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
        Add("cores", @"\Processor Information(*)\% Processor Time");
    }

    void Add(string key, string path)
    {
        if (PdhAddEnglishCounterW(query, path, IntPtr.Zero, out var handle) == 0)
            counters[key] = handle;
    }

    static (string Name, double Value)[]? ArrayValues(IntPtr handle)
    {
        uint size = 0;
        uint code = PdhGetFormattedCounterArrayW(handle, 0x200, ref size, out _, IntPtr.Zero);
        if (code != 0x800007d2 && code != 0)
            return null;
        for (int attempt = 0; attempt < 3; attempt++)
        {
            if (size == 0 || size > 4 * 1024 * 1024)
                return null;
            int allocated = (int)size;
            var buffer = Marshal.AllocHGlobal(allocated);
            try
            {
                code = PdhGetFormattedCounterArrayW(handle, 0x200, ref size, out uint count, buffer);
                if (code == 0x800007d2)
                    continue;
                if (code != 0 || count > allocated / Marshal.SizeOf<Item>())
                    return null;
                var values = new List<(string, double)>();
                for (int i = 0; i < count; i++)
                {
                    var item = Marshal.PtrToStructure<Item>(IntPtr.Add(buffer, i * Marshal.SizeOf<Item>()));
                    if (item.Value.Status <= 1 && double.IsFinite(item.Value.Value))
                        values.Add((Marshal.PtrToStringUni(item.Name) ?? "unknown", item.Value.Value));
                }

                return values.ToArray();
            }
            finally
            {
                Marshal.FreeHGlobal(buffer);
            }
        }

        return null;
    }

    public Dictionary<string, Metric> Sample(bool validInterval)
    {
        var result = new Dictionary<string, Metric>();
        bool ok = query != IntPtr.Zero && PdhCollectQueryData(query) == 0;
        bool ready = ok && sampled && validInterval;
        CoreCpu = [];
        if (ready && counters.TryGetValue("cores", out var coreHandle) && ArrayValues(coreHandle)is { } cores)
            CoreCpu = cores.Where(c => !c.Name.Contains("_Total", StringComparison.OrdinalIgnoreCase)).Select(c => new Metric(Math.Clamp(c.Value, 0, 100), "%", "PDH processor " + c.Name)).ToArray();
        foreach (string key in new[]
        {
            "gpu",
            "read",
            "write"
        }

        )
        {
            string unit = key == "gpu" ? "%" : "B/s";
            string source = key == "gpu" ? "PDH busiest GPU engine (not sum of engines)" : "PDH all physical disks";
            double? value = null;
            string status = "unsupported";
            if (counters.TryGetValue(key, out var handle))
            {
                status = !sampled || !validInterval ? "warming up" : "unavailable";
                if (ready)
                {
                    if (key == "gpu")
                    {
                        var values = ArrayValues(handle);
                        if (values is { Length: > 0 })
                            value = Math.Clamp(values.Max(v => v.Value), 0, 100);
                    }
                    else if (PdhGetFormattedCounterValue(handle, 0x200, IntPtr.Zero, out var formatted) == 0 && formatted.Status <= 1 && double.IsFinite(formatted.Value))
                        value = Math.Max(0, formatted.Value);
                    if (value.HasValue)
                        status = "available";
                }
            }

            result[key] = new(value, unit, source, status);
        }

        sampled = ok;
        return result;
    }

    public void Dispose()
    {
        if (query != IntPtr.Zero)
        {
            PdhCloseQuery(query);
            query = IntPtr.Zero;
        }
    }
}
