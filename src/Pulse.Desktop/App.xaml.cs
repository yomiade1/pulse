using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace Pulse.Desktop;
public partial class App : System.Windows.Application
{
    Mutex? singleton;
    void PreferencesChanged(object sender, Microsoft.Win32.UserPreferenceChangedEventArgs e) => Dispatcher.BeginInvoke(() => Theme.Apply(Pulse.DataPaths.Load().Theme));
    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        Theme.Apply(Pulse.DataPaths.Load().Theme);
        Microsoft.Win32.SystemEvents.UserPreferenceChanged += PreferencesChanged;
        bool smoke = e.Args is ["--smoke", _];
        DispatcherUnhandledException += (_, error) =>
        {
            error.Handled = true;
            Pulse.ErrorLog.Write("Unhandled UI exception", error.Exception);
            if (smoke)
            {
                // Validation runs must fail loudly.
                Environment.ExitCode = 1;
                if (MainWindow is MainWindow failing)
                    failing.RequestQuit();
                else
                    Shutdown(1);
                return;
            }

            // A failed UI action must not stop monitoring. One non-modal, de-duplicated, rate-limited notice
            // replaces the modal box that previously stacked up once per failing render (B2).
            if (MainWindow is MainWindow window)
                window.ShowNotice("Pulse hit a problem", $"{error.Exception.Message} Details are in {Pulse.ErrorLog.PathName}.");
        };
        AppDomain.CurrentDomain.UnhandledException += (_, error) =>
        {
            if (error.ExceptionObject is Exception exception)
                Pulse.ErrorLog.Write("Unhandled exception (process terminating: " + error.IsTerminating + ")", exception);
        };
        TaskScheduler.UnobservedTaskException += (_, error) =>
        {
            Pulse.ErrorLog.Write("Unobserved task exception", error.Exception);
            error.SetObserved();
        };
        singleton = new Mutex(true, "Local\\PulseWindows-" + System.Security.Principal.WindowsIdentity.GetCurrent().User!.Value, out bool first);
        if (!first)
        {
            System.Windows.MessageBox.Show("Pulse is already running. Open it from the notification area.");
            Shutdown();
            return;
        }

        var main = new MainWindow();
        // Sign-in launches start in the notification area only.
        if (!e.Args.Contains(StartupRegistration.BackgroundArgument))
            main.Show();
        if (e.Args is ["--smoke", var directory])
        {
            var timer = new DispatcherTimer
            {
                Interval = TimeSpan.FromSeconds(8)
            };
            timer.Tick += async (_, _) =>
            {
                timer.Stop();
                try
                {
                    Directory.CreateDirectory(directory);
                    main.Width = 1440;
                    main.Height = 1000;
                    main.UpdateLayout();
                    VisualExporter.Save(main, System.IO.Path.Combine(directory, "overview.png"));
                    main.Width = 900;
                    main.Height = 700;
                    main.UpdateLayout();
                    VisualExporter.Save(main, System.IO.Path.Combine(directory, "narrow.png"));
                    main.OpenFlyout();
                    await Task.Delay(500);
                    var flyout = Windows.OfType<Window>().FirstOrDefault(w => w.Title == "Pulse quick view");
                    if (flyout is not null)
                        VisualExporter.Save(flyout, System.IO.Path.Combine(directory, "flyout.png"));
                    flyout?.Close();
                    main.Width = 1440;
                    main.Height = 1000;
                    Theme.Apply("Dark");
                    main.AssertTheme();
                    main.UpdateLayout();
                    await Task.Delay(300);
                    VisualExporter.Save(main, System.IO.Path.Combine(directory, "dark.png"));
                    Theme.Apply("Light");
                    var self = main.CurrentSnapshot?.Processes.FirstOrDefault(p => p.Pid == Environment.ProcessId);
                    if (self is not null)
                    {
                        var inspector = new Inspector([self]);
                        inspector.Show();
                        await Task.Delay(1000);
                        VisualExporter.Save(inspector, System.IO.Path.Combine(directory, "inspector.png"));
                        inspector.Close();
                    }

                    main.Hide();
                    using (var process = System.Diagnostics.Process.GetCurrentProcess())
                    {
                        var startCpu = process.TotalProcessorTime;
                        var elapsed = System.Diagnostics.Stopwatch.StartNew();
                        long peakPrivate = 0;
                        for (int sample = 0; sample < 100; sample++)
                        {
                            await Task.Delay(100);
                            var memory = Pulse.Collector.ReadCurrentMemory();
                            peakPrivate = Math.Max(peakPrivate, memory.PrivateBytes);
                        }

                        var report = new
                        {
                            phase = "warm hidden dashboard; 10 second spot check, not a full performance gate",
                            elapsedSeconds = elapsed.Elapsed.TotalSeconds,
                            cpuSeconds = (process.TotalProcessorTime - startCpu).TotalSeconds,
                            machineCpuPercent = (process.TotalProcessorTime - startCpu).TotalSeconds / elapsed.Elapsed.TotalSeconds / Pulse.Collector.LogicalProcessorCount * 100,
                            sampledPeakPrivateBytes = peakPrivate,
                            lifetimePeakWorkingSetBytes = Pulse.Collector.ReadCurrentMemory().PeakWorkingSet,
                            processes = "one host process; Docker/agent providers disabled; IPC may be enabled for validation"
                        };
                        File.WriteAllText(System.IO.Path.Combine(directory, "performance.json"), System.Text.Json.JsonSerializer.Serialize(report, new System.Text.Json.JsonSerializerOptions { WriteIndented = true }));
                    }

                    File.WriteAllText(System.IO.Path.Combine(directory, "smoke.txt"), "WPF startup, live sampling, responsive layout and flyout rendering completed.");
                }
                catch (Exception error)
                {
                    File.WriteAllText(System.IO.Path.Combine(directory, "smoke-error.txt"), error.ToString());
                    Environment.ExitCode = 1;
                }
                finally
                {
                    main.RequestQuit();
                }
            };
            timer.Start();
        }
    }

    protected override void OnExit(ExitEventArgs e)
    {
        Microsoft.Win32.SystemEvents.UserPreferenceChanged -= PreferencesChanged;
        singleton?.Dispose();
        base.OnExit(e);
    }
}
