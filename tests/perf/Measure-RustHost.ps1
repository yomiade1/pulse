# Performance budget for the Rust host while hidden: integrations off (no pipe), default 2-second sampling,
# history recording. Measures machine-normalised CPU and private memory over a fixed window.
# Target: under 0.5% machine CPU and under 40 MB private memory. Numbers are reported whatever they are;
# the script fails only when -Enforce is given and a target is missed.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$HostExe,
    [int]$WarmupSeconds = 15,
    [int]$WindowSeconds = 60,
    [switch]$Enforce
)
$ErrorActionPreference = 'Stop'
$data = Join-Path ([IO.Path]::GetTempPath()) ("pulse-perf-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $data | Out-Null
'{"Integrations":false,"IntervalSeconds":2}' | Set-Content -LiteralPath (Join-Path $data 'settings.json') -Encoding ascii -NoNewline
$env:PULSE_DATA_DIR = $data
$start = New-Object System.Diagnostics.ProcessStartInfo $HostExe
$start.UseShellExecute = $false
$start.RedirectStandardInput = $true
$start.Arguments = '--stdin-lifetime'
$process = [System.Diagnostics.Process]::Start($start)
try {
    Start-Sleep -Seconds $WarmupSeconds
    $process.Refresh()
    if ($process.HasExited) { throw "pulse-host exited during warm-up with code $($process.ExitCode)" }
    $cpu0 = $process.TotalProcessorTime.TotalSeconds
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $peakPrivate = 0
    $samples = @()
    for ($i = 0; $i -lt $WindowSeconds; $i++) {
        Start-Sleep -Seconds 1
        $process.Refresh()
        $samples += $process.PrivateMemorySize64
        if ($process.PrivateMemorySize64 -gt $peakPrivate) { $peakPrivate = $process.PrivateMemorySize64 }
    }
    $process.Refresh()
    $elapsed = $clock.Elapsed.TotalSeconds
    $cpu = $process.TotalProcessorTime.TotalSeconds - $cpu0
    $cores = [Environment]::ProcessorCount
    $machineCpu = 100.0 * $cpu / $elapsed / $cores
    $privateMb = $process.PrivateMemorySize64 / 1MB
    $peakMb = $peakPrivate / 1MB
    $workingMb = $process.WorkingSet64 / 1MB
    $result = [ordered]@{
        windowSeconds = [math]::Round($elapsed, 1)
        logicalProcessors = $cores
        cpuSeconds = [math]::Round($cpu, 3)
        machineCpuPercent = [math]::Round($machineCpu, 3)
        privateMB = [math]::Round($privateMb, 1)
        peakPrivateMB = [math]::Round($peakMb, 1)
        workingSetMB = [math]::Round($workingMb, 1)
        cpuTargetPercent = 0.5
        memoryTargetMB = 40
        cpuWithinTarget = ($machineCpu -lt 0.5)
        memoryWithinTarget = ($peakMb -lt 40)
    }
    $json = $result | ConvertTo-Json
    Write-Output $json
    $json | Set-Content -LiteralPath 'perf-report.json' -Encoding utf8
    if ($env:GITHUB_STEP_SUMMARY) {
        @(
            '## Rust host performance (hidden, integrations off, 2 s sampling)',
            '',
            '| Measure | Value | Target |',
            '|---|---|---|',
            "| Machine CPU over $([math]::Round($elapsed))s | $([math]::Round($machineCpu, 3))% ($([math]::Round($cpu, 2)) CPU-s on $cores logical processors) | < 0.5% |",
            "| Private memory (end / peak) | $([math]::Round($privateMb, 1)) MB / $([math]::Round($peakMb, 1)) MB | < 40 MB |",
            "| Working set (end) | $([math]::Round($workingMb, 1)) MB | (informational) |"
        ) -join "`n" | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY
    }
    if (-not $result.cpuWithinTarget) { Write-Output "::warning::Rust host CPU $([math]::Round($machineCpu, 3))% is over the 0.5% target" }
    if (-not $result.memoryWithinTarget) { Write-Output "::warning::Rust host private memory $([math]::Round($peakMb, 1)) MB is over the 40 MB target" }
    if ($Enforce -and -not ($result.cpuWithinTarget -and $result.memoryWithinTarget)) { throw 'Performance budget missed' }
}
finally {
    if (-not $process.HasExited) {
        $process.StandardInput.Close()
        if (-not $process.WaitForExit(5000)) { $process.Kill() }
    }
    Remove-Item -LiteralPath $data -Recurse -Force -ErrorAction SilentlyContinue
}
