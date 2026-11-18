using Microsoft.Win32;

namespace Pulse.Desktop;
// Opt-in per-user sign-in launch via HKCU\...\Run. The registry value is the only source of truth; nothing is cached in settings.
public static class StartupRegistration
{
    const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run", ValueName = "PulseWindows";
    public const string BackgroundArgument = "--background";

    static string Command => $"\"{Environment.ProcessPath}\" {BackgroundArgument}";

    public static string? Current
    {
        get
        {
            using var key = Registry.CurrentUser.OpenSubKey(RunKey);
            return key?.GetValue(ValueName) as string;
        }
    }

    public static bool Enabled => Current is { Length: > 0 };

    // True when an entry exists for a different executable (for example an older install location).
    public static bool PointsElsewhere => Current is { Length: > 0 } value && !string.Equals(value, Command, StringComparison.OrdinalIgnoreCase);

    public static void Set(bool enabled)
    {
        using var key = Registry.CurrentUser.CreateSubKey(RunKey, true);
        if (enabled)
            key.SetValue(ValueName, Command, RegistryValueKind.String);
        else
            key.DeleteValue(ValueName, false);
    }
}
