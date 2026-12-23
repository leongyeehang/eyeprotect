<#
Measures what an already running app uses while it waits.
Memory is the median over all samples, summed across every process with a given name.
CPU is the share of the whole computer (all logical processors).

Example: .\measure-footprint.ps1 -ProcessName eyeprotect
#>
param(
    [Parameter(Mandatory)][string[]]$ProcessName,
    [double]$SettleMinutes = 5,
    [double]$Minutes = 10
)
$ErrorActionPreference = 'Stop'

function Get-Sample {
    $found = @(Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Sort-Object Id)
    if ($found.Count -eq 0) { throw "No running process is named: $($ProcessName -join ', ')" }
    [pscustomobject]@{
        Ids        = $found.Id -join ','
        Count      = $found.Count
        Private    = ($found | Measure-Object PrivateMemorySize64 -Sum).Sum
        WorkingSet = ($found | Measure-Object WorkingSet64 -Sum).Sum
        CpuSeconds = ($found | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
    }
}

function Get-Median([double[]]$Values) {
    $sorted = @($Values | Sort-Object)
    $middle = [math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$middle] } else { ($sorted[$middle - 1] + $sorted[$middle]) / 2 }
}

$null = Get-Sample
Start-Sleep -Seconds ($SettleMinutes * 60)

$first = Get-Sample
$samples = @($first)
$clock = [System.Diagnostics.Stopwatch]::StartNew()
while ($clock.Elapsed.TotalMinutes -lt $Minutes) {
    Start-Sleep -Seconds 10
    $sample = Get-Sample
    if ($sample.Ids -ne $first.Ids) {
        throw "Processes changed during the measurement ($($first.Ids) became $($sample.Ids)). Run it again."
    }
    $samples += $sample
}
$cpu = ($samples[-1].CpuSeconds - $first.CpuSeconds) / $clock.Elapsed.TotalSeconds / [Environment]::ProcessorCount * 100

[pscustomobject]@{
    ProcessName  = $ProcessName -join ', '
    PrivateMB    = [math]::Round((Get-Median $samples.Private) / 1MB, 2)
    WorkingSetMB = [math]::Round((Get-Median $samples.WorkingSet) / 1MB, 2)
    CpuPercent   = [math]::Round($cpu, 4)
    ProcessCount = $first.Count
}
