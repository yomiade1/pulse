[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$pulseRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$pulseBinary = Join-Path $pulseRoot 'artifacts\Pulse-Windows\Pulse.Desktop.exe'
$pulseCli = Join-Path $pulseRoot 'artifacts\Pulse-Windows\Pulse.Cli.exe'
$pulseRun = Join-Path $pulseRoot ('artifacts\release-check-' + [DateTime]::UtcNow.ToString('yyyyMMddHHmmss'))
$pulseData = Join-Path $pulseRun 'data'
[IO.Directory]::CreateDirectory($pulseData) | Out-Null
$pulseSettings = Join-Path $pulseData 'settings.json'
if (Test-Path -LiteralPath $pulseSettings) { Copy-Item -LiteralPath $pulseSettings -Destination ($pulseSettings + '.bak') -Force }
@{Integrations=$true; IntervalSeconds=2; RetentionDays=7; DockerEnabled=$false; AgentLogsEnabled=$false; ProjectArguments=$false} | ConvertTo-Json | Set-Content -LiteralPath $pulseSettings -Encoding UTF8
$env:PULSE_DATA_DIR = $pulseData
$pulseMutex = $null
$pulseMutexName = 'Local\PulseWindows-' + [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ([Threading.Mutex]::TryOpenExisting($pulseMutexName,[ref]$pulseMutex)) { $pulseMutex.Dispose(); throw 'An existing Pulse host is running. Visual smoke was not launched.' }
$pulseProcess = Start-Process -FilePath $pulseBinary -ArgumentList @('--smoke',('"' + $pulseRun + '"')) -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $pulseRun 'stdout.txt') -RedirectStandardError (Join-Path $pulseRun 'stderr.txt')
$pulseOwnedHandle = $pulseProcess.Handle
try {
    $pulseStatus = $null
    for ($attempt=0; $attempt -lt 12; $attempt++) {
        $pulseJson = & $pulseCli snapshot
        if ($LASTEXITCODE -eq 0) { $pulseStatus=$pulseJson | ConvertFrom-Json; break }
        Start-Sleep -Milliseconds 250
    }
    if (-not $pulseStatus.Data.Id) { throw 'No live standalone snapshot received.' }
    $pulseStatus | ConvertTo-Json -Depth 50 | Set-Content -LiteralPath (Join-Path $pulseRun 'snapshot.json') -Encoding UTF8
    $pulseSummary = (& $pulseCli status) | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $pulseSummary.Data.stale -ne $false -or -not ($pulseSummary.Data.processes -is [int])) { throw 'Compact live status summary failed.' }
    $pulseSelf = $pulseStatus.Data.Processes | Where-Object {$_.Pid -eq $pulseProcess.Id} | Select-Object -First 1
    if (-not ($pulseSelf.Created -is [string])) { throw 'Process creation identity was not serialized as an exact string.' }
    $pulseDetail = & $pulseCli process --pid $pulseProcess.Id --created $pulseSelf.Created
    if ($LASTEXITCODE -ne 0) { throw 'Standalone process inspection failed.' }
    $pulseDetail | Set-Content -LiteralPath (Join-Path $pulseRun 'process.json') -Encoding UTF8
    $pulseCsv = & $pulseCli top --csv
    if ($LASTEXITCODE -ne 0 -or -not ($pulseCsv[0] -like '*Identity*')) { throw 'Standalone CSV export failed.' }
    $pulseCsv | Set-Content -LiteralPath (Join-Path $pulseRun 'top.csv') -Encoding UTF8
    $pulseMcp = @(
        '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"release-check","version":"1"}}}',
        '{"jsonrpc":"2.0","id":2,"method":"tools/list"}',
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{}}}'
    ) | & $pulseCli --mcp
    if ($LASTEXITCODE -ne 0 -or $pulseMcp.Count -ne 3) { throw 'Standalone stdio MCP failed.' }
    $pulseMcp | Set-Content -LiteralPath (Join-Path $pulseRun 'mcp.jsonl') -Encoding UTF8
    if (($pulseMcp[2] | ConvertFrom-Json).result.isError) { throw 'MCP could not read the shared standalone host.' }
    if (-not $pulseProcess.WaitForExit(45000)) { throw 'Standalone smoke did not finish within 45 seconds.' }
    if ($pulseProcess.ExitCode -ne 0) { throw "Standalone host failed: $($pulseProcess.ExitCode)" }
    if ((Test-Path -LiteralPath (Join-Path $pulseRun 'smoke-error.txt')) -or (Test-Path -LiteralPath (Join-Path $pulseData 'error.log'))) { throw 'Standalone smoke recorded an application error.' }
    foreach ($file in @('overview.png','narrow.png','flyout.png','dark.png','inspector.png','performance.json','smoke.txt')) { if (-not (Test-Path -LiteralPath (Join-Path $pulseRun $file))) { throw "Missing smoke artifact: $file" } }
    $pulseDestination = Join-Path $pulseRoot 'artifacts\install-check\PulseWindows'
    & (Join-Path $pulseRoot 'Install-Pulse.ps1') -Destination $pulseDestination -NoShortcut
    & (Join-Path $pulseRoot 'Install-Pulse.ps1') -Destination $pulseDestination -NoShortcut
    if ((Get-FileHash -LiteralPath $pulseBinary).Hash -ne (Get-FileHash -LiteralPath (Join-Path $pulseDestination 'Pulse.Desktop.exe')).Hash) { throw 'Installed executable digest differs from the published build.' }
    if ((Get-Content -LiteralPath (Join-Path $pulseDestination 'pulse-install.json') -Raw | ConvertFrom-Json).Version -ne (Get-Item -LiteralPath $pulseBinary).VersionInfo.ProductVersion) { throw 'Install marker version differs from the executable version.' }
    & (Join-Path $pulseDestination 'Uninstall-Pulse.ps1') -InstallPath $pulseDestination -NoShortcut -RemoveBackups
    if ((Test-Path -LiteralPath $pulseDestination) -or @(Get-ChildItem -LiteralPath (Split-Path -Parent $pulseDestination) -Filter 'PulseWindows.backup-*' -ErrorAction SilentlyContinue).Count -ne 0) { throw 'Isolated uninstall left files behind.' }
    'PASS: standalone startup/clean shutdown, live JSON/process/CSV, stdio MCP, responsive/dark/inspector/flyout rendering, isolated install, backed-up update and uninstall.' | Tee-Object -FilePath (Join-Path $pulseRun 'verification.txt')
    $pulseRun | Set-Content -LiteralPath (Join-Path $pulseRoot 'artifacts\latest-validation-run.txt')
    Get-Content -LiteralPath (Join-Path $pulseRun 'performance.json')
}
finally {
    if (-not $pulseProcess.HasExited) { $pulseProcess.Kill(); $pulseProcess.WaitForExit() }
    $pulseProcess.Dispose()
}
