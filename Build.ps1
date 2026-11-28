[CmdletBinding()]
param([switch]$Test, [switch]$Publish)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$pulseDotnet = Join-Path $PSScriptRoot '.dotnet\dotnet.exe'
if (-not (Test-Path -LiteralPath $pulseDotnet)) { $pulseDotnet = (Get-Command dotnet -ErrorAction Stop).Source }
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_GENERATE_ASPNET_CERTIFICATE = 'false'
$env:DOTNET_CLI_HOME = Join-Path $PSScriptRoot '.build-profile'
$env:APPDATA = Join-Path $PSScriptRoot '.build-profile'
$env:NUGET_PACKAGES = Join-Path $PSScriptRoot '.packages'
$env:DOTNET_ROOT = Split-Path -Parent $pulseDotnet
function Invoke-PulseDotnet([string[]]$CommandArgs) {
    & $pulseDotnet @CommandArgs
    if ($LASTEXITCODE -ne 0) { throw "dotnet failed with exit code $LASTEXITCODE" }
}
Invoke-PulseDotnet @('restore', 'Pulse.slnx', '--configfile', 'NuGet.Config')
Invoke-PulseDotnet @('build', 'Pulse.slnx', '-c', 'Release', '--no-restore')
if ($Test) {
    & '.\tests\Pulse.UnitTests\bin\Release\net10.0-windows\Pulse.UnitTests.exe'
    if ($LASTEXITCODE -ne 0) { throw 'Unit tests failed' }
    & '.\tests\Pulse.Tests\bin\Release\net10.0-windows\Pulse.Tests.exe'
    if ($LASTEXITCODE -ne 0) { throw 'Integration tests failed' }
}
if ($Publish) {
    foreach ($project in @('Pulse.Desktop', 'Pulse.Cli')) {
        Invoke-PulseDotnet @('publish', "src/$project/$project.csproj", '-c', 'Release', '-r', 'win-x64', '--self-contained', 'true', '-o', 'artifacts/Pulse-Windows', '-p:RestoreSources=https://api.nuget.org/v3/index.json')
    }
    Copy-Item -LiteralPath README.md, Install-Pulse.ps1, Uninstall-Pulse.ps1, VALIDATION.md, IMPLEMENTATION-STATUS.md -Destination artifacts/Pulse-Windows -Force
    if (Test-Path -LiteralPath '.dotnet\LICENSE.txt') { Copy-Item -LiteralPath '.dotnet\LICENSE.txt' -Destination 'artifacts/Pulse-Windows/DOTNET-LICENSE.txt' -Force }
    if (Test-Path -LiteralPath '.dotnet\ThirdPartyNotices.txt') { Copy-Item -LiteralPath '.dotnet\ThirdPartyNotices.txt' -Destination 'artifacts/Pulse-Windows/DOTNET-ThirdPartyNotices.txt' -Force }
    Compress-Archive -Path 'artifacts/Pulse-Windows/*' -DestinationPath 'artifacts/Pulse-Windows-x64.zip' -Force
    Get-FileHash -LiteralPath 'artifacts/Pulse-Windows-x64.zip' -Algorithm SHA256 | Format-List
}
