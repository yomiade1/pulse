using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Pulse.Tests;
internal static class ProcessPolicy
{
    [DllImport("kernel32.dll")]
    private static extern uint GetErrorMode();
    [DllImport("kernel32.dll")]
    private static extern uint SetErrorMode(uint mode);
    [ModuleInitializer]
    internal static void Initialize()
    {
        // Scope to this test process and its disposable children; preserve inherited flags.
        // Failures must reach stderr/exit status instead of blocking the user's desktop.
        SetErrorMode(GetErrorMode() | 0x0001 | 0x0002);
    }
}
