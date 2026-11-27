# Starts the title on an NVIDIA GeForce RTX 4080 SUPER PC (Ryzen 7 9800X3D, 32 GB) through
# scripts\play.ps1, with the log and the frame times kept for scripts\measure-4080s.ps1.
#   scripts\play-4080s.ps1 [-Exe <your copy's executable>] [-Console series-s] [-Safe] [-Label <name>]
# -Exe          the title's executable (default: the game_dir of victory.toml + game_scarlett_master.exe)
# -Console      series-x (default) or series-s
# -Safe         as play.ps1 -Safe (the newer, faster ways left out)
# -Label        a name for this run's files (default: profile and mode), e.g. -Label base-x
# -Snapshot     only copy each title's saves and storage from the data folder to the snapshot, then stop
#               (do it once, after the title's first screens, so runs start from the same place)
# -Restore      put the snapshot back before the run (what is there now is replaced)
# -More, -Build, -RayTracing, -Fsr4K: as play.ps1
# The files go to <the parent of data_dir>\logs: <stamp>-<label>.txt (the log), <stamp>-<label>-frames.csv
# (VICTORY_FRAME_TIMES) and a copy of the log as latest.txt. Nothing of it goes into the repository.
# Settings this script adds (on top of play.ps1's):
#   VICTORY_D3D12_ADAPTER=NVIDIA  the GeForce, never the Radeon inside the Ryzen; the log's "host D3D12 adapter"
#                                 and "host wave lanes" lines then name the card, its vendor ID, VRAM and waves
#   VICTORY_FRAME_TIMES=<file>    every frame's time, for medians and p95/p99 (crates/victory-gpu/src/frame.rs)
#   VICTORY_TIMER_LOG=1           the frame pacing line every 5 s
# and, without -Safe, the ways measured on this PC (reports/NVIDIA-phase2.md, NVIDIA-phase3.md; Series S,
# the prologue's first playable place: 199 ms a frame -> 64 ms, private memory 28.6 -> 27.4 GB):
#   VICTORY_PRELUDE_SHARED=1      a host list's prelude on the list's own allocator (-1.35 GB)
#   VICTORY_EXACT_APART=1         buffer views' own copies made outside their lock
#   VICTORY_EXACT_REUSE=1         and on the buffers of let-go ones
# -Baseline leaves those three out too, for the baseline (reports/NVIDIA-phase0.md).
# Run it from a normal window, not as administrator.
param(
    [string]$Exe,
    [ValidateSet('series-x', 'series-s')][string]$Console = 'series-x',
    [switch]$Safe,
    [switch]$Baseline,
    [string]$Label,
    [switch]$Snapshot,
    [switch]$Restore,
    [switch]$RayTracing,
    [ValidateSet('quality', 'balanced', 'performance')][string]$Fsr4K,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{}
)
$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '..'

# The paths of victory.toml (or of the environment), read as play.ps1's victory.exe reads them.
function Get-TomlPath([string]$key) {
    $toml = Join-Path $root 'victory.toml'
    if (-not (Test-Path $toml)) { return $null }
    $line = Get-Content $toml | Where-Object { $_ -match "^\s*$key\s*=\s*['""](.+)['""]" } | Select-Object -First 1
    if ($line -and $line -match "^\s*$key\s*=\s*['""](.+)['""]") { return $Matches[1] }
    return $null
}
$dataDir = if ($env:VICTORY_DATA_DIR) { $env:VICTORY_DATA_DIR } else { Get-TomlPath 'data_dir' }
$gameDir = if ($env:VICTORY_GAME_DIR) { $env:VICTORY_GAME_DIR } else { Get-TomlPath 'game_dir' }
if (-not $dataDir) { Write-Host 'No data_dir in victory.toml or VICTORY_DATA_DIR.'; exit 1 }
$base = Split-Path $dataDir -Parent
$logs = Join-Path $base 'logs'
$snapshotDir = Join-Path $base 'snapshot'
$kept = 'saves', 'storage'

if ($Snapshot) {
    if (Test-Path $snapshotDir) { Remove-Item -Recurse -Force $snapshotDir -Confirm:$false }
    $titles = Get-ChildItem $dataDir -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'saves') }
    if (-not $titles) { Write-Host "Nothing to keep: no title folder with saves in $dataDir."; exit 1 }
    foreach ($title in $titles) {
        foreach ($part in $kept) {
            $from = Join-Path $title.FullName $part
            if (Test-Path $from) {
                $to = Join-Path $snapshotDir $title.Name
                New-Item -ItemType Directory -Force $to | Out-Null
                Copy-Item -Recurse $from $to
            }
        }
    }
    Write-Host "Snapshot of $($titles.Name -join ', ') kept in $snapshotDir."
    exit 0
}
if ($Restore) {
    if (-not (Test-Path $snapshotDir)) { Write-Host "No snapshot in $snapshotDir (make one with -Snapshot)."; exit 1 }
    foreach ($title in Get-ChildItem $snapshotDir -Directory) {
        foreach ($part in $kept) {
            $from = Join-Path $title.FullName $part
            $to = Join-Path (Join-Path $dataDir $title.Name) $part
            if (-not (Test-Path $from)) { continue }
            if (Test-Path $to) { Remove-Item -Recurse -Force $to -Confirm:$false }
            Copy-Item -Recurse $from (Split-Path $to -Parent)
        }
    }
    Write-Host "Snapshot put back into $dataDir."
}

if (-not $Exe) {
    if (-not $gameDir) { Write-Host 'No -Exe and no game_dir in victory.toml.'; exit 1 }
    $Exe = Join-Path $gameDir 'game_scarlett_master.exe'
}
if (-not $Label) { $Label = "$Console-$(if ($Safe) { 'safe' } else { 'fast' })" }
New-Item -ItemType Directory -Force $logs | Out-Null
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$log = Join-Path $logs "$stamp-$Label.txt"
$frames = Join-Path $logs "$stamp-$Label-frames.csv"

$settings = @{ VICTORY_D3D12_ADAPTER = 'NVIDIA'; VICTORY_FRAME_TIMES = $frames; VICTORY_TIMER_LOG = '1' }
if (-not $Safe -and -not $Baseline) {
    $settings.VICTORY_PRELUDE_SHARED = '1'; $settings.VICTORY_EXACT_APART = '1'; $settings.VICTORY_EXACT_REUSE = '1'
}
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }
$play = @{ Exe = $Exe; Console = $Console; Build = $Build; More = $settings }
if ($Safe) { $play.Safe = $true }
if ($RayTracing) { $play.RayTracing = $true }
if ($Fsr4K) { $play.Fsr4K = $Fsr4K }

Write-Host "Log: $log"
$writer = [IO.StreamWriter]::new($log, $false, [Text.UTF8Encoding]::new($false))
$writer.AutoFlush = $true
$writer.WriteLine("play-4080s: label $Label, console $Console, safe $([bool]$Safe), build $Build, started $(Get-Date -Format o)")
$writer.WriteLine("play-4080s: settings added $(($settings.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' ')")
$ErrorActionPreference = 'Continue'   # the title's stderr lines are records here, not failures
try {
    & (Join-Path $PSScriptRoot 'play.ps1') @play 2>&1 | ForEach-Object {
        $line = "$_"
        $writer.WriteLine($line)
        Write-Host $line
    }
} finally {
    $writer.WriteLine("play-4080s: ended $(Get-Date -Format o)")
    $writer.Close()
    Copy-Item $log (Join-Path $logs 'latest.txt') -Force
    Write-Host "Log: $log (copied to $(Join-Path $logs 'latest.txt')); frame times: $frames"
}
