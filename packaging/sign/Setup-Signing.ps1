# Prepares signing on a CI runner when secrets exist; called only then. Exports PULSE_SIGNING_MODE (and the dlib or
# certificate path) for later steps through GITHUB_ENV. Azure Trusted Signing is used when both kinds are configured.
# The certificate is written to the runner's temp folder, which is discarded with the runner, never into the repository.
$ErrorActionPreference = 'Stop'
if ($env:HAS_AZURE_SIGNING -eq 'true') {
    $dir = Join-Path $env:RUNNER_TEMP 'trusted-signing'
    nuget install Microsoft.Trusted.Signing.Client -Version 1.0.95 -OutputDirectory $dir -NonInteractive | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Could not install the Trusted Signing client' }
    $dlib = Get-ChildItem -LiteralPath $dir -Recurse -Filter Azure.CodeSigning.Dlib.dll | Where-Object { $_.DirectoryName -match '\\x64$' } | Select-Object -First 1
    if (-not $dlib) { throw 'Azure.CodeSigning.Dlib.dll not found in the Trusted Signing client package' }
    "PULSE_SIGNING_MODE=azure" | Add-Content -LiteralPath $env:GITHUB_ENV
    "PULSE_SIGNING_DLIB=$($dlib.FullName)" | Add-Content -LiteralPath $env:GITHUB_ENV
    Write-Host 'Signing with Azure Trusted Signing'
} elseif ($env:HAS_PFX_SIGNING -eq 'true') {
    $pfx = Join-Path $env:RUNNER_TEMP 'pulse-signing.pfx'
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE))
    "PULSE_SIGNING_MODE=pfx" | Add-Content -LiteralPath $env:GITHUB_ENV
    "PULSE_SIGNING_PFX=$pfx" | Add-Content -LiteralPath $env:GITHUB_ENV
    Write-Host 'Signing with the code-signing certificate from WINDOWS_CERTIFICATE'
}
