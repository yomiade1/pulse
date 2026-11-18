using System.Text.Json.Serialization;
using System.Diagnostics;
using System.Net;
using System.Runtime.InteropServices;

namespace Pulse;
public record PortRow(string Protocol, string Address, int Port, int Pid, [property: JsonNumberHandling(JsonNumberHandling.WriteAsString | JsonNumberHandling.AllowReadingFromString)] long? Created, string? Process, string Binding, string IdentityStatus);
public record PortInventory(DateTimeOffset At, PortRow[] Rows, string[] Issues);
public static class Ports
{
    [DllImport("iphlpapi.dll")]
    static extern uint GetExtendedTcpTable(IntPtr table, ref int size, bool order, int family, int kind, uint reserved);
    [DllImport("iphlpapi.dll")]
    static extern uint GetExtendedUdpTable(IntPtr table, ref int size, bool order, int family, int kind, uint reserved);
    public static PortInventory Read(ProcessRow[] processes)
    {
        var rows = new List<PortRow>();
        var issues = new List<string>();
        var known = processes.ToDictionary(p => p.Pid);
        foreach (int family in new[]
        {
            2,
            23
        }

        )
            foreach (bool tcp in new[]
            {
                true,
                false
            }

            )
            {
                int size = 0;
                uint Query(IntPtr buffer) => tcp ? GetExtendedTcpTable(buffer, ref size, true, family, 3, 0) : GetExtendedUdpTable(buffer, ref size, true, family, 1, 0);
                uint code = Query(IntPtr.Zero);
                if (code != 122 && code != 0)
                {
                    issues.Add($"{family}/{tcp}: Windows error {code}");
                    continue;
                }

                for (int attempt = 0; attempt < 3; attempt++)
                {
                    if (size < 4 || size > 16 * 1024 * 1024)
                    {
                        issues.Add("Port table outside resource limit");
                        break;
                    }

                    int allocated = size;
                    IntPtr memory = Marshal.AllocHGlobal(size);
                    try
                    {
                        code = Query(memory);
                        if (code == 122)
                            continue;
                        if (code != 0)
                        {
                            issues.Add($"Port query error {code}");
                            break;
                        }

                        int count = Marshal.ReadInt32(memory);
                        int stride = family == 2 ? (tcp ? 24 : 12) : (tcp ? 56 : 28);
                        if (count < 0 || 4L + (long)count * stride > allocated)
                        {
                            issues.Add("Malformed port table");
                            break;
                        }

                        for (int i = 0; i < count; i++)
                        {
                            var row = IntPtr.Add(memory, 4 + i * stride);
                            int portOffset = family == 2 ? (tcp ? 8 : 4) : 20;
                            int pidOffset = family == 2 ? (tcp ? 20 : 8) : (tcp ? 52 : 24);
                            if (tcp && Marshal.ReadInt32(row, family == 2 ? 0 : 48) != 2)
                                continue;
                            var bytes = new byte[family == 2 ? 4 : 16];
                            Marshal.Copy(IntPtr.Add(row, family == 2 && tcp ? 4 : 0), bytes, 0, bytes.Length);
                            var address = family == 2 ? new IPAddress(bytes) : new IPAddress(bytes, (uint)Marshal.ReadInt32(row, 16));
                            int port = (Marshal.ReadByte(row, portOffset) << 8) | Marshal.ReadByte(row, portOffset + 1);
                            int pid = Marshal.ReadInt32(row, pidOffset);
                            long? created = null;
                            string? name = null;
                            if (known.TryGetValue(pid, out var original))
                            {
                                try
                                {
                                    using var process = Process.GetProcessById(pid);
                                    if (process.StartTime.ToUniversalTime().Ticks == original.Created)
                                    {
                                        created = original.Created;
                                        name = original.Name;
                                    }
                                }
                                catch (Exception e)when (e is ArgumentException or InvalidOperationException or System.ComponentModel.Win32Exception)
                                {
                                }
                            }

                            string binding = IPAddress.IsLoopback(address) ? "loopback" : address.Equals(IPAddress.Any) || address.Equals(IPAddress.IPv6Any) ? "wildcard" : "interface";
                            rows.Add(new(tcp ? "TCP listen" : "UDP bind", address.ToString(), port, pid, created, name, binding, created.HasValue ? "matched across query window" : "unresolved"));
                        }

                        break;
                    }
                    finally
                    {
                        Marshal.FreeHGlobal(memory);
                    }
                }

                if (code == 122)
                    issues.Add($"{family}/{tcp}: table kept growing; coverage incomplete after 3 bounded attempts");
            }

        return new(DateTimeOffset.UtcNow, rows.OrderBy(r => r.Port).ToArray(), issues.ToArray());
    }
}
