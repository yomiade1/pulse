[CmdletBinding()]
param([string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\PulseWindows'), [switch]$NoShortcut)
$ErrorActionPreference = 'Stop'
$pulseSource = if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'Pulse.Desktop.exe')) { $PSScriptRoot } else { Join-Path $PSScriptRoot 'artifacts\legacy-wpf' }
$pulseExe = Join-Path $pulseSource 'Pulse.Desktop.exe'
if (-not (Test-Path -LiteralPath $pulseExe)) { throw 'This installs the legacy WPF desktop: run Build.ps1 -PublishLegacy first. The current app is crates/pulse-app (see README).' }
# The version recorded in the install marker comes from the built executable (Directory.Build.props), not a literal.
$pulseVersion = (Get-Item -LiteralPath $pulseExe).VersionInfo.ProductVersion
if ($Destination -notmatch '^[A-Za-z]:[\\/]') { throw 'Destination must be an absolute local drive directory.' }
$pulseTarget = [IO.Path]::GetFullPath($Destination).TrimEnd('\')
if ($pulseTarget -eq [IO.Path]::GetPathRoot($pulseTarget).TrimEnd('\') -or $pulseTarget -eq [IO.Path]::GetFullPath($pulseSource).TrimEnd('\')) { throw 'Choose a dedicated installation directory, separate from the source.' }
$pulseParent = Split-Path -Parent $pulseTarget
$pulseStage = Join-Path $pulseParent ('PulseWindows.staging-' + [guid]::NewGuid().ToString('N'))
if (-not ([IO.Path]::GetFullPath($pulseStage).StartsWith([IO.Path]::GetFullPath($pulseParent).TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase))) { throw 'Invalid staging path.' }
if (Test-Path -LiteralPath $pulseTarget) {
    $pulseMarker = Join-Path $pulseTarget 'pulse-install.json'
    if (-not (Test-Path -LiteralPath $pulseMarker) -or (Get-Content -LiteralPath $pulseMarker -Raw | ConvertFrom-Json).AppId -ne 'PulseWindows') { throw 'Destination already exists and is not a recognized Pulse installation. Choose an empty directory.' }
}
foreach ($running in @(Get-Process -Name 'Pulse.Desktop','Pulse.Cli' -ErrorAction SilentlyContinue)) {
    if ($running.Path -and ([IO.Path]::GetDirectoryName($running.Path) -eq $pulseTarget)) { throw 'Quit the installed Pulse app and CLI before updating.' }
}
New-Item -ItemType Directory -Path $pulseStage -Force | Out-Null
try {
    foreach ($item in Get-ChildItem -LiteralPath $pulseSource -Force) { Copy-Item -LiteralPath $item.FullName -Destination $pulseStage -Recurse -Force }
    @{ AppId = 'PulseWindows'; Version = $pulseVersion; InstalledAt = [DateTimeOffset]::UtcNow.ToString('O') } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $pulseStage 'pulse-install.json') -Encoding UTF8
} catch {
    Remove-Item -LiteralPath $pulseStage -Recurse -Force -ErrorAction SilentlyContinue
    throw
}
$pulseBackup = $null
if (Test-Path -LiteralPath $pulseTarget) {
    # Both resolved paths are inside the explicitly selected parent directory.
    $pulseBackup = $pulseTarget + '.backup-' + [DateTime]::UtcNow.ToString('yyyyMMddHHmmssfff')
    if (-not ([IO.Path]::GetFullPath($pulseBackup).StartsWith([IO.Path]::GetFullPath($pulseParent).TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase))) { throw 'Invalid backup path.' }
    Move-Item -LiteralPath $pulseTarget -Destination $pulseBackup
    Write-Output "Previous version preserved at $pulseBackup"
}
try {
    Move-Item -LiteralPath $pulseStage -Destination $pulseTarget
} catch {
    # Never leave the user without an installation: restore the previous version.
    if ($pulseBackup -and -not (Test-Path -LiteralPath $pulseTarget)) {
        Move-Item -LiteralPath $pulseBackup -Destination $pulseTarget
        Write-Warning "Install failed; restored the previous version from $pulseBackup"
    }
    Remove-Item -LiteralPath $pulseStage -Recurse -Force -ErrorAction SilentlyContinue
    throw
}
if (-not $NoShortcut) {
    $pulsePrograms = [Environment]::GetFolderPath('Programs')
    $pulseShell = New-Object -ComObject WScript.Shell
    try {
        $pulseShortcut = $pulseShell.CreateShortcut((Join-Path $pulsePrograms 'Pulse Windows.lnk'))
        try { $pulseShortcut.TargetPath = Join-Path $pulseTarget 'Pulse.Desktop.exe'; $pulseShortcut.WorkingDirectory = $pulseTarget; $pulseShortcut.Description = 'Pulse Windows local system monitor'; $pulseShortcut.Save() }
        finally { [Runtime.InteropServices.Marshal]::ReleaseComObject($pulseShortcut) | Out-Null }
    } finally { [Runtime.InteropServices.Marshal]::ReleaseComObject($pulseShell) | Out-Null }
}
$pulseUninstaller = Join-Path $pulseTarget 'Uninstall-Pulse.ps1'
Write-Output "Installed Pulse $pulseVersion at $pulseTarget. No service, elevation or update feed was configured; sign-in startup is an opt-in setting inside the app."
Write-Output "Uninstall with: powershell -File `"$pulseUninstaller`""
