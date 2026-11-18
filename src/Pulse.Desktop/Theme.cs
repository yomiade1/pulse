using Microsoft.Win32;
using System.Windows;
using System.Windows.Media;

namespace Pulse.Desktop;
public static class Theme
{
    public static System.Windows.Controls.Border Card(System.Windows.Controls.Border border){border.SetResourceReference(System.Windows.Controls.Border.BackgroundProperty,"Card");return border;}
    public static void Apply(string mode)
    {
        bool dark = mode == "Dark";
        if (mode == "System")
        {
            try
            {
                dark = (int? )Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 1) == 0;
            }
            catch (System.Security.SecurityException)
            {
            }
        }

        var resources = System.Windows.Application.Current.Resources;
        resources["Track"]=SystemParameters.HighContrast?SystemColors.ControlBrush:B("#E6E6EC","#3B3B44");
        System.Windows.Media.Brush B(string light, string night) => new SolidColorBrush((System.Windows.Media.Color)System.Windows.Media.ColorConverter.ConvertFromString(dark ? night : light));
        resources["Page"] = SystemParameters.HighContrast ? SystemColors.WindowBrush : B("#FFFFFF", "#18181B");
        resources["Card"] = SystemParameters.HighContrast ? SystemColors.WindowBrush : B("#F5F5F7", "#27272C");
        resources["Text"] = SystemParameters.HighContrast ? SystemColors.WindowTextBrush : B("#25252B", "#F4F4F5");
        resources["Secondary"] = SystemParameters.HighContrast ? SystemColors.WindowTextBrush : B("#6B6B73", "#B8B8C2");
        resources["Surface"] = SystemParameters.HighContrast ? SystemColors.WindowBrush : B("#FFFFFF", "#303038");
        resources["Selection"] = SystemParameters.HighContrast ? SystemColors.HighlightBrush : B("#E2EAF8", "#263E66");
    }
}
