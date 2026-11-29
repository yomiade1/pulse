[CmdletBinding()]
# Install, upgrade and uninstall test for both installers on a clean Windows runner (silent, no prompts).
#
# 1. Seeds a 0.2.1 install for this user: %LOCALAPPDATA%\Programs\PulseWindows with its install marker, the
#    "Pulse Windows" Start menu shortcut, the Run value PulseWindows pointing at the old Pulse.Desktop.exe, and the
#    data root %LOCALAPPDATA%\PulseWindows with 0.2.1 settings and a schema 3 history.db written by the 0.3.0 engine.
# 2. Per-user NSIS setup (/S): files, Start menu shortcut with the app identity, uninstall entry; data root
#    byte-for-byte unchanged by the installer.
# 3. Starts the installed app (--background): the 0.2.1 copy is migrated (Run value now starts the new app, old
#    shortcut and folder removed), the engine answers the installed CLI over the pipe, history.db is migrated to
#    schema 4 with the seeded readings rolled up, settings keep every 0.2.1 value.
# 4. Runs tests/app/Smoke-App.ps1 (window, screenshot, CPU and memory open and hidden, --quit) on the installed app.
# 5. Installs the same setup again over itself (the upgrade path an update takes) and checks data is untouched.
# 6. Silent uninstall: program files, shortcut and Run value removed; data root kept.
# 7. Per-machine MSI (msiexec /qn ALLUSERS=1): Program Files, HKLM InstallDir, common Start menu shortcut, the
#    installed app starts; silent uninstall removes them and this user's Run value, and keeps the data root.
#
# Writes summary.md, logs and screenshots to -Out. Fails with a message naming the first broken expectation.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Msi,
    [string]$Out = 'artifacts/installer-test',
    [string]$Fixture = 'tests/fixtures/history-schema3.db',
    [int]$Seconds = 60,
    # The history schema the installed engine writes (4 from 1.0.0).
    [int]$ExpectSchema = 4
)
$ErrorActionPreference = 'Stop'
$Setup = (Resolve-Path -LiteralPath $Setup).Path
$Msi = (Resolve-Path -LiteralPath $Msi).Path
$Fixture = (Resolve-Path -LiteralPath $Fixture).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path
$summary = [System.Collections.Generic.List[string]]::new()
function Note([string]$text) { Write-Host $text; $summary.Add("- $text") }
function Expect([bool]$condition, [string]$what) {
    if (-not $condition) { $summary.Add("- FAILED: $what"); $summary | Set-Content -LiteralPath (Join-Path $Out 'summary.md'); throw "FAILED: $what" }
    Note "ok: $what"
}
function Wait-Until([scriptblock]$check, [int]$seconds, [string]$what) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) { if (& $check) { return $true }; Start-Sleep -Milliseconds 500 }
    Expect $false $what
}
function Hash([string]$path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash }
function Shortcut-Target([string]$lnk) {
    $shell = New-Object -ComObject WScript.Shell
    try { $s = $shell.CreateShortcut($lnk); try { $s.TargetPath } finally { [Runtime.InteropServices.Marshal]::ReleaseComObject($s) | Out-Null } }
    finally { [Runtime.InteropServices.Marshal]::ReleaseComObject($shell) | Out-Null }
}
function Run-Value { (Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name PulseWindows -ErrorAction SilentlyContinue).PulseWindows }
function Python-Sql([string]$db, [string]$sql) {
    # Python's sqlite3 reads the database without Pulse; it ships with the runner image. Returns the first row as
    # an array of values (one line per value, so PowerShell does not unroll nested arrays).
    $code = "import sqlite3,sys; c=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro', uri=True); print('\n'.join('' if v is None else str(v) for v in c.execute(sys.argv[2]).fetchone()))"
    $lines = @(& python -c $code $db $sql)
    if ($LASTEXITCODE -ne 0) { throw "sqlite query failed: $sql" }
    ,$lines
}
function Stop-Pulse([string]$exe) {
    if (Test-Path -LiteralPath $exe) { & $exe --quit | Out-Null }
    Wait-Until { -not (Get-Process -Name pulse-app -ErrorAction SilentlyContinue) } 20 'Pulse quits on --quit' | Out-Null
}

$local = $env:LOCALAPPDATA
$programs = [Environment]::GetFolderPath('Programs')
$data = Join-Path $local 'PulseWindows'
$oldDir = Join-Path $local 'Programs\PulseWindows'
$oldLink = Join-Path $programs 'Pulse Windows.lnk'
Remove-Item Env:\PULSE_DATA_DIR -ErrorAction SilentlyContinue

# ---- 1. seed a 0.2.1 install and data root ----
New-Item -ItemType Directory -Force -Path $oldDir, $data | Out-Null
@{ AppId = 'PulseWindows'; Version = '0.2.1'; InstalledAt = '2026-11-01T09:00:00.0000000+00:00' } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $oldDir 'pulse-install.json') -Encoding UTF8
Copy-Item -LiteralPath "$env:SystemRoot\System32\where.exe" -Destination (Join-Path $oldDir 'Pulse.Desktop.exe')
$shell = New-Object -ComObject WScript.Shell
$lnk = $shell.CreateShortcut($oldLink); $lnk.TargetPath = Join-Path $oldDir 'Pulse.Desktop.exe'; $lnk.Save()
[Runtime.InteropServices.Marshal]::ReleaseComObject($lnk) | Out-Null; [Runtime.InteropServices.Marshal]::ReleaseComObject($shell) | Out-Null
New-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name PulseWindows -Value ('"' + (Join-Path $oldDir 'Pulse.Desktop.exe') + '" --tray') -PropertyType String -Force | Out-Null
# 0.2.1 settings (no 1.0 fields), integrations on so the CLI can reach the engine, retention long enough to keep the
# seeded readings (they end 2026-11-28).
'{"Integrations":true,"IntervalSeconds":2,"RetentionDays":365,"ProjectRoots":null,"DockerEnabled":false,"AgentLogsEnabled":false,"DetailedProcessAccess":false,"Theme":"Dark","ProjectArguments":false,"Alerts":true}' |
    Set-Content -LiteralPath (Join-Path $data 'settings.json') -Encoding ascii
'{"CloseHintShown":true}' | Set-Content -LiteralPath (Join-Path $data 'desktop.json') -Encoding ascii
Copy-Item -LiteralPath $Fixture -Destination (Join-Path $data 'history.db')
$seed = Python-Sql (Join-Path $data 'history.db') 'SELECT (SELECT COUNT(*) FROM readings), (SELECT SUM(interval) FROM readings), (SELECT SUM(observed) FROM app_hours)'
$seedReadings = [int]$seed[0]; $seedSeconds = [double]$seed[1]; $seedAppSeconds = [double]$seed[2]
Note "seeded 0.2.1 install, Run value, shortcut and data root ($seedReadings readings, $seedSeconds s observed, schema 3)"
$before = @{ settings = Hash (Join-Path $data 'settings.json'); history = Hash (Join-Path $data 'history.db') }

# ---- 2. per-user NSIS install ----
$p = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
Expect ($p.ExitCode -eq 0) "NSIS setup /S exits 0 (got $($p.ExitCode))"
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Pulse'
$entry = Get-ItemProperty -LiteralPath $uninstallKey -ErrorAction SilentlyContinue
Expect ($null -ne $entry) 'per-user uninstall entry exists (HKCU)'
$dir = $entry.InstallLocation.Trim('"')
$app = Join-Path $dir 'pulse-app.exe'
$cli = Join-Path $dir 'pulse.exe'
Expect ((Test-Path $app) -and (Test-Path $cli) -and (Test-Path (Join-Path $dir 'uninstall.exe'))) "app, CLI and uninstaller installed in $dir"
Expect ($dir.StartsWith($local, [StringComparison]::OrdinalIgnoreCase)) 'per-user install is under LOCALAPPDATA (no elevation)'
Expect ($entry.DisplayVersion -eq '1.0.0-rc.1') "uninstall entry version is 1.0.0-rc.1 (got $($entry.DisplayVersion))"
$link = Join-Path $programs 'Pulse.lnk'
Expect ((Test-Path $link) -and ((Shortcut-Target $link) -ieq $app)) 'Start menu shortcut targets the installed app'
Expect ((Hash (Join-Path $data 'settings.json')) -eq $before.settings -and (Hash (Join-Path $data 'history.db')) -eq $before.history) 'installer left settings.json and history.db untouched'
Expect ((Test-Path $oldDir) -and ((Run-Value) -like '*Pulse.Desktop.exe*')) 'installer itself does not remove the 0.2.1 copy (the app migrates it)'

# ---- 3. first start: migration, engine, history schema 4 ----
Start-Process -FilePath $app -ArgumentList '--background' | Out-Null
$status = $null
Wait-Until { $script:status = & $cli status --json 2>$null; $LASTEXITCODE -eq 0 } 60 'installed CLI reaches the installed app over the pipe' | Out-Null
Expect ((Run-Value) -eq ('"' + $app + '" --background')) "Run value now starts the installed app (got $(Run-Value))"
Expect (-not (Test-Path $oldDir)) '0.2.1 program folder removed'
Expect (-not (Test-Path $oldLink)) '0.2.1 Start menu shortcut removed'
$settings = Get-Content -Raw -LiteralPath (Join-Path $data 'settings.json') | ConvertFrom-Json
Expect ($settings.Theme -eq 'Dark' -and $settings.RetentionDays -eq 365 -and $settings.Integrations) 'settings keep their 0.2.1 values'
Stop-Pulse $app
$db = Join-Path $data 'history.db'
$version = [int](Python-Sql $db 'PRAGMA user_version')[0]
Expect ($version -eq $ExpectSchema) "history.db at schema $ExpectSchema after the first start (user_version $version)"
if ($ExpectSchema -ge 4) {
# The seeded readings end at 2026-11-28T00:00:00Z; later rows were written by the running app.
$rolled = Python-Sql $db 'SELECT (SELECT COUNT(*) FROM readings_minute), (SELECT COUNT(*) FROM readings_hour), (SELECT SUM(observed) FROM readings_hour WHERE at <= 1795824000000), (SELECT SUM(observed) FROM app_hours)'
Expect ([int]$rolled[0] -gt 0 -and [int]$rolled[1] -gt 0) "readings rolled up into minute ($($rolled[0])) and hour ($($rolled[1])) tables"
Expect ([math]::Abs([double]$rolled[2] - $seedSeconds) -lt 1) "hour roll-ups keep every observed second ($($rolled[2]) of $seedSeconds)"
Expect ([double]$rolled[3] -ge $seedAppSeconds) "per-app hours kept ($($rolled[3]) of $seedAppSeconds s)"
$raw = [int](Python-Sql $db 'SELECT COUNT(*) FROM readings')[0]
Expect ($raw -lt $seedReadings) "raw readings older than 24 hours pruned ($raw of $seedReadings left)"
}
Copy-Item -LiteralPath $db -Destination (Join-Path $Out 'history-after-upgrade.db')

# ---- 4. smoke and performance against the installed app ----
# The smoke script uses System.Drawing for screenshots, which needs Windows PowerShell.
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot '..\app\Smoke-App.ps1') -App $app -Cli $cli -Out (Join-Path $Out 'smoke') -Seconds $Seconds
Expect ($LASTEXITCODE -eq 0) 'smoke test against the installed app' 
Note 'smoke and performance test passed against the installed app (see smoke/summary.md)'

# ---- 5. reinstall over itself (the path an update takes) ----
$beforeReinstall = Hash $db
$p = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
Expect ($p.ExitCode -eq 0) 'NSIS setup over an existing install exits 0'
Expect ((Test-Path $app) -and (Hash $db) -eq $beforeReinstall) 'reinstall keeps the app and leaves history untouched'

# ---- 6. uninstall (per-user) ----
$p = Start-Process -FilePath (Join-Path $dir 'uninstall.exe') -ArgumentList '/S' -Wait -PassThru
Expect ($p.ExitCode -eq 0) 'NSIS uninstall /S exits 0'
Wait-Until { -not (Test-Path $app) } 60 'program files removed' | Out-Null
Expect (-not (Test-Path $link)) 'Start menu shortcut removed'
Expect ($null -eq (Run-Value)) 'sign-in Run value removed'
Expect ($null -eq (Get-ItemProperty -LiteralPath $uninstallKey -ErrorAction SilentlyContinue)) 'uninstall entry removed'
Expect (-not (Test-Path 'HKCU:\Software\Pulse\Pulse')) 'remembered per-user install folder removed (a later MSI defaults to Program Files)'
Expect ((Test-Path (Join-Path $data 'settings.json')) -and (Test-Path $db)) 'data root kept (settings and history)'

# ---- 7. per-machine MSI ----
$log = Join-Path $Out 'msi-install.log'
$p = Start-Process -FilePath msiexec.exe -ArgumentList @('/i', "`"$Msi`"", '/qn', 'ALLUSERS=1', '/l*v', "`"$log`"") -Wait -PassThru
Expect ($p.ExitCode -eq 0) "msiexec /i /qn ALLUSERS=1 exits 0 (got $($p.ExitCode))"
$machineDir = (Get-ItemProperty -LiteralPath 'HKLM:\Software\Pulse' -Name InstallDir -ErrorAction SilentlyContinue).InstallDir
Expect ($null -ne $machineDir) 'HKLM\Software\Pulse\InstallDir recorded'
$machineApp = Join-Path $machineDir 'pulse-app.exe'
Expect ((Test-Path $machineApp) -and (Test-Path (Join-Path $machineDir 'pulse.exe'))) "app and CLI installed in $machineDir"
Expect ($machineDir.StartsWith($env:ProgramFiles, [StringComparison]::OrdinalIgnoreCase)) 'per-machine install is under Program Files'
# The MSI puts the shortcut in a "Pulse" folder; the app looks for it in both places (toast.rs).
$commonPrograms = [Environment]::GetFolderPath('CommonPrograms')
$commonLink = @((Join-Path $commonPrograms 'Pulse.lnk'), (Join-Path $commonPrograms 'Pulse\Pulse.lnk')) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $commonLink) { $commonLink = Join-Path $commonPrograms 'Pulse\Pulse.lnk' }
Expect (Test-Path $commonLink) "common Start menu shortcut created ($commonLink)"
Expect ((Shortcut-Target $commonLink) -ieq $machineApp) 'common shortcut targets the per-machine app'
Start-Process -FilePath $machineApp -ArgumentList '--background' | Out-Null
Wait-Until { & (Join-Path $machineDir 'pulse.exe') status --json 2>$null | Out-Null; $LASTEXITCODE -eq 0 } 60 'per-machine app answers its CLI' | Out-Null
Stop-Pulse $machineApp
# Simulate the person turning on sign-in start in the per-machine app.
New-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name PulseWindows -Value ('"' + $machineApp + '" --background') -PropertyType String -Force | Out-Null
$log = Join-Path $Out 'msi-uninstall.log'
$p = Start-Process -FilePath msiexec.exe -ArgumentList @('/x', "`"$Msi`"", '/qn', '/l*v', "`"$log`"") -Wait -PassThru
Expect ($p.ExitCode -eq 0) "msiexec /x /qn exits 0 (got $($p.ExitCode))"
Expect (-not (Test-Path $machineApp)) 'per-machine program files removed'
Expect ($null -eq (Get-ItemProperty -LiteralPath 'HKLM:\Software\Pulse' -Name InstallDir -ErrorAction SilentlyContinue)) 'HKLM InstallDir removed'
Expect (-not (Test-Path $commonLink)) 'common Start menu shortcut removed'
Expect ($null -eq (Run-Value)) 'sign-in Run value of this user removed by the MSI uninstall'
Expect ((Test-Path (Join-Path $data 'settings.json')) -and (Test-Path $db)) 'data root kept after the MSI uninstall'

$summary.Insert(0, "## Installer test`n")
$summary | Set-Content -LiteralPath (Join-Path $Out 'summary.md')
Write-Host 'All installer checks passed.'
