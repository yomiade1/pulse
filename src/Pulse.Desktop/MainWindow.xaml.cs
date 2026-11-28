using static Pulse.Desktop.Display;
using DataGrid = System.Windows.Controls.DataGrid;
using Brush = System.Windows.Media.Brush;
using Brushes = System.Windows.Media.Brushes;
using Rectangle = System.Windows.Shapes.Rectangle;
using SaveFileDialog = Microsoft.Win32.SaveFileDialog;
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;
using Microsoft.Win32;
using Pulse;
using Button = System.Windows.Controls.Button;
using TextBox = System.Windows.Controls.TextBox;

namespace Pulse.Desktop;
public partial class MainWindow : Window
{
    readonly MonitorHost host = new();
    readonly System.Windows.Forms.NotifyIcon tray;
    readonly Dictionary<string, Queue<double?>> chart = new();
    // Stable app list: rows are updated in place so scroll position, selection and screen-reader context survive each sample.
    readonly ObservableCollection<AppRow> appRows = new();
    readonly ICollectionView appView;
    string? sortedFor;
    Snapshot? snapshot => host.Current;

    Settings settings => host.Settings;

    SystemReading[] recent => host.Recent;

    StackPanel? flyoutPanel;
    string flyoutSection = "Overview";
    string section = "Overview";
    Window? flyout;
    bool quitting;
    string? toolSection;
    AudioSession[]? audio;
    string? audioError;
    BluetoothDevice[]? bluetooth;
    string? bluetoothError;
    PortInventory? ports => host.Ports;

    ContainerInventory? containers => host.Containers;

    public MainWindow()
    {
        InitializeComponent();
        foreach (var name in new[]
        {
            "Overview",
            "CPU",
            "Memory",
            "Disk",
            "Network",
            "GPU",
            "Neural",
            "Battery",
            "Sound",
            "Bluetooth",
            "Projects",
            "Agents",
            "Containers",
            "History",
            "Ports"
        }

        )
        {
            var b = new Button
            {
                Content = name
            };
            b.Click += (_, _) =>
            {
                section = name;
                Render();
            };
            Navigation.Children.Add(b);
        }

        AppGrid.ItemsSource = appRows;
        appView = System.Windows.Data.CollectionViewSource.GetDefaultView(appRows);
        appView.Filter = item => item is AppRow a && (string.IsNullOrWhiteSpace(Search.Text) || a.Name.Contains(Search.Text, StringComparison.OrdinalIgnoreCase) || a.Identity.Contains(Search.Text, StringComparison.OrdinalIgnoreCase));
        tray = new System.Windows.Forms.NotifyIcon
        {
            Icon = TrayIcon(),
            Text = "Pulse \u00b7 warming up",
            Visible = true
        };
        tray.BalloonTipClicked += (_, _) => Dispatcher.Invoke(Restore);
        tray.MouseClick += (_, e) => Dispatcher.Invoke(() =>
        {
            if (e.Button == System.Windows.Forms.MouseButtons.Left)
                OpenFlyout();
        });
        var menu = new System.Windows.Forms.ContextMenuStrip();
        menu.Items.Add("Open Pulse", null, (_, _) => Dispatcher.Invoke(Restore));
        menu.Items.Add("Quit", null, (_, _) => Dispatcher.Invoke(() => Quit(this, new RoutedEventArgs())));
        tray.ContextMenuStrip = menu;
        Closing += (_, e) =>
        {
            if (!quitting)
            {
                e.Cancel = true;
                Hide();
            }
        };
        SizeChanged += (_, _) => Render();
        host.Updated += s => Dispatcher.BeginInvoke(() =>
        {
            if (quitting)
                return;
            UpdateCharts(s);
            if (IsVisible && WindowState != WindowState.Minimized || flyout is { IsVisible: true })
                Render();
            else
                UpdateTray(s);
        });
        host.Failed += _ => Dispatcher.BeginInvoke(() =>
        {
            if (!quitting && snapshot is not null)
                Render();
        });
        host.Notice += message => Dispatcher.BeginInvoke(() => ShowNotice("Pulse", message));
        host.Alerted += alert => Dispatcher.BeginInvoke(() =>
        {
            if (!quitting && settings.Alerts)
                tray.ShowBalloonTip(10000, alert.Title, alert.Message, System.Windows.Forms.ToolTipIcon.Warning);
        });
        System.Windows.Automation.AutomationProperties.SetName(Search, "Filter apps");
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key == System.Windows.Input.Key.F && System.Windows.Input.Keyboard.Modifiers == System.Windows.Input.ModifierKeys.Control)
            {
                Search.Focus();
                e.Handled = true;
            }
        };
        host.Start();
        if (host.StartupNotice is { } notice)
            Dispatcher.BeginInvoke(() => ShowNotice("Pulse settings were recovered", notice), System.Windows.Threading.DispatcherPriority.ApplicationIdle);
    }

    readonly NoticeGate notices = new();

    // Non-modal notice (B2): a notification-area balloon, de-duplicated by message and rate-limited by NoticeGate.
    public void ShowNotice(string title, string message)
    {
        if (quitting || !notices.Admit(title + "\n" + message, DateTimeOffset.UtcNow, out int suppressed))
            return;
        string text = suppressed > 0 ? $"{message} ({suppressed} similar notices were not shown.)" : message;
        tray.ShowBalloonTip(10000, title, text.Length > 255 ? text[..252] + "..." : text, System.Windows.Forms.ToolTipIcon.Warning);
    }

    static System.Drawing.Icon TrayIcon()
    {
        var resource = System.Windows.Application.GetResourceStream(new Uri("pack://application:,,,/pulse.ico"));
        if (resource is null)
            return System.Drawing.SystemIcons.Application;
        using var stream = resource.Stream;
        return new System.Drawing.Icon(stream, System.Windows.Forms.SystemInformation.SmallIconSize);
    }

    void UpdateCharts(Snapshot s)
    {
        foreach (var(key, value)in new[]
        {
            ("CPU", s.Cpu.Value),
            ("Memory", s.MemoryUsed.Value),
            ("Network", s.Download.Value),
            ("Battery", s.Battery.Value),
            ("GPU", s.Gpu?.Value),
            ("Disk", s.DiskRead?.Value is { } read && s.DiskWrite?.Value is { } write ? read + write : (double? )null)
        }

        )
        {
            if (!chart.TryGetValue(key, out var q))
                chart[key] = q = new();
            q.Enqueue(value);
            while (q.Count > 48)
                q.Dequeue();
        }
    }

    Border Card(string title, string value, string context, string color, double width, bool compact = false)
    {
        var stack = new StackPanel();
        stack.Children.Add(new TextBlock { Text = title, Foreground = Display.Brush(color), FontSize = compact ? 15 : 17, Margin = new(0, 0, 0, compact ? 6 : 18) });
        stack.Children.Add(new TextBlock { Text = value, FontSize = compact ? 26 : 36, FontWeight = FontWeights.SemiBold });
        stack.Children.Add(new TextBlock { Text = context, Style = (Style)FindResource("SecondaryText"), TextWrapping = TextWrapping.Wrap, FontSize = compact ? 12 : 14, Height = compact ? 28 : 48, Margin = new(0, compact ? 6 : 12, 0, compact ? 4 : 10) });
        double chartHeight = compact ? 24 : 38;
        var canvas = new Canvas
        {
            Height = chartHeight,
            ClipToBounds = true
        };
        if (chart.TryGetValue(title, out var q))
        {
            var data = q.ToArray();
            double max = title is "CPU" or "Battery" or "GPU" ? 100 : data.Where(x => x.HasValue).Select(x => x!.Value).DefaultIfEmpty(1).Max();
            for (int i = 0; i < data.Length; i++)
            {
                if (data[i] is not { } v)
                    continue;
                double h = Math.Max(2, Math.Min(chartHeight, v / Math.Max(1, max) * chartHeight));
                var bar = new Rectangle
                {
                    Width = Math.Max(2, (width - 48) / 48 - 3),
                    Height = h,
                    RadiusX = 2,
                    RadiusY = 2,
                    Fill = Display.Brush(color)
                };
                Canvas.SetLeft(bar, i * (width - 48) / 48);
                Canvas.SetBottom(bar, 0);
                canvas.Children.Add(bar);
            }
        }

        System.Windows.Automation.AutomationProperties.SetName(canvas, title + " recent history; gaps are unavailable samples");
        stack.Children.Add(canvas);
        return Theme.Card(new Border
        {
            Width = width,
            CornerRadius = new(22),
            Padding = new(compact ? 14 : 20),
            Margin = new(5),
            Child = stack
        });
    }

    void UpdateTray(Snapshot s)
    {
        tray.Text = $"Pulse \u00b7 CPU {Percent(s.Cpu.Value)} \u00b7 RAM {Percent(s.MemoryTotal.Value > 0 ? s.MemoryUsed.Value / s.MemoryTotal.Value * 100 : null)}";
    }

    void Render()
    {
        var s = snapshot;
        if (s is null)
            return;
        Coverage.Text = $"{s.At.ToLocalTime():HH:mm:ss} \u00b7 {s.Processes.Length} sampled processes \u00b7 {s.Issues.Length} inaccessible/exited \u00b7 interval {s.Interval:0.0}s \u00b7 {s.Id.ToString()[..8]}";
        if (host.Failure is { } failure)
            Coverage.Text += " \u00b7 \u26a0 " + failure;
        UpdateTray(s);
        int cols = ActualWidth >= 1360 ? 4 : ActualWidth >= 1020 ? 3 : 2;
        double width = Math.Max(280, (ActualWidth - 80) / cols - 12);
        Cards.Children.Clear();
        var entries = new[]
        {
            ("CPU", Percent(s.Cpu.Value), "Machine normalized \u00b7 " + Collector.LogicalProcessorCount + " logical processors", "#347DE8"),
            ("Memory", Bytes(s.MemoryUsed.Value), "Physical used of " + Bytes(s.MemoryTotal.Value), "#4B3DB8"),
            ("GPU", Percent(s.Gpu?.Value), s.Gpu?.Value is null ? s.Gpu?.Status ?? "Unavailable" : "Busiest GPU engine \u00b7 not summed", "#EB6BA5"),
            ("Disk", Bytes(s.DiskFree.Value), "Free of " + Bytes(s.DiskTotal.Value) + " \u00b7 Read " + Bytes(s.DiskRead?.Value) + "/s \u00b7 Write " + Bytes(s.DiskWrite?.Value) + "/s (all disks)", "#E89B00"),
            ("Network", Bytes(s.Download.Value) + "/s", "Upload " + Bytes(s.Upload.Value) + "/s \u00b7 interface aggregate", "#30AE7E"),
            ("Battery", Percent(s.Battery.Value), s.Battery.Value is null ? s.Battery.Status : s.PowerState, "#238B00"),
            ("Neural", "Unavailable", "No supported Windows NPU provider", "#4B3DB8"),
            ("Agents", settings.AgentLogsEnabled ? (host.Agents?.Sessions.Length.ToString() ?? "Warming up") : "Not connected", "Local session metadata only; quota unavailable", "#8748F5")
        };
        foreach (Button tab in Navigation.Children)
            tab.SetResourceReference(Button.BackgroundProperty,(string)tab.Content==section?"Selection":"Card");
        foreach (var e in entries.Where(e => section == "Overview" || e.Item1 == section))
            Cards.Children.Add(Card(e.Item1, e.Item2, e.Item3, e.Item4, width));
        Breakdowns.Children.Clear();
        if (section == "Overview")
            BuildBreakdowns(s);
        if (flyout is { IsVisible: true })
            RenderFlyout();
        ListTitle.Text = section == "Memory" ? "Apps \u00b7 private commit (not physical usage)" : "Apps \u00b7 machine CPU / private commit";
        AppGrid.Visibility = section is "Overview" or "CPU" or "Memory" ? Visibility.Visible : Visibility.Collapsed;
        SyncApps(s.Apps);
        if (toolSection != section)
        {
            toolSection = section;
            BuildTools();
        }

        PaneText.Text = section switch
        {
            "CPU" => "Per-core CPU (PDH processor group,core):\n" + string.Join("   ", s.CoreCpu?.Select(c => $"{c.Source.Replace("PDH processor ", "")}: {c.Value:0.0}%") ?? []),
            "Ports" => ports is null ? "Warming up" : string.Join("\n", ports.Rows.Select(p => $"{p.Protocol} \u00b7 {p.Address}:{p.Port} \u00b7 {p.Process ?? "unresolved"} ({p.Pid}) \u00b7 {p.Binding} \u00b7 {p.IdentityStatus}")),
            "Projects" => ProjectSummary(s),
            "Agents" => !settings.AgentLogsEnabled ? "Enable local Codex/Claude log metadata reading in Settings. Active process state and account quota are not inferred from session files." : host.Agents is null ? "Scanning session metadata..." : string.Join("\n\n", host.Agents.Sessions.Select(a => $"{a.Provider} \u00b7 {a.Id}\n{a.Project} \u00b7 updated {a.Modified.LocalDateTime}\n{a.State}\n{a.Source}")),
            "Containers" => !settings.DockerEnabled ? "Enable local Docker Desktop discovery in Settings. No engine endpoints are scanned." : containers is null ? "Connecting to Docker Desktop..." : containers.Status + "\n" + string.Join("\n", containers.Rows.Select(c => $"{c.Name} \u00b7 {c.Image} \u00b7 {c.State} \u00b7 {c.Status}\n{c.Ports}")),
            "History" => $"SQLite history: {MonitorHost.HistoryPath}\n{recent.Length} live snapshots retained in memory (session CSV). Stored readings survive restarts; export up to {settings.RetentionDays} days with \u201cExport stored history CSV\u201d.",
            "Sound" => audioError ?? "Default playback endpoint \u00b7 refresh to enumerate current sessions. Volume changes apply only after clicking Apply.",
            "Bluetooth" => bluetoothError ?? "Known classic Bluetooth devices only; no active inquiry. BLE-only devices and battery may be unavailable.",
            "GPU" or "Neural" => "No compatible provider configured. Unavailable values are not zero.",
            "Disk" => "Capacity is for the Windows system volume. Process I/O and physical disk throughput are different measures; read/write rates cover all physical disks via PDH.",
            "Network" => "Aggregate active non-loopback interface counters. VPN and virtual adapters may overlap; this is not proven Internet traffic.",
            "Overview" => Insights(s),
            _ => ""
        };
    }

    void SyncApps(AppRow[] rows)
    {
        // Default ordering per section; a column the user sorts by stays until they switch sections.
        if (sortedFor != section)
        {
            sortedFor = section;
            appView.SortDescriptions.Clear();
            appView.SortDescriptions.Add(new(section == "Memory" ? nameof(AppRow.PrivateBytes) : nameof(AppRow.Cpu), ListSortDirection.Descending));
            foreach (var column in AppGrid.Columns)
                column.SortDirection = null;
        }

        string? selected = (AppGrid.SelectedItem as AppRow)?.Identity;
        var next = rows.ToDictionary(r => r.Identity);
        for (int i = appRows.Count - 1; i >= 0; i--)
            if (!next.ContainsKey(appRows[i].Identity))
                appRows.RemoveAt(i);
        var index = new Dictionary<string, int>(appRows.Count);
        for (int i = 0; i < appRows.Count; i++)
            index[appRows[i].Identity] = i;
        foreach (var row in rows)
        {
            if (!index.TryGetValue(row.Identity, out int i))
                appRows.Add(row);
            else if (appRows[i] != row)
                appRows[i] = row;
        }

        if (selected is not null && (AppGrid.SelectedItem as AppRow)?.Identity != selected)
            AppGrid.SelectedItem = appRows.FirstOrDefault(a => a.Identity == selected);
    }

    // Runs a user-initiated action; expected failures are shown without stopping the monitor.
    static void Attempt(string action, Action body)
    {
        try
        {
            body();
        }
        catch (Exception e)when (e is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.ExternalException or InvalidOperationException or ArgumentException or System.Security.SecurityException)
        {
            System.Windows.MessageBox.Show($"{action} failed: {e.Message}", "Pulse", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    void BuildTools()
    {
        Tools.Children.Clear();
        if (section == "Sound")
        {
            var refresh = new Button
            {
                Content = "Refresh audio sessions",
                HorizontalAlignment = System.Windows.HorizontalAlignment.Left
            };
            refresh.Click += async (_, _) =>
            {
                try
                {
                    audio = await Task.Run(Audio.Read);
                    audioError = null;
                }
                catch (Exception e)when (e is System.Runtime.InteropServices.COMException or InvalidCastException)
                {
                    audio = [];
                    audioError = "Audio unavailable: " + e.Message;
                }

                BuildTools();
                Render();
            };
            Tools.Children.Add(refresh);
            foreach (var session in audio ?? [])
            {
                var row = new StackPanel
                {
                    Orientation = System.Windows.Controls.Orientation.Horizontal,
                    Margin = new(0, 8, 0, 0)
                };
                row.Children.Add(new TextBlock { Text = session.Name, Width = 200, VerticalAlignment = VerticalAlignment.Center });
                var volume = new Slider
                {
                    Minimum = 0,
                    Maximum = 100,
                    Value = session.Volume * 100,
                    Width = 180,
                    ToolTip = "Session volume"
                };
                row.Children.Add(volume);
                var mute = new System.Windows.Controls.CheckBox
                {
                    Content = "Mute",
                    IsChecked = session.Muted,
                    VerticalAlignment = VerticalAlignment.Center,
                    Margin = new(12, 0, 0, 0)
                };
                row.Children.Add(mute);
                var apply = new Button
                {
                    Content = "Apply"
                };
                apply.Click += async (_, _) =>
                {
                    float level = (float)volume.Value / 100;
                    bool muted = mute.IsChecked == true;
                    try
                    {
                        await Task.Run(() => Audio.Set(session.Id, level, muted));
                    }
                    catch (Exception e)when (e is System.Runtime.InteropServices.COMException or InvalidOperationException)
                    {
                        System.Windows.MessageBox.Show(e.Message);
                    }
                };
                row.Children.Add(apply);
                Tools.Children.Add(row);
            }
        }
        else if (section == "Bluetooth")
        {
            var refresh = new Button
            {
                Content = "Refresh known devices",
                HorizontalAlignment = System.Windows.HorizontalAlignment.Left
            };
            refresh.Click += async (_, _) =>
            {
                try
                {
                    bluetooth = await Task.Run(Bluetooth.Read);
                    bluetoothError = null;
                }
                catch (Exception e)when (e is System.ComponentModel.Win32Exception or DllNotFoundException or EntryPointNotFoundException)
                {
                    bluetooth = [];
                    bluetoothError = "Bluetooth unavailable: " + e.Message;
                }

                BuildTools();
                Render();
            };
            Tools.Children.Add(refresh);
            foreach (var device in bluetooth ?? [])
                Tools.Children.Add(new TextBlock { Text = $"{device.Name} \u00b7 {device.Address} \u00b7 {(device.Connected ? "Connected" : "Disconnected")} \u00b7 Battery unavailable", Margin = new(8) });
        }
        else if (section == "Battery")
        {
            var inspect = new Button
            {
                Content = "Inspect wake blockers (powercfg /requests)",
                HorizontalAlignment = System.Windows.HorizontalAlignment.Left
            };
            inspect.Click += async (_, _) =>
            {
                var report = await WakeDiagnostics.Read(CancellationToken.None);
                System.Windows.MessageBox.Show(report.Status + "\n" + report.Output, "Wake blockers");
            };
            Tools.Children.Add(inspect);
        }
        else if (section == "History")
        {
            var refresh = new Button
            {
                Content = "Load last 24 hours (UTC hour app buckets)"
            };
            var export = new Button
            {
                Content = "Export stored history CSV\u2026"
            };
            export.Click += async (_, _) => await ExportStoredHistory();
            refresh.Click += async (_, _) =>
            {
                try
                {
                    var result = await Task.Run(() =>
                    {
                        using var history = History.OpenReader(MonitorHost.HistoryPath);
                        var since = DateTimeOffset.UtcNow.AddHours(-24);
                        return (history?.ReadSystem(since) ?? [], history?.ReadApps(since) ?? []);
                    });
                    Tools.Children.Clear();
                    Tools.Children.Add(refresh);
                    Tools.Children.Add(export);
                    Tools.Children.Add(new TextBlock { Text = $"{result.Item1.Length} minute buckets \u00b7 {result.Item1.Sum(p => p.ObservedSeconds):N0}s observed", Margin = new(8) });
                    var grid = new DataGrid
                    {
                        ItemsSource = result.Item2,
                        AutoGenerateColumns = true,
                        IsReadOnly = true,
                        CanUserAddRows = false,
                        Height = 320
                    };
                    Tools.Children.Add(grid);
                }
                catch (IOException e)
                {
                    System.Windows.MessageBox.Show(e.Message);
                }
            };
            Tools.Children.Add(refresh);
            Tools.Children.Add(export);
        }
    }

    string ProjectSummary(Snapshot s) => settings.ProjectRoots is not { Length: > 0 } ? "No project roots configured. Add roots in Settings; optional command-line matching requires separate opt-in." : host.Projects is not { } projects ? "Waiting for project discovery..." : string.Join("\n\n", projects.Projects.Select(p => p.Root + "\n" + string.Join("\n", p.Processes.Select(process => $"  {process.Name} ({process.Pid}) \u00b7 {process.Cpu:0.0}% \u00b7 {process.Evidence}")))) + "\n\n" + projects.Coverage;
    string Insights(Snapshot s)
    {
        var messages = host.Insights(s);
        return messages.Length > 0 ? string.Join("\n", messages) : "No threshold warnings in the current snapshot.";
    }

    void SearchChanged(object sender, TextChangedEventArgs e)
    {
        if (IsLoaded)
            appView.Refresh();
    }

    void Inspect(object sender, System.Windows.Input.MouseButtonEventArgs e)
    {
        if (AppGrid.SelectedItem is AppRow app && snapshot is { } s)
        {
            var rows = s.Processes.Where(p => Accounting.Identity(p) == app.Identity).ToArray();
            new Inspector(rows)
            {
                Owner = this
            }.Show();
        }
    }

    void Restore()
    {
        Show();
        WindowState = WindowState.Normal;
        Activate();
    }

    void BuildBreakdowns(Snapshot s)
    {
        double width = Math.Max(280, (ActualWidth - 80) / 3 - 12);
        var used = s.MemoryUsed.Value ?? 0;
        var available = Math.Max(0, (s.MemoryTotal.Value ?? 0) - used);
        Breakdowns.Children.Add(Breakdown("Memory by type", $"{Percent(s.MemoryTotal.Value > 0 ? used / s.MemoryTotal.Value * 100 : null)}\nin use", [("Used", used, "#347DE8"), ("Available", available, "#30AE7E")], width));
        var palette = new[]
        {
            "#4B3DB8",
            "#6658C4",
            "#8378D1",
            "#A49CDF",
            "#CBC6ED"
        };
        var apps = s.Apps.OrderByDescending(a => a.PrivateBytes).Take(4).ToArray();
        var segments = apps.Select((a, i) => (a.Name, (double)a.PrivateBytes.GetValueOrDefault(), palette[i])).Append(("Other", (double)Math.Max(0, s.Apps.Sum(a => a.PrivateBytes.GetValueOrDefault()) - apps.Sum(a => a.PrivateBytes.GetValueOrDefault())), palette[4])).ToArray();
        Breakdowns.Children.Add(Breakdown("Private commit by app (readable)", Bytes(s.Apps.Sum(a => a.PrivateBytes)) + "\nall apps", segments, width));
        Breakdowns.Children.Add(Card("Power by app", "Unavailable", "No reliable per-app watt provider is configured.", "#238B00", width));
    }

    Border Breakdown(string title, string caption, (string Name, double Value, string Color)[] segments, double width)
    {
        var panel = new StackPanel();
        panel.Children.Add(new TextBlock { Text = title, FontSize = 17, Foreground = Display.Brush("#4B3DB8"), Margin = new(0, 0, 0, 14) });
        var row = new DockPanel();
        var donut = new Donut
        {
            Width = 140,
            Height = 140,
            Caption = caption.Replace("\\n", "\n"),
            Segments = segments.Select(s => (s.Value, (System.Windows.Media.Color)System.Windows.Media.ColorConverter.ConvertFromString(s.Color))).ToArray()
        };
        DockPanel.SetDock(donut, Dock.Left);
        row.Children.Add(donut);
        var legend = new StackPanel
        {
            Margin = new(14, 5, 0, 0)
        };
        foreach (var segment in segments)
        {
            legend.Children.Add(new TextBlock { Text = $"\u25CF {segment.Name}  {Bytes(segment.Value)}", Style = (Style)FindResource("SecondaryText"), Margin = new(0, 3, 0, 3), TextTrimming = TextTrimming.CharacterEllipsis, ToolTip = segment.Name });
        }

        row.Children.Add(legend);
        panel.Children.Add(row);
        return Theme.Card(new Border
        {
            Width = width,
            MinHeight = 230,
            CornerRadius = new(22),
            Padding = new(20),
            Margin = new(5),
            Child = panel
        });
    }

    void RenderFlyout()
    {
        var s = snapshot;
        if (s is null || flyoutPanel is null)
            return;
        var panel = flyoutPanel;
        panel.Children.Clear();
        var tabs = new StackPanel
        {
            Orientation = System.Windows.Controls.Orientation.Horizontal
        };
        foreach (string name in new[]
        {
            "Overview",
            "CPU"
        }

        )
        {
            var button = new Button
            {
                Content = name
            };
            button.Click += (_, _) =>
            {
                flyoutSection = name;
                RenderFlyout();
            };
            tabs.Children.Add(button);
        }

        panel.Children.Add(tabs);
        panel.Children.Add(new TextBlock { Text = $"{s.At.ToLocalTime():HH:mm:ss} \u00b7 live snapshot {s.Id.ToString()[..8]}", Margin = new(8), Style = (Style)FindResource("SecondaryText") });
        if (flyoutSection == "Overview")
        {
            var grid = new WrapPanel();
            foreach (var data in new[]
            {
                ("CPU", Percent(s.Cpu.Value), "Machine CPU", "#347DE8"),
                ("Memory", Bytes(s.MemoryUsed.Value), "Physical in use", "#4B3DB8"),
                ("Network", Bytes(s.Download.Value) + "/s", "Down \u00b7 interface total", "#30AE7E"),
                ("Disk", Bytes(s.DiskFree.Value), "Free system volume", "#E89B00"),
                ("GPU", Percent(s.Gpu?.Value), "Busiest engine", "#EB6BA5"),
                ("Battery", Percent(s.Battery.Value), s.Battery.Value is null ? "No battery" : s.PowerState, "#238B00")
            }

            )
                grid.Children.Add(Card(data.Item1, data.Item2, data.Item3, data.Item4, 184, true));
            panel.Children.Add(grid);
        }
        else
            panel.Children.Add(Card("CPU", Percent(s.Cpu.Value), Collector.LogicalProcessorCount + " logical processors \u00b7 machine scale", "#347DE8", 378, true));
        panel.Children.Add(new TextBlock { Text = "Busiest apps", FontSize = 16, Margin = new(10) });
        foreach (var a in s.Apps.Take(5))
        {
            var button = new Button
            {
                Content = $"{a.Name}     {Percent(a.Cpu)}",
                HorizontalContentAlignment = System.Windows.HorizontalAlignment.Left
            };
            button.Click += (_, _) =>
            {
                flyout?.Close();
                Restore();
                new Inspector(s.Processes.Where(p => Accounting.Identity(p) == a.Identity).ToArray())
                {
                    Owner = this
                }.Show();
            };
            panel.Children.Add(button);
        }

        var footer = new StackPanel
        {
            Orientation = System.Windows.Controls.Orientation.Horizontal
        };
        var open = new Button
        {
            Content = "Open Dashboard"
        };
        open.Click += (_, _) =>
        {
            flyout?.Close();
            Restore();
        };
        footer.Children.Add(open);
        var config = new Button
        {
            Content = "Settings"
        };
        config.Click += (_, _) =>
        {
            flyout?.Close();
            Restore();
            SettingsClick(this, new RoutedEventArgs());
        };
        footer.Children.Add(config);
        var quit = new Button
        {
            Content = "Quit"
        };
        quit.Click += Quit;
        footer.Children.Add(quit);
        panel.Children.Add(footer);
    }

    public void OpenFlyout()
    {
        if (flyout is { IsVisible: true })
        {
            flyout.Close();
            return;
        }

        if (snapshot is null)
            return;
        flyoutPanel = new StackPanel
        {
            Margin = new(12)
        };
        var area = SystemParameters.WorkArea;
        flyout = new Window
        {
            Title = "Pulse quick view",
            Width = 450,
            Height = Math.Min(820, area.Height - 20),
            WindowStyle = WindowStyle.ToolWindow,
            ShowInTaskbar = false,
            Topmost = true,
            Content = new ScrollViewer
            {
                Content = flyoutPanel
            },
            Left = Math.Max(area.Left, area.Right - 460),
            Top = Math.Max(area.Top, area.Bottom - Math.Min(830, area.Height - 10))
        };
        var opened = flyout;
        bool closing = false;
        opened.Closing += (_, _) => closing = true;
        opened.Deactivated += (_, _) =>
        {
            if (!closing)
                opened.Close();
        };
        opened.Closed += (_, _) =>
        {
            if (ReferenceEquals(flyout, opened))
                flyout = null;
        };
        opened.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == System.Windows.Input.Key.Escape && !closing)
                opened.Close();
        };
        RenderFlyout();
        opened.Show();
        FlyoutPlacement.Place(opened);
    }

    void SettingsClick(object sender, RoutedEventArgs e)
    {
        var panel = new StackPanel
        {
            Margin = new(24)
        };
        var integration = new System.Windows.Controls.CheckBox
        {
            Content = "Enable local read-only CLI / MCP",
            IsChecked = settings.Integrations,
            Margin = new(0, 10, 0, 15)
        };
        panel.Children.Add(integration);
        var docker = new System.Windows.Controls.CheckBox
        {
            Content = "Enable local Docker Desktop discovery",
            IsChecked = settings.DockerEnabled
        };
        panel.Children.Add(docker);
        var agentLogs = new System.Windows.Controls.CheckBox
        {
            Content = "Read local Codex / Claude session metadata (opt-in)",
            IsChecked = settings.AgentLogsEnabled,
            Margin = new(0, 10, 0, 10)
        };
        panel.Children.Add(agentLogs);
        var details = new System.Windows.Controls.CheckBox
        {
            Content = "Allow CLI / MCP to explicitly request process arguments",
            IsChecked = settings.DetailedProcessAccess,
            Margin = new(0, 0, 0, 2)
        };
        panel.Children.Add(details);
        panel.Children.Add(new TextBlock { Text = "Command lines can contain tokens or passwords. MCP clients may forward them to an AI provider.", Style = (Style)FindResource("SecondaryText"), TextWrapping = TextWrapping.Wrap, FontSize = 12, Margin = new(20, 0, 0, 10) });
        var alerts = new System.Windows.Controls.CheckBox
        {
            Content = "Notify on sustained high CPU / memory and low disk space",
            IsChecked = settings.Alerts,
            Margin = new(0, 0, 0, 10)
        };
        panel.Children.Add(alerts);
        var signIn = new System.Windows.Controls.CheckBox
        {
            Content = StartupRegistration.PointsElsewhere ? "Start Pulse when I sign in (currently registered for another copy)" : "Start Pulse when I sign in (notification area only)",
            IsChecked = StartupRegistration.Enabled,
            Margin = new(0, 0, 0, 10)
        };
        panel.Children.Add(signIn);
        panel.Children.Add(new TextBlock { Text = "Sampling interval (1\u201310 seconds)" });
        var interval = new TextBox
        {
            Text = settings.IntervalSeconds.ToString(),
            Margin = new(0, 5, 0, 16)
        };
        panel.Children.Add(interval);
        panel.Children.Add(new TextBlock { Text = "Project roots (one absolute path per line)" });
        var projectArgs = new System.Windows.Controls.CheckBox
        {
            Content = "Inspect developer process arguments to match project roots",
            IsChecked = settings.ProjectArguments,
            Margin = new(0, 4, 0, 8)
        };
        panel.Children.Add(projectArgs);
        var roots = new TextBox
        {
            Text = string.Join(Environment.NewLine, settings.ProjectRoots ?? []),
            AcceptsReturn = true,
            Height = 100
        };
        panel.Children.Add(roots);
        panel.Children.Add(new TextBlock { Text = "History retention (1\u201390 days)", Margin = new(0, 16, 0, 0) });
        var retention = new TextBox
        {
            Text = settings.RetentionDays.ToString()
        };
        panel.Children.Add(retention);
        var save = new Button
        {
            Content = "Save"
        };
        panel.Children.Add(save);
        panel.Children.Add(new TextBlock { Text = "Appearance", Margin = new(0, 12, 0, 4) });
        var appearance = new System.Windows.Controls.ComboBox
        {
            ItemsSource = new[]
            {
                "System",
                "Light",
                "Dark"
            },
            SelectedItem = settings.Theme
        };
        panel.Children.Add(appearance);
        var window = new Window
        {
            Title = "Pulse settings",
            Owner = this,
            Width = 540,
            Height = 760,
            Content = new ScrollViewer
            {
                Content = panel,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto
            }
        };
        save.Click += (_, _) =>
        {
            if (!int.TryParse(interval.Text, out int seconds) || seconds < 1 || seconds > 10 || !int.TryParse(retention.Text, out int days) || days < 1 || days > 90)
            {
                System.Windows.MessageBox.Show("Enter a valid interval and retention.");
                return;
            }

            var paths = roots.Text.Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            if (paths.Any(p => !System.IO.Path.IsPathFullyQualified(p) || !Directory.Exists(p)))
            {
                System.Windows.MessageBox.Show("Project roots must be existing absolute directories.");
                return;
            }

            bool saved = false;
            Attempt("Saving settings", () =>
            {
                host.Configure(new(integration.IsChecked == true, seconds, days, paths, docker.IsChecked == true, agentLogs.IsChecked == true, details.IsChecked == true, (string? )appearance.SelectedItem ?? "System", projectArgs.IsChecked == true, alerts.IsChecked == true));
                saved = true;
            });
            if (!saved)
                return;
            if (signIn.IsChecked != StartupRegistration.Enabled || signIn.IsChecked == true && StartupRegistration.PointsElsewhere)
                Attempt("Updating sign-in startup", () => StartupRegistration.Set(signIn.IsChecked == true));
            Theme.Apply(settings.Theme);
            window.Close();
            Render();
        };
        window.ShowDialog();
    }

    void ExportPng(object sender, RoutedEventArgs e)
    {
        var dialog = new SaveFileDialog
        {
            Filter = "PNG image|*.png",
            FileName = "pulse-dashboard.png"
        };
        if (dialog.ShowDialog() == true)
            Attempt("PNG export", () => VisualExporter.Save(this, dialog.FileName));
    }

    void Export(object sender, RoutedEventArgs e)
    {
        var dialog = new SaveFileDialog
        {
            Filter = "CSV files|*.csv",
            FileName = "pulse-history.csv"
        };
        if (dialog.ShowDialog() != true)
            return;
        var builder = new StringBuilder("timestamp,cpu_percent,physical_used_bytes,download_bytes_sec,upload_bytes_sec,interval_seconds\n");
        foreach (var s in recent)
            builder.AppendLine(string.Join(",", s.At.ToString("O"), Num(s.Cpu.Value), Num(s.MemoryUsed.Value), Num(s.Download.Value), Num(s.Upload.Value), Num(s.Interval)));
        Attempt("CSV export", () => File.WriteAllText(dialog.FileName, builder.ToString()));
    }

    async Task ExportStoredHistory()
    {
        var dialog = new SaveFileDialog
        {
            Filter = "CSV files|*.csv",
            FileName = "pulse-stored-history.csv"
        };
        if (dialog.ShowDialog() != true)
            return;
        int hours = Math.Clamp(settings.RetentionDays, 1, 30) * 24;
        try
        {
            string text = await Task.Run(() =>
            {
                int bucket = History.BucketMinutes(hours);
                using var history = History.OpenReader(MonitorHost.HistoryPath);
                var builder = new StringBuilder($"bucket_start_utc,bucket_minutes,cpu_percent,physical_used_bytes,download_bytes_sec,upload_bytes_sec,observed_seconds\n");
                foreach (var p in history?.ReadSystem(DateTimeOffset.UtcNow.AddHours(-hours), bucket) ?? [])
                    builder.AppendLine(string.Join(",", DateTimeOffset.FromUnixTimeMilliseconds(p.At).ToString("O"), bucket, Num(p.Cpu), Num(p.Memory), Num(p.Download), Num(p.Upload), Num(p.ObservedSeconds)));
                return builder.ToString();
            });
            Attempt("History export", () => File.WriteAllText(dialog.FileName, text));
        }
        catch (IOException e)
        {
            System.Windows.MessageBox.Show("History export failed: " + e.Message, "Pulse", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    static string Num(double? n) => n?.ToString("R", System.Globalization.CultureInfo.InvariantCulture) ?? "";
    public void AssertTheme(){var card=FindResource("Card");if(Cards.Children.OfType<Border>().Any(b=>!ReferenceEquals(b.Background,card))||!ReferenceEquals(Details.Background,card))throw new InvalidOperationException("Theme surfaces did not update with text resources");}
    public Snapshot? CurrentSnapshot => snapshot;

    public void RequestQuit() => Quit(this, new RoutedEventArgs());
    async void Quit(object? sender, RoutedEventArgs e)
    {
        if (quitting)
            return;
        quitting = true;
        flyout?.Close();
        tray.Visible = false;
        tray.Icon?.Dispose();
        tray.Dispose();
        // Shutdown is bounded (B13): the host abandons stuck loops after a few seconds, and the process is
        // forced to exit if WPF shutdown itself does not complete.
        int code = Environment.ExitCode;
        _ = Task.Delay(MonitorHost.ShutdownTimeout + TimeSpan.FromSeconds(3)).ContinueWith(_ => Environment.Exit(code), TaskScheduler.Default);
        try
        {
            await host.DisposeAsync().AsTask().WaitAsync(MonitorHost.ShutdownTimeout + TimeSpan.FromSeconds(1));
        }
        catch (TimeoutException timeout)
        {
            ErrorLog.Write("Host shutdown exceeded its bound", timeout);
        }
        finally
        {
            System.Windows.Application.Current.Shutdown(code);
        }
    }
}
