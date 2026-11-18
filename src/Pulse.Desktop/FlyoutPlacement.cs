using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace Pulse.Desktop;
public static class FlyoutPlacement
{
    [StructLayout(LayoutKind.Sequential)]
    struct Rect
    {
        public int Left, Top, Right, Bottom;
    }

    [DllImport("user32.dll")]
    static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")]
    static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    public static void Place(Window window)
    {
        var cursor = System.Windows.Forms.Cursor.Position;
        var area = System.Windows.Forms.Screen.FromPoint(cursor).WorkingArea;
        var handle = new WindowInteropHelper(window).Handle;
        if (!GetWindowRect(handle, out var rect))
            return;
        int width = Math.Min(rect.Right - rect.Left, area.Width - 16), height = Math.Min(rect.Bottom - rect.Top, area.Height - 16);
        int left = Math.Clamp(cursor.X - width + 20, area.Left + 8, area.Right - width - 8);
        int desiredTop = cursor.Y < area.Top + area.Height / 2 ? cursor.Y + 12 : cursor.Y - height - 12;
        int top = Math.Clamp(desiredTop, area.Top + 8, area.Bottom - height - 8);
        SetWindowPos(handle, IntPtr.Zero, left, top, width, height, 0x14);
    }
}
