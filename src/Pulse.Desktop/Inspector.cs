using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Controls.Primitives;
using Pulse;
using Button = System.Windows.Controls.Button;
using ComboBox = System.Windows.Controls.ComboBox;

namespace Pulse.Desktop;
public sealed class Inspector : Window
{
    record Choice(ProcessRow Row, string Label);
    ProcessRow? SelectedProcess => (select.SelectedItem as Choice)?.Row;

    readonly UniformGrid tiles = new()
    {
        Columns = 3,
        Margin = new(0, 0, 0, 20)
    };
    readonly StackPanel content = new()
    {
        Margin = new(24)
    };
    readonly ComboBox select;
    readonly TextBlock detail = new()
    {
        TextWrapping = TextWrapping.Wrap,
        FontSize = 14,
        LineHeight = 27
    };
    ProcessDetail? current;
    int generation;
    public Inspector(ProcessRow[] rows)
    {
        Title = "Pulse - Process inspector";
        Width = 760;
        Height = 820;
        SetResourceReference(BackgroundProperty, "Page");
        Content = new ScrollViewer
        {
            Content = content
        };
        select = new ComboBox
        {
            ItemsSource = rows.Select(p => new Choice(p, $"{p.Name} ({p.Pid})")).ToArray(),
            DisplayMemberPath = "Label",
            Margin = new(0, 0, 0, 20)
        };
        content.Children.Add(select);
        content.Children.Add(tiles);
        content.Children.Add(detail);
        var actions = new WrapPanel
        {
            Margin = new(0, 16, 0, 0)
        };
        var args = new Button
        {
            Content = "Read command line"
        };
        args.Click += async (_, _) => await Read(true);
        actions.Children.Add(args);
        var copy = new Button
        {
            Content = "Copy JSON"
        };
        // Clipboard access fails when another app holds it open; that must not stop the monitor.
        copy.Click += (_, _) => Guard("Copy", () => System.Windows.Clipboard.SetText(JsonSerializer.Serialize(current, new JsonSerializerOptions { WriteIndented = true })));
        actions.Children.Add(copy);
        var export = new Button
        {
            Content = "Export JSON"
        };
        export.Click += (_, _) =>
        {
            var save = new Microsoft.Win32.SaveFileDialog
            {
                Filter = "JSON|*.json",
                FileName = "process-report.json"
            };
            if (save.ShowDialog() == true)
                Guard("Export", () => System.IO.File.WriteAllText(save.FileName, JsonSerializer.Serialize(current, new JsonSerializerOptions { WriteIndented = true })));
        };
        actions.Children.Add(export);
        var assess = new Button
        {
            Content = "Assess / stop..."
        };
        assess.Click += async (_, _) =>
        {
            if (SelectedProcess is not { } row)
                return;
            var assessment = await Task.Run(() => Actions.Assess(row));
            var panel = new StackPanel
            {
                Margin = new(24)
            };
            panel.Children.Add(new TextBlock { Text = $"{row.Name} \u00b7 PID {row.Pid}\n{string.Join("\n", assessment.Reasons)}", TextWrapping = TextWrapping.Wrap });
            var close = new Button
            {
                Content = "Request graceful window close",
                IsEnabled = assessment.GracefulAvailable
            };
            panel.Children.Add(close);
            panel.Children.Add(new TextBlock { Text = "Force can lose unsaved work. Type the exact process name:", Margin = new(0, 20, 0, 4) });
            var name = new System.Windows.Controls.TextBox();
            panel.Children.Add(name);
            var force = new Button
            {
                Content = "Force terminate this process only",
                IsEnabled = assessment.ForceAvailable
            };
            panel.Children.Add(force);
            var dialog = new Window
            {
                Title = "Review process action",
                Width = 550,
                Height = 360,
                Owner = this,
                Content = panel
            };
            close.Click += async (_, _) =>
            {
                var result = await Task.Run(() => Actions.Execute(row, false, true));
                System.Windows.MessageBox.Show(result.Message);
                dialog.Close();
            };
            force.Click += async (_, _) =>
            {
                string confirmation = name.Text;
                if (confirmation != row.Name)
                {
                    System.Windows.MessageBox.Show("The process name must match exactly.");
                    return;
                }

                var result = await Task.Run(() => Actions.Execute(row, true, true, confirmation));
                System.Windows.MessageBox.Show(result.Message);
                dialog.Close();
            };
            dialog.ShowDialog();
        };
        actions.Children.Add(assess);
        content.Children.Add(actions);
        select.SelectionChanged += async (_, _) => await Read(false);
        if (rows.Length > 0)
            select.SelectedIndex = 0;
        else
            detail.Text = "No process remains in this snapshot.";
    }

    async Task Read(bool arguments)
    {
        if (SelectedProcess is not { } row)
            return;
        int request = ++generation;
        detail.Text = "Inspecting process identity...";
        try
        {
            var data = await Task.Run(() => ProcessDetails.Read(row, arguments));
            if (request != generation)
                return;
            current = data;
            var p = data.Process;
            tiles.Children.Clear();
            foreach (var item in new[]
            {
                ("Memory", Display.Bytes(p.PrivateBytes), "#4B3DB8"),
                ("CPU", Display.Percent(p.Cpu), "#347DE8"),
                ("Process I/O", Display.Bytes(p.IoRate) + "/s", "#E89B00")
            }

            )
            {
                var panel = new StackPanel();
                panel.Children.Add(new TextBlock { Text = item.Item1, Foreground = Display.Brush(item.Item3), FontSize = 14 });
                panel.Children.Add(new TextBlock { Text = item.Item2, FontSize = 26, Margin = new(0, 12, 0, 0) });
                tiles.Children.Add(Theme.Card(new Border { CornerRadius = new(18), Margin = new(4), Padding = new(16), Child = panel }));
            }

            detail.Text = $"{p.Name} \u00b7 {data.Lifecycle}\n\nMemory     {p.PrivateBytes / 1073741824.0:0.##} GB private commit\nCPU     {p.Cpu?.ToString("F1") ?? "--"}% machine\nProcess I/O     {p.IoRate?.ToString("N0") ?? "Unavailable"} bytes/s (all I/O, not physical disk)\n\nIdentity\nProcess ID     {p.Pid}\nCreated UTC     {new DateTime(p.Created, DateTimeKind.Utc):O}\nExecutable     {p.Path ?? "Access denied / unavailable"}\nParent     {(data.Parent is { } parent ? $"{parent.Name} ({parent.Pid}) \u00b7 creation ordering checked; historical ancestry not proven" : "Unresolved")}\n\nApp\nVersion     {data.Version ?? "Unavailable"}\nArchitecture     {data.Architecture}\nCommand line     {data.CommandLine ?? (arguments ? "Unavailable" : "Not requested")}\n\nSecurity\nSignature     {data.Signature}\nPublisher     {data.Publisher ?? "Unavailable"}\n\nResource use\nWorking set     {p.WorkingSet:N0} bytes\nPrivate commit     {p.PrivateBytes:N0} bytes\nPeak working set     {data.PeakWorkingSet:N0} bytes\nUser CPU time     {Time(data.UserTicks)}\nKernel CPU time     {Time(data.KernelTicks)}\nThreads / handles     {p.Threads} / {data.Handles}\n\n{string.Join("\n", data.Issues)}\n\nSnapshot identity is PID plus creation time. Refresh checks the original instance; exited processes do not switch to a reused PID.";
        }
        catch (Exception e)when (e is System.ComponentModel.Win32Exception or System.IO.IOException or System.Security.Cryptography.CryptographicException)
        {
            if (request == generation)
                detail.Text = "Inspection unavailable: " + e.Message;
        }
    }

    static void Guard(string action, Action body)
    {
        try
        {
            body();
        }
        catch (Exception e)when (e is System.IO.IOException or UnauthorizedAccessException or System.Runtime.InteropServices.ExternalException)
        {
            System.Windows.MessageBox.Show($"{action} failed: {e.Message}", "Pulse", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    static string Time(long? ticks) => ticks is { } t ? TimeSpan.FromTicks(t).ToString() : "Unavailable";
}
