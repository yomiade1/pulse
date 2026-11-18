using System.Diagnostics;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;

namespace Pulse;
public sealed class Collector : IDisposable
{
    readonly Counters counters;
    readonly bool profile;
    readonly List<(string Stage, double Elapsed, double Cpu)> timings = [];
    public IReadOnlyList<(string Stage, double Elapsed, double Cpu)> Timings => timings;

    public Collector(bool includeGpu = true, bool profile = false)
    {
        counters = new(includeGpu);
        this.profile = profile;
    }

    readonly Dictionary<(int, long), (double Cpu, ulong? Read, ulong? Write, string? Path)> previous = new();
    readonly Dictionary<string, (long Rx, long Tx)> network = new();
    int lastCapacity;
    bool systemBaseline;
    DateTimeOffset? lastWall;
    [DllImport("kernel32.dll")]
    static extern uint GetActiveProcessorCount(ushort group);
    public static int LogicalProcessorCount
    {
        get
        {
            uint count = GetActiveProcessorCount(ushort.MaxValue);
            return count > 0 ? (int)count : Environment.ProcessorCount;
        }
    }

    long stamp;
    ulong idle, kernel, user;
    [StructLayout(LayoutKind.Sequential)]
    struct Memory
    {
        public uint Length, Load;
        public ulong Total, Available, PageTotal, PageAvailable, VirtualTotal, VirtualAvailable, Extended;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Power
    {
        public byte Ac, Flag, Percent, Reserved;
        public uint Seconds, Full;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GlobalMemoryStatusEx(ref Memory memory);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
    [DllImport("kernel32.dll")]
    static extern bool GetSystemPowerStatus(out Power power);
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessMemory
    {
        public uint Size, Faults;
        public UIntPtr Peak, WorkingSet, PeakPaged, Paged, PeakNonPaged, NonPaged, Pagefile, PeakPagefile, Private;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Io
    {
        public ulong ReadOperations, WriteOperations, OtherOperations, ReadBytes, WriteBytes, OtherBytes;
    }

    [DllImport("kernel32.dll")]
    static extern bool GetProcessTimes(Microsoft.Win32.SafeHandles.SafeProcessHandle process, out long created, out long exited, out long kernel, out long user);
    [DllImport("psapi.dll")]
    static extern bool GetProcessMemoryInfo(Microsoft.Win32.SafeHandles.SafeProcessHandle process, ref ProcessMemory memory, uint size);
    [DllImport("kernel32.dll")]
    static extern bool GetProcessIoCounters(Microsoft.Win32.SafeHandles.SafeProcessHandle process, out Io io);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool QueryFullProcessImageNameW(Microsoft.Win32.SafeHandles.SafeProcessHandle process, uint flags, System.Text.StringBuilder path, ref int size);
    [DllImport("psapi.dll")]
    static extern bool EnumProcesses([Out] int[] ids, int bytes, out int returned);
    static int[] ProcessIds(List<string> issues)
    {
        for (int capacity = 4096; capacity <= 65536; capacity *= 2)
        {
            var ids = new int[capacity];
            if (!EnumProcesses(ids, ids.Length * sizeof(int), out int size))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            int count = size / sizeof(int);
            if (size < ids.Length * sizeof(int))
                return ids[..count];
            if (capacity == 65536)
            {
                issues.Add("Process inventory reached the 65536-entry resource bound; coverage is partial");
                return ids;
            }
        }

        return[];
    }

    public static (long PrivateBytes, long PeakWorkingSet) ReadCurrentMemory()
    {
        using var handle = ProcessDetails.QueryHandle(Environment.ProcessId);
        var memory = new ProcessMemory
        {
            Size = (uint)Marshal.SizeOf<ProcessMemory>()
        };
        if (handle.IsInvalid || !GetProcessMemoryInfo(handle, ref memory, memory.Size))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return ((long)memory.Private.ToUInt64(), (long)memory.Peak.ToUInt64());
    }

    public Snapshot Sample()
    {
        using var profileProcess = profile ? Process.GetCurrentProcess() : null;
        var profileClock = profile ? Stopwatch.StartNew() : null;
        double previousCpu = profileProcess?.TotalProcessorTime.TotalSeconds ?? 0;
        double previousElapsed = 0;
        timings.Clear();
        void Mark(string name)
        {
            if (profileProcess is null || profileClock is null)
                return;
            double cpu = profileProcess.TotalProcessorTime.TotalSeconds;
            double wall = profileClock.Elapsed.TotalSeconds;
            timings.Add((name, wall - previousElapsed, cpu - previousCpu));
            previousCpu = cpu;
            previousElapsed = wall;
        }

        var now = Stopwatch.GetTimestamp();
        double elapsed = stamp == 0 ? 0 : (now - stamp) / (double)Stopwatch.Frequency;
        stamp = now;
        int capacity = LogicalProcessorCount;
        bool capacityChanged = lastCapacity != 0 && lastCapacity != capacity;
        lastCapacity = capacity;
        var issues = new List<string>();
        var rows = new List<ProcessRow>();
        var next = new Dictionary<(int, long), (double Cpu, ulong? Read, ulong? Write, string? Path)>();
        foreach (int pid in ProcessIds(issues))
        {
            {
                try
                {
                    using var handle = ProcessDetails.QueryHandle(pid);
                    if (handle.IsInvalid || !GetProcessTimes(handle, out long fileCreated, out _, out long processKernel, out long processUser))
                    {
                        issues.Add($"Process {pid}: timing access denied or exited");
                        continue;
                    }

                    long created = DateTime.FromFileTimeUtc(fileCreated).Ticks;
                    double time = (processKernel + processUser) / 10000000.0;
                    var key = (pid, created);
                    bool hasPrior = previous.TryGetValue(key, out var prior);
                    double? cpu = hasPrior && !capacityChanged ? Accounting.Cpu(prior.Cpu, time, elapsed, capacity) : null;
                    var pathBuffer = new System.Text.StringBuilder(1024);
                    int pathSize = pathBuffer.Capacity;
                    string? path = hasPrior ? prior.Path : null;
                    if (path is null)
                    {
                        if (QueryFullProcessImageNameW(handle, 0, pathBuffer, ref pathSize))
                            path = pathBuffer.ToString();
                        else if (Marshal.GetLastWin32Error() == 122)
                        {
                            pathBuffer = new System.Text.StringBuilder(32768);
                            pathSize = pathBuffer.Capacity;
                            if (QueryFullProcessImageNameW(handle, 0, pathBuffer, ref pathSize))
                                path = pathBuffer.ToString();
                        }
                    }

                    string name = path is null ? $"PID {pid}" : System.IO.Path.GetFileNameWithoutExtension(path);
                    var memory = new ProcessMemory
                    {
                        Size = (uint)Marshal.SizeOf<ProcessMemory>()
                    };
                    bool processMemoryOk = GetProcessMemoryInfo(handle, ref memory, memory.Size);
                    bool ioOk = GetProcessIoCounters(handle, out var io);
                    double? ioRate = null;
                    if (ioOk && hasPrior && prior.Read is { } pr && prior.Write is { } pw && io.ReadBytes >= pr && io.WriteBytes >= pw && elapsed > 0 && elapsed <= 15)
                        ioRate = ((double)(io.ReadBytes - pr) + (io.WriteBytes - pw)) / elapsed;
                    int? threads = null; // Thread enumeration belongs to explicit on-demand inspection.
                    next[key] = (time, ioOk ? io.ReadBytes : null, ioOk ? io.WriteBytes : null, path);
                    rows.Add(new(pid, created, name, path, cpu, processMemoryOk ? (long)memory.WorkingSet.ToUInt64() : null, processMemoryOk ? (long)memory.Private.ToUInt64() : null, threads, processMemoryOk ? (path is null ? "path unavailable" : "available") : "memory unavailable", ioOk ? io.ReadBytes : null, ioOk ? io.WriteBytes : null, ioRate));
                }
                catch (Exception e)when (e is System.ComponentModel.Win32Exception or InvalidOperationException or NotSupportedException)
                {
                    issues.Add($"Process {pid}: {e.GetType().Name}");
                }
            }
        }

        Mark("process inventory and counters");
        previous.Clear();
        foreach (var entry in next)
            previous.Add(entry.Key, entry.Value);
        Metric cpuTotal = new(null, "%", "GetSystemTimes", "failed");
        if (GetSystemTimes(out var i, out var k, out var u))
        {
            ulong ni = (ulong)i, nk = (ulong)k, nu = (ulong)u;
            double? value = null;
            if (systemBaseline && !capacityChanged && elapsed > 0 && elapsed <= 15 && nk >= kernel && nu >= user && ni >= idle)
            {
                var total = (nk - kernel) + (nu - user);
                var di = ni - idle;
                if (total > 0 && di <= total)
                    value = 100.0 * (total - di) / total;
            }

            systemBaseline = true;
            idle = ni;
            kernel = nk;
            user = nu;
            cpuTotal = new(value, "%", "GetSystemTimes", value is null ? "warming up" : "available");
        }
        else
            systemBaseline = false;
        var m = new Memory
        {
            Length = (uint)Marshal.SizeOf<Memory>()
        };
        bool memoryOk = GlobalMemoryStatusEx(ref m);
        double rx = 0, tx = 0;
        bool netReady = false;
        int activeInterfaces = 0, measuredInterfaces = 0;
        var netNext = new Dictionary<string, (long, long)>();
        foreach (var n in NetworkInterface.GetAllNetworkInterfaces().Where(n => n.OperationalStatus == OperationalStatus.Up && n.NetworkInterfaceType != NetworkInterfaceType.Loopback))
        {
            try
            {
                activeInterfaces++;
                var s = n.GetIPStatistics();
                netNext[n.Id] = (s.BytesReceived, s.BytesSent);
                if (network.TryGetValue(n.Id, out var prior))
                {
                    var r = Accounting.Rate(prior.Rx, s.BytesReceived, elapsed);
                    var t = Accounting.Rate(prior.Tx, s.BytesSent, elapsed);
                    if (r.HasValue && t.HasValue)
                    {
                        rx += r.Value;
                        tx += t.Value;
                        netReady = true;
                        measuredInterfaces++;
                    }
                }
            }
            catch (NetworkInformationException e)
            {
                issues.Add(e.Message);
            }
        }

        network.Clear();
        foreach (var n in netNext)
            network.Add(n.Key, n.Value);
        Metric diskFree = new(null, "B", "DriveInfo", "unavailable"), diskTotal = diskFree;
        try
        {
            var d = new DriveInfo(System.IO.Path.GetPathRoot(Environment.SystemDirectory)!);
            diskFree = new(d.AvailableFreeSpace, "B", d.Name);
            diskTotal = new(d.TotalSize, "B", d.Name);
        }
        catch (IOException e)
        {
            issues.Add(e.Message);
        }

        bool powerOk = GetSystemPowerStatus(out var power);
        bool battery = powerOk && (power.Flag & 128) == 0 && power.Flag != 255 && power.Percent <= 100;
        Mark("system memory/network/disk/battery");
        var metrics = counters.Sample(elapsed > 0 && elapsed <= 15);
        Mark("PDH including GPU");
        if (capacity > 64)
            cpuTotal = counters.CoreCpu.Length == capacity ? new(counters.CoreCpu.Average(c => c.Value), "%", "PDH all logical cores") : new(null, "%", "GetSystemTimes", "unsupported processor-group coverage");
        var at = DateTimeOffset.UtcNow;
        bool clockChanged = lastWall.HasValue && Math.Abs((at - lastWall.Value).TotalSeconds - elapsed) > 1;
        lastWall = at;
        if (clockChanged)
            issues.Add("Wall clock changed; this history interval is excluded");
        string networkStatus = netReady ? (measuredInterfaces == activeInterfaces ? "available" : "partial coverage") : "warming up";
        var snapshot = new Snapshot(Guid.NewGuid(), at, elapsed, cpuTotal, new(memoryOk ? (double)(m.Total - m.Available) : null, "B", "GlobalMemoryStatusEx", memoryOk ? "available" : "failed"), new(memoryOk ? (double)m.Total : null, "B", "GlobalMemoryStatusEx", memoryOk ? "available" : "failed"), new(netReady ? rx : null, "B/s", "active non-loopback interfaces", networkStatus), new(netReady ? tx : null, "B/s", "active non-loopback interfaces", networkStatus), diskFree, diskTotal, new(battery ? power.Percent : null, "%", "GetSystemPowerStatus", battery ? "available" : powerOk ? "no battery / unknown battery" : "failed"), !powerOk || power.Ac == 255 ? "Power state unknown" : power.Ac == 1 ? "Plugged in" : "On battery", rows.ToArray(), Accounting.Group(rows), issues.ToArray(), metrics["gpu"], metrics["read"], metrics["write"], counters.CoreCpu);
        Mark("grouping and snapshot");
        Metric Stamp(Metric m) => m with
        {
            MeasuredAt = at
        };
        return snapshot with
        {
            Cpu = Stamp(snapshot.Cpu),
            MemoryUsed = Stamp(snapshot.MemoryUsed),
            MemoryTotal = Stamp(snapshot.MemoryTotal),
            Download = Stamp(snapshot.Download),
            Upload = Stamp(snapshot.Upload),
            DiskFree = Stamp(snapshot.DiskFree),
            DiskTotal = Stamp(snapshot.DiskTotal),
            Battery = Stamp(snapshot.Battery),
            Gpu = Stamp(metrics["gpu"]),
            DiskRead = Stamp(metrics["read"]),
            DiskWrite = Stamp(metrics["write"]),
            CoreCpu = counters.CoreCpu.Select(Stamp).ToArray(),
            WallClockDiscontinuity = clockChanged
        };
    }

    public void Dispose() => counters.Dispose();
}
