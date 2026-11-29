[CmdletBinding()]
# Smoke test and performance measurement for the desktop app (pulse-app.exe) on Windows.
#
# 1. Starts the app on a fresh data directory with integrations enabled through settings.json.
# 2. Waits for the main window and for the engine to answer the CLI `status` over the pipe.
# 3. Captures a screenshot of the window.
# 4. Measures CPU and private memory of the app and its WebView2 processes with the window open.
# 5. Closes the window (it hides to the tray), checks the WebView2 processes go away and the engine keeps
#    sampling, and measures again while hidden.
# 6. Asks the running instance to quit with a second launch (`--quit`) and checks it exits cleanly.
#
# Writes perf-report.json, summary.md, status-*.json and window-*.png to -Out.
param(
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Cli,
    [string]$Out = 'artifacts/app-smoke',
    [int]$Seconds = 60
)
$ErrorActionPreference = 'Stop'
$App = (Resolve-Path -LiteralPath $App).Path
$Cli = (Resolve-Path -LiteralPath $Cli).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path
$data = Join-Path ([IO.Path]::GetTempPath()) ("pulse-app-smoke-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $data | Out-Null
# Integrations on (so the CLI can reach the engine) and 2 s sampling; the close explanation was already seen, so
# closing the window hides Pulse to the tray.
'{"Integrations":true,"IntervalSeconds":2,"Theme":"Light"}' | Set-Content -LiteralPath (Join-Path $data 'settings.json') -Encoding ascii
'{"CloseHintShown":true}' | Set-Content -LiteralPath (Join-Path $data 'desktop.json') -Encoding ascii
$env:PULSE_DATA_DIR = $data

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class PulseWin {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
    // The visible top-level window of `pid` titled exactly `title` and larger than 200x200 (the app also owns
    // small hidden helper windows: the tray, the event loop and the single-instance listener).
    public static IntPtr Find(uint pid, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p != pid || !IsWindowVisible(h)) return true;
            var sb = new System.Text.StringBuilder(256); GetWindowText(h, sb, 256);
            RECT r; GetWindowRect(h, out r);
            if (sb.ToString() == title && r.Right - r.Left > 200 && r.Bottom - r.Top > 200) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static string Capture(IntPtr h, string printPath, string screenPath) {
        RECT r; GetWindowRect(h, out r);
        int w = Math.Max(1, r.Right - r.Left), ht = Math.Max(1, r.Bottom - r.Top);
        using (var bmp = new Bitmap(w, ht)) {
            using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); }
            bmp.Save(printPath, ImageFormat.Png);
        }
        SetForegroundWindow(h);
        System.Threading.Thread.Sleep(500);
        using (var bmp = new Bitmap(w, ht)) {
            using (var g = Graphics.FromImage(bmp)) { g.CopyFromScreen(r.Left, r.Top, 0, 0, new Size(w, ht)); }
            bmp.Save(screenPath, ImageFormat.Png);
        }
        return w + "x" + ht;
    }
    // Distinct colours in a sample grid: a blank or black capture has very few.
    public static int Colours(string path) {
        using (var bmp = new Bitmap(path)) {
            var set = new System.Collections.Generic.HashSet<int>();
            for (int x = 0; x < bmp.Width; x += Math.Max(1, bmp.Width / 64))
                for (int y = 0; y < bmp.Height; y += Math.Max(1, bmp.Height / 64)) set.Add(bmp.GetPixel(x, y).ToArgb());
            return set.Count;
        }
    }
}
'@

function Get-Tree([int]$RootId) {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name)
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($RootId)
    do {
        $added = $false
        foreach ($p in $all) {
            if ($ids.Contains([int]$p.ParentProcessId) -and -not $ids.Contains([int]$p.ProcessId)) { [void]$ids.Add([int]$p.ProcessId); $added = $true }
        }
    } while ($added)
    $ids
}

function Get-Usage([int]$RootId) {
    $cpu = 0.0; $appPrivate = 0; $treePrivate = 0; $count = 0
    foreach ($id in (Get-Tree $RootId)) {
        $p = Get-Process -Id $id -ErrorAction SilentlyContinue
        if (-not $p) { continue }
        $count++
        $cpu += $p.TotalProcessorTime.TotalSeconds
        $treePrivate += $p.PrivateMemorySize64
        if ($id -eq $RootId) { $appPrivate = $p.PrivateMemorySize64 }
    }
    [pscustomobject]@{ Cpu = $cpu; AppPrivate = $appPrivate; TreePrivate = $treePrivate; Processes = $count }
}

function Measure-Phase([int]$RootId, [string]$Name) {
    $start = Get-Usage $RootId
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $peakApp = $start.AppPrivate; $peakTree = $start.TreePrivate
    while ($clock.Elapsed.TotalSeconds -lt $Seconds) {
        Start-Sleep -Seconds 5
        $u = Get-Usage $RootId
        $peakApp = [Math]::Max($peakApp, $u.AppPrivate); $peakTree = [Math]::Max($peakTree, $u.TreePrivate)
    }
    $end = Get-Usage $RootId
    $wall = $clock.Elapsed.TotalSeconds
    $logical = [Environment]::ProcessorCount
    [pscustomobject]@{
        phase = $Name
        seconds = [Math]::Round($wall, 1)
        logicalProcessors = $logical
        processes = $end.Processes
        cpuSeconds = [Math]::Round($end.Cpu - $start.Cpu, 3)
        cpuPercentOfMachine = [Math]::Round(100 * ($end.Cpu - $start.Cpu) / $wall / $logical, 3)
        appPrivateMB = [Math]::Round($end.AppPrivate / 1MB, 1)
        appPrivatePeakMB = [Math]::Round($peakApp / 1MB, 1)
        totalPrivateMB = [Math]::Round($end.TreePrivate / 1MB, 1)
        totalPrivatePeakMB = [Math]::Round($peakTree / 1MB, 1)
    }
}

function Wait-Status([string]$Name) {
    for ($i = 0; $i -lt 40; $i++) {
        $text = & $Cli status 2>&1
        if ($LASTEXITCODE -eq 0) {
            $text | Set-Content -LiteralPath (Join-Path $Out "status-$Name.json")
            return ($text | Out-String | ConvertFrom-Json)
        }
        Start-Sleep -Milliseconds 500
    }
    throw "The CLI could not reach the engine ($Name): $text"
}

$report = [ordered]@{ app = $App; dataDir = $data; checks = [ordered]@{} }
$proc = Start-Process -FilePath $App -PassThru
try {
    # Main window.
    $hwnd = [IntPtr]::Zero
    for ($i = 0; $i -lt 60 -and $hwnd -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 500; $hwnd = [PulseWin]::Find([uint32]$proc.Id, 'Pulse') }
    if ($hwnd -eq [IntPtr]::Zero) { throw 'The main window did not appear within 30 seconds.' }
    $report.checks.windowOpened = $true

    # Engine sampling, through the pipe that exists only because integrations are on.
    $firstStatus = Wait-Status 'open-1'
    Start-Sleep -Seconds 5
    $secondStatus = Wait-Status 'open-2'
    # A new snapshot identity 5 s later shows the engine is sampling.
    $report.checks.engineSampling = [bool]$firstStatus.Data.Id -and [bool]$secondStatus.Data.Id -and $firstStatus.Data.Id -ne $secondStatus.Data.Id
    $report.checks.health = $secondStatus.Data.health
    if (-not $report.checks.engineSampling) { throw "No new snapshot within 5 s: $($firstStatus.Data.Id) / $($secondStatus.Data.Id)" }

    # Screenshot once the page has had time to render.
    Start-Sleep -Seconds 3
    $size = [PulseWin]::Capture($hwnd, (Join-Path $Out 'window-printwindow.png'), (Join-Path $Out 'window-screen.png'))
    $report.checks.screenshot = [ordered]@{ size = $size; printWindowColours = [PulseWin]::Colours((Join-Path $Out 'window-printwindow.png')); screenColours = [PulseWin]::Colours((Join-Path $Out 'window-screen.png')) }

    $open = Measure-Phase $proc.Id 'window open'

    # Close the window: Pulse stays in the tray and its webview is destroyed.
    [void][PulseWin]::PostMessage($hwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
    $closed = $false
    for ($i = 0; $i -lt 40; $i++) { Start-Sleep -Milliseconds 500; if ([PulseWin]::Find([uint32]$proc.Id, 'Pulse') -eq [IntPtr]::Zero) { $closed = $true; break } }
    $report.checks.windowClosed = $closed
    if (-not $closed) { throw 'The window did not close.' }
    if ($proc.HasExited) { throw 'Closing the window ended the app instead of hiding it to the tray.' }
    $webviews = 0
    for ($i = 0; $i -lt 30; $i++) {
        $webviews = @((Get-Tree $proc.Id) | Where-Object { $_ -ne $proc.Id }).Count
        if ($webviews -eq 0) { break }
        Start-Sleep -Milliseconds 500
    }
    $report.checks.webviewProcessesAfterClose = $webviews
    $hiddenStatus = Wait-Status 'hidden'
    $report.checks.engineSamplingWhileHidden = $hiddenStatus.Data.Id -ne $secondStatus.Data.Id
    if (-not $report.checks.engineSamplingWhileHidden) { throw 'No new snapshot while hidden to the tray.' }

    $hidden = Measure-Phase $proc.Id 'hidden to tray'
    $report.measurements = @($open, $hidden)

    # A second launch with --quit asks the running instance to quit.
    $quitter = Start-Process -FilePath $App -ArgumentList '--quit' -PassThru
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $exited = $proc.WaitForExit(15000)
    $report.checks.quitSeconds = [Math]::Round($clock.Elapsed.TotalSeconds, 2)
    $report.checks.quitCleanly = $exited -and $proc.ExitCode -eq 0
    [void]$quitter.WaitForExit(10000)
    $report.checks.quitLauncherExitCode = if ($quitter.HasExited) { $quitter.ExitCode } else { 'still running' }
    if (-not $exited) { throw 'The app did not quit within 15 seconds of --quit.' }
    if ($proc.ExitCode -ne 0) { throw "The app exited with code $($proc.ExitCode)." }
    $log = Join-Path $data 'error.log'
    $report.checks.errorLog = if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Raw } else { $null }
}
finally {
    if (-not $proc.HasExited) { $proc.Kill(); $proc.WaitForExit() }
    $report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $Out 'perf-report.json')
    if (Test-Path -LiteralPath (Join-Path $data 'error.log')) { Copy-Item -LiteralPath (Join-Path $data 'error.log') -Destination (Join-Path $Out 'error.log') }
}

$rows = foreach ($m in $report.measurements) {
    "| $($m.phase) | $($m.seconds) s | $($m.cpuPercentOfMachine)% ($($m.cpuSeconds) CPU-s, $($m.logicalProcessors) logical) | $($m.appPrivateMB) MB (peak $($m.appPrivatePeakMB)) | $($m.totalPrivateMB) MB (peak $($m.totalPrivatePeakMB)) | $($m.processes) |"
}
$summary = @(
    '## Desktop app smoke and performance', '',
    "Window opened, engine sampling over the pipe, screenshot $($report.checks.screenshot.size), WebView2 processes after close: $($report.checks.webviewProcessesAfterClose), quit in $($report.checks.quitSeconds) s with exit code 0.", '',
    '| Phase | Window | CPU (machine) | pulse-app private | With WebView2 private | Processes |', '|---|---|---|---|---|---|'
) + $rows
$summary -join "`n" | Set-Content -LiteralPath (Join-Path $Out 'summary.md')
if ($env:GITHUB_STEP_SUMMARY) { $summary -join "`n" | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY }
$summary -join "`n"
