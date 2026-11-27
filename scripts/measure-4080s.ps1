# Reads a run of scripts\play-4080s.ps1 and prints what each measurement in reports/NVIDIA-*.md is made of.
#   scripts\measure-4080s.ps1 [-Log <log>] [-Skip <s>] [-Seconds <s>]
# -Log      the run's log (default: latest.txt in the logs folder next to data_dir)
# -Frames   its frame times (default: the VICTORY_FRAME_TIMES file the log names)
# -Skip     seconds of frames left out at the start (loading, the first pipelines), counted in frame time
# -Seconds  seconds of frames looked at after -Skip (default: all the rest)
# Frame times: median, p95, p99 and the longest, of the times between frame beginnings.
# Memory: the largest and the last "memory: ... MB private" line; video memory: the largest use of the card's
# own memory and of the PC's memory shared with it ("video memory as the system counts it" lines).
param(
    [string]$Log,
    [string]$Frames,
    [double]$Skip = 0,
    [double]$Seconds = 0
)
$ErrorActionPreference = 'Stop'
if (-not $Log) {
    $toml = Join-Path $PSScriptRoot '..\victory.toml'
    $dataDir = $env:VICTORY_DATA_DIR
    if (-not $dataDir -and (Test-Path $toml)) {
        $line = Get-Content $toml | Where-Object { $_ -match "^\s*data_dir\s*=\s*['""](.+)['""]" } | Select-Object -First 1
        if ($line -match "^\s*data_dir\s*=\s*['""](.+)['""]") { $dataDir = $Matches[1] }
    }
    if (-not $dataDir) { Write-Host 'No -Log, and no data_dir to find latest.txt by.'; exit 1 }
    $Log = Join-Path (Join-Path (Split-Path $dataDir -Parent) 'logs') 'latest.txt'
}
if (-not (Test-Path $Log)) { Write-Host "No $Log."; exit 1 }
# (The log's colours, ANSI escapes, go: the patterns below read plain text.)
$ansi = "$([char]27)\[[0-9;]*m"   # (Windows PowerShell 5.1 has no `e)
$text = Get-Content $Log -Encoding UTF8 | ForEach-Object { $_ -replace $ansi, '' }
if (-not $Frames) {
    $named = $text | Where-Object { $_ -match 'VICTORY_FRAME_TIMES=(\S+-frames\.csv)' } | Select-Object -First 1
    if ($named -match 'VICTORY_FRAME_TIMES=(\S+-frames\.csv)') { $Frames = $Matches[1] }
}

function Get-Percentile([double[]]$sorted, [double]$p) {
    if ($sorted.Count -eq 0) { return [double]::NaN }
    $rank = [math]::Ceiling($p / 100 * $sorted.Count) - 1
    return $sorted[[math]::Max(0, [math]::Min($sorted.Count - 1, $rank))]
}
function Get-Numbers([string[]]$lines, [string]$pattern) {
    foreach ($l in $lines) { if ($l -match $pattern) { [double]$Matches[1] } }
}

"log: $Log"
$adapter = $text | Where-Object { $_ -match 'host D3D12 adapter' } | Select-Object -Last 1
$waves = $text | Where-Object { $_ -match 'host wave lanes' } | Select-Object -Last 1
"adapter: $(if ($adapter) { ($adapter -replace '^.*?(adapter=)', '$1') } else { 'not in the log' })"
"waves:   $(if ($waves) { ($waves -replace '^.*?(min=)', '$1') } else { 'not in the log' })"

if ($Frames -and (Test-Path $Frames)) {
    $all = foreach ($row in Get-Content $Frames) {
        $parts = $row.Split(',')
        if ($parts.Count -eq 2) { [double]::Parse($parts[1], [Globalization.CultureInfo]::InvariantCulture) }
    }
    $elapsed = 0.0
    $kept = foreach ($ms in $all) {
        $elapsed += $ms / 1000
        if ($elapsed -lt $Skip) { continue }
        if ($Seconds -gt 0 -and $elapsed -gt $Skip + $Seconds) { break }
        $ms
    }
    $sorted = [double[]]@($kept | Sort-Object)
    if ($sorted.Count -gt 0) {
        $f = '{0:N1}'
        "frames:  $($sorted.Count) of $(@($all).Count) (skip $Skip s, then $(if ($Seconds -gt 0) { "$Seconds s" } else { 'the rest' }))"
        "frame ms: median $($f -f (Get-Percentile $sorted 50)), p95 $($f -f (Get-Percentile $sorted 95)), p99 $($f -f (Get-Percentile $sorted 99)), longest $($f -f $sorted[-1]), mean $($f -f ($sorted | Measure-Object -Average).Average)"
        "         ($('{0:N1}' -f (1000 / (Get-Percentile $sorted 50))) fps at the median; frames over 50 ms: $(@($sorted | Where-Object { $_ -gt 50 }).Count), over 100 ms: $(@($sorted | Where-Object { $_ -gt 100 }).Count))"
    } else {
        'frames:  none in that window'
    }
} else {
    "frames:  no frame times ($(if ($Frames) { "no $Frames" } else { 'the log names no VICTORY_FRAME_TIMES file' }))"
}

$private = @(Get-Numbers $text 'memory: (\d+) MB private')
if ($private.Count) {
    "private: largest $('{0:N0}' -f ($private | Measure-Object -Maximum).Maximum) MB, last $('{0:N0}' -f $private[-1]) MB ($($private.Count) memory lines)"
} else { 'private: no memory line' }
$own = @(Get-Numbers $text "the card's own: budget \d+ MB, in use (\d+) MB")
$shared = @(Get-Numbers $text "shared with the card: budget \d+ MB, in use (\d+) MB")
$budget = @(Get-Numbers $text "the card's own: budget (\d+) MB")
if ($own.Count) {
    "VRAM:    largest use $('{0:N0}' -f ($own | Measure-Object -Maximum).Maximum) MB of the card's own (budget at least $('{0:N0}' -f ($budget | Measure-Object -Minimum).Minimum) MB), $('{0:N0}' -f ($shared | Measure-Object -Maximum).Maximum) MB of shared"
} else { 'VRAM:    no video memory line' }

# The layer's own frame line: "<fps> fps, <ms> ms/frame (<prep> preparing: ...; <gpu> on the GPU; ...), ...
# dropped <n> without a host pipeline (<m> being made)": medians over the lines in the log.
$frameLines = @($text | Where-Object { $_ -match 'ms/frame \(' })
if ($frameLines.Count) {
    $median = { param($v) $s = [double[]]@($v | Sort-Object); if ($s.Count) { Get-Percentile $s 50 } else { [double]::NaN } }
    $prep = & $median (Get-Numbers $frameLines '\(([\d.]+) preparing')
    $gpu = & $median (Get-Numbers $frameLines '; ([\d.]+) on the GPU')
    $dropped = & $median (Get-Numbers $frameLines 'dropped (\d+) without a host pipeline')
    $making = & $median (Get-Numbers $frameLines '\((\d+) being made\)')
    "frame line ($($frameLines.Count) lines, medians): preparing $('{0:N1}' -f $prep) ms, on the GPU $('{0:N1}' -f $gpu) ms; draws dropped without a host pipeline $dropped a frame ($making being made)"
}
$counts = [ordered]@{
    'device removed' = 'device removed|DEVICE_REMOVED|0x887A0005'
    'DRED' = 'DRED'
    'host pipelines refused' = 'host pipeline refused'
    'pipeline methods not implemented' = 'pipeline creation method that is not implemented'
    'panics' = 'panicked'
    'WARN lines' = '\bWARN\b'
    'ERROR lines' = '\bERROR\b'
}
foreach ($name in $counts.Keys) { "${name}: $(@($text | Where-Object { $_ -match $counts[$name] }).Count)" }
