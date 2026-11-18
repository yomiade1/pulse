using System.Globalization;
using System.Windows.Data;

namespace Pulse.Desktop;
public static class Display
{
    public static string Bytes(double? value)
    {
        if (value is null)
            return "\u2014";
        string[] units = ["B", "KB", "MB", "GB", "TB"];
        int index = 0;
        double n = value.Value;
        while (n >= 1024 && index < units.Length - 1)
        {
            n /= 1024;
            index++;
        }

        return $"{n:0.##} {units[index]}";
    }

    public static string Percent(double? value) => value is null ? "\u2014" : $"{value:0.#}%";

    static readonly Dictionary<string, System.Windows.Media.SolidColorBrush> brushes = new(StringComparer.OrdinalIgnoreCase);
    // Frozen, cached accent brushes; the dashboard re-renders every sample and must not re-parse colors each time.
    public static System.Windows.Media.Brush Brush(string hex)
    {
        if (!brushes.TryGetValue(hex, out var brush))
        {
            brush = new System.Windows.Media.SolidColorBrush((System.Windows.Media.Color)System.Windows.Media.ColorConverter.ConvertFromString(hex));
            brush.Freeze();
            brushes[hex] = brush;
        }

        return brush;
    }
}

public sealed class BytesConverter : IValueConverter
{
    public object Convert(object value, Type type, object parameter, CultureInfo culture) => Display.Bytes(value is long n ? n : null);
    public object ConvertBack(object value, Type type, object parameter, CultureInfo culture) => throw new NotSupportedException();
}
