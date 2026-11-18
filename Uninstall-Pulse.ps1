[CmdletBinding()]
param(
    [string]$InstallPath = (Join-Path $env:LOCALAPPDATA 'Programs\PulseWindows'),
    # Also erase settings, history and audit records in %LOCALAPPDATA%\PulseWindows.
    [switch]$RemoveData,
    # Also remove installer backups (<InstallPath>.backup-*).
    [switch]$RemoveBackups,
    [switch]$NoShortcut
)
$ErrorActionPreference = 'Stop'
if ($InstallPath -notmatch '^[A-Za-z]:[\\/]') { throw 'InstallPath must be an absolute local drive directory.' }
$pulseTarget = [IO.Path]::GetFullPath($InstallPath).TrimEnd('\')
$pulseMarker = Join-Path $pulseTarget 'pulse-install.json'
# Only remove a directory this installer created.
if (-not (Test-Path -LiteralPath $pulseMarker) -or (Get-Content -LiteralPath $pulseMarker -Raw | ConvertFrom-Json).AppId -ne 'PulseWindows') { throw "$pulseTarget is not a recognized Pulse installation." }
foreach ($running in @(Get-Process -Name 'Pulse.Desktop','Pulse.Cli' -ErrorAction SilentlyContinue)) {
    if ($running.Path -and $running.Path.StartsWith($pulseTarget + '\', [StringComparison]::OrdinalIgnoreCase)) { throw 'Quit Pulse (tray icon > Quit) and any Pulse CLI/MCP clients before uninstalling.' }
}
$pulseExe = Join-Path $pulseTarget 'Pulse.Desktop.exe'

# Sign-in startup entry: remove only when it launches this installation.
$pulseRun = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$pulseRunValue = (Get-ItemProperty -LiteralPath $pulseRun -Name 'PulseWindows' -ErrorAction SilentlyContinue).PulseWindows
if ($pulseRunValue -and $pulseRunValue.IndexOf($pulseExe, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
    Remove-ItemProperty -LiteralPath $pulseRun -Name 'PulseWindows'
    Write-Output 'Removed sign-in startup entry.'
}

# Start menu shortcut: remove only when it targets this installation.
if (-not $NoShortcut) {
    $pulseLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'Pulse Windows.lnk'
    if (Test-Path -LiteralPath $pulseLink) {
        $linkTarget = $null
        $pulseShell = New-Object -ComObject WScript.Shell
        try {
            $shortcut = $pulseShell.CreateShortcut($pulseLink)
            try { $linkTarget = $shortcut.TargetPath } finally { [Runtime.InteropServices.Marshal]::ReleaseComObject($shortcut) | Out-Null }
        } finally { [Runtime.InteropServices.Marshal]::ReleaseComObject($pulseShell) | Out-Null }
        if ($linkTarget -and [string]::Equals([IO.Path]::GetFullPath($linkTarget), $pulseExe, [StringComparison]::OrdinalIgnoreCase)) {
            Remove-Item -LiteralPath $pulseLink
            Write-Output 'Removed Start menu shortcut.'
        }
    }
}

# PowerShell has already parsed this script, so removing its own directory is safe.
Remove-Item -LiteralPath $pulseTarget -Recurse -Force
Write-Output "Removed $pulseTarget"

if ($RemoveBackups) {
    $pulseParent = Split-Path -Parent $pulseTarget
    foreach ($backup in @(Get-ChildItem -LiteralPath $pulseParent -Directory -Filter ((Split-Path -Leaf $pulseTarget) + '.backup-*') -ErrorAction SilentlyContinue)) {
        if (Test-Path -LiteralPath (Join-Path $backup.FullName 'pulse-install.json')) {
            Remove-Item -LiteralPath $backup.FullName -Recurse -Force
            Write-Output "Removed backup $($backup.FullName)"
        }
    }
} else { Write-Output 'Installer backups (if any) were kept; pass -RemoveBackups to delete them.' }

$pulseData = Join-Path $env:LOCALAPPDATA 'PulseWindows'
if ($RemoveData) {
    if (Test-Path -LiteralPath $pulseData) {
        Remove-Item -LiteralPath $pulseData -Recurse -Force
        Write-Output "Removed settings, history and audit records at $pulseData"
    }
} else { Write-Output "Settings, history and audit records were kept at $pulseData; pass -RemoveData to erase them." }
