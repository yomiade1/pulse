# Signs one file with signtool. Used by the installer build as Tauri's bundle.windows.signCommand (for the app,
# sidecar and installers) and directly for the CLI. Does nothing unless PULSE_SIGNING_MODE is set, which the
# workflows do only when the signing secrets exist (see docs/RELEASE.md):
#
#   azure : Azure Trusted Signing. AZURE_TENANT_ID, AZURE_CLIENT_ID, AZURE_CLIENT_SECRET (service principal with the
#           "Trusted Signing Certificate Profile Signer" role), AZURE_SIGNING_ENDPOINT (for example
#           https://eus.codesigning.azure.net), AZURE_SIGNING_ACCOUNT, AZURE_SIGNING_PROFILE, and PULSE_SIGNING_DLIB
#           (path to Azure.CodeSigning.Dlib.dll from the Microsoft.Trusted.Signing.Client package).
#   pfx   : a code-signing certificate file. PULSE_SIGNING_PFX (path to the .pfx the workflow decoded from the
#           WINDOWS_CERTIFICATE secret into the runner's temp folder) and WINDOWS_CERTIFICATE_PASSWORD.
#
# No key material is ever written inside the repository.
param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
$mode = $env:PULSE_SIGNING_MODE
if (-not $mode) { Write-Host "Not signing $Path (no signing configured)"; exit 0 }

function Find-SignTool {
    if ($env:PULSE_SIGNTOOL -and (Test-Path -LiteralPath $env:PULSE_SIGNTOOL)) { return $env:PULSE_SIGNTOOL }
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $found = Get-ChildItem -LiteralPath $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
        Where-Object { $_.DirectoryName -match '\\x64$' } | Sort-Object FullName -Descending | Select-Object -First 1
    if (-not $found) { throw 'signtool.exe was not found in the Windows SDK.' }
    $found.FullName
}

$signtool = Find-SignTool
$file = (Resolve-Path -LiteralPath $Path).Path
switch ($mode) {
    'azure' {
        foreach ($v in 'AZURE_TENANT_ID', 'AZURE_CLIENT_ID', 'AZURE_CLIENT_SECRET', 'AZURE_SIGNING_ENDPOINT', 'AZURE_SIGNING_ACCOUNT', 'AZURE_SIGNING_PROFILE', 'PULSE_SIGNING_DLIB') {
            if (-not [Environment]::GetEnvironmentVariable($v)) { throw "$v is not set" }
        }
        $metadata = Join-Path ([IO.Path]::GetTempPath()) 'pulse-signing-metadata.json'
        @{ Endpoint = $env:AZURE_SIGNING_ENDPOINT; CodeSigningAccountName = $env:AZURE_SIGNING_ACCOUNT; CertificateProfileName = $env:AZURE_SIGNING_PROFILE } |
            ConvertTo-Json | Set-Content -LiteralPath $metadata -Encoding utf8
        & $signtool sign /v /fd SHA256 /tr 'http://timestamp.acs.microsoft.com' /td SHA256 /dlib $env:PULSE_SIGNING_DLIB /dmdf $metadata $file
    }
    'pfx' {
        if (-not $env:PULSE_SIGNING_PFX -or -not (Test-Path -LiteralPath $env:PULSE_SIGNING_PFX)) { throw 'PULSE_SIGNING_PFX does not point at a certificate file' }
        & $signtool sign /v /fd SHA256 /f $env:PULSE_SIGNING_PFX /p $env:WINDOWS_CERTIFICATE_PASSWORD /tr 'http://timestamp.digicert.com' /td SHA256 $file
    }
    default { throw "Unknown PULSE_SIGNING_MODE '$mode' (expected azure or pfx)" }
}
if ($LASTEXITCODE -ne 0) { throw "signtool failed for $file" }
& $signtool verify /pa $file | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Signature verification failed for $file" }
Write-Host "Signed $file"
