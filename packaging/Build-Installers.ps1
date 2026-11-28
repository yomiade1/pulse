# Builds the Pulse installers for one target: the per-user NSIS setup (default) and the per-machine MSI.
#
#   ./packaging/Build-Installers.ps1 -Target x86_64-pc-windows-msvc -Out artifacts/installers
#
# Signing happens only when PULSE_SIGNING_MODE is set (see packaging/sign/Sign-File.ps1); otherwise the artifacts are
# unsigned. Updater artifacts (.sig files for latest.json) are produced only when TAURI_SIGNING_PRIVATE_KEY is set;
# PULSE_UPDATER_PUBKEY, when set, replaces the public key embedded in the app (plugins.updater.pubkey).
#
# Output: Pulse_<version>_<arch>-setup.exe, Pulse_<version>_<arch>_en-US.msi, the matching .sig files when made,
# pulse.exe (the CLI, also inside both installers) and SHA256SUMS.txt.
param(
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$Out = 'artifacts/installers',
    [switch]$SkipFrontend
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$app = Join-Path $repo 'crates/pulse-app'
$sign = Join-Path $PSScriptRoot 'sign/Sign-File.ps1'

if (-not $SkipFrontend) {
    Push-Location (Join-Path $app 'ui')
    npm ci; if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' }
    npm run build; if ($LASTEXITCODE -ne 0) { throw 'frontend build failed' }
    Pop-Location
}

# The CLI ships inside both installers next to pulse-app.exe (Tauri sidecar naming: <name>-<target>.exe).
cargo build --release --locked --target $Target -p pulse-cli
if ($LASTEXITCODE -ne 0) { throw 'CLI build failed' }
$cli = Join-Path $repo "target/$Target/release/pulse.exe"
& $sign $cli
New-Item -ItemType Directory -Force -Path (Join-Path $app 'binaries') | Out-Null
Copy-Item -LiteralPath $cli -Destination (Join-Path $app "binaries/pulse-$Target.exe") -Force

# One configuration overlay: the sidecar, plus signing and updater settings when configured.
$overlay = Get-Content -Raw (Join-Path $PSScriptRoot 'tauri.installer.json') | ConvertFrom-Json -AsHashtable
$windows = @{}
if ($env:PULSE_SIGNING_MODE) {
    $windows.signCommand = "pwsh -NoProfile -ExecutionPolicy Bypass -File `"$sign`" %1"
}
if ($windows.Count) { $overlay.bundle.windows = $windows }
if ($env:TAURI_SIGNING_PRIVATE_KEY) { $overlay.bundle.createUpdaterArtifacts = $true }
if ($env:PULSE_UPDATER_PUBKEY) { $overlay.plugins = @{ updater = @{ pubkey = $env:PULSE_UPDATER_PUBKEY } } }
$overlayPath = Join-Path ([IO.Path]::GetTempPath()) "pulse-tauri-overlay-$PID.json"
$overlay | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $overlayPath -Encoding utf8

Push-Location $app
& (Join-Path $app 'ui/node_modules/.bin/tauri.cmd') build --ci --target $Target --config $overlayPath
$code = $LASTEXITCODE
Pop-Location
Remove-Item -LiteralPath $overlayPath -ErrorAction SilentlyContinue
if ($code -ne 0) { throw 'tauri build failed' }

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$bundle = Join-Path $repo "target/$Target/release/bundle"
$files = @(Get-ChildItem -LiteralPath (Join-Path $bundle 'nsis') -File) + @(Get-ChildItem -LiteralPath (Join-Path $bundle 'msi') -File)
foreach ($f in $files) { Copy-Item -LiteralPath $f.FullName -Destination $Out -Force }
Copy-Item -LiteralPath $cli -Destination (Join-Path $Out 'pulse.exe') -Force
$sums = Get-ChildItem -LiteralPath $Out -File | Where-Object { $_.Name -ne 'SHA256SUMS.txt' } | Sort-Object Name | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant(), $_.Name
}
$sums | Set-Content -LiteralPath (Join-Path $Out 'SHA256SUMS.txt') -Encoding ascii
Get-ChildItem -LiteralPath $Out | Format-Table Name, Length | Out-String | Write-Host
