# A measured run without hands (diagnostics builds): scripts\play-4080s.ps1 in a window of its own, the
# title's first screens and the opening film passed by scripted taps of Enter (the stand-in pad's A,
# VICTORY_KEYS: crates/victory-hle/src/modules/gameinput.rs), then the first playable place left still,
# then the title closed. A picture of the screen is kept every -ShotEvery seconds, outside the repository,
# to see where the run was. Then scripts\measure-4080s.ps1 on the last -Measure seconds.
#   scripts\auto-4080s.ps1 -Label <name> [-Console series-s] [-Minutes 8] [-TapUntil 200] [-More @{...}]
# -Minutes   how long the title runs in all
# -TapUntil  Enter is tapped every 2 s from the 4th second to this one (then nothing is pressed)
# -Measure   the seconds at the end that are measured (default 120)
# -ShotEvery seconds between pictures of the screen (0: none); they go to <logs>\shots\<label>\
# The snapshot of saves and storage is put back first (-Restore), as for the runs played by hand.
# -Safe and -Baseline: as play-4080s.ps1 (-Baseline: without the ways measured on this PC, the baseline).
param(
    [Parameter(Mandatory)][string]$Label,
    [ValidateSet('series-x', 'series-s')][string]$Console = 'series-s',
    [double]$Minutes = 8,
    [int]$TapUntil = 200,
    [int]$Measure = 120,
    [int]$ShotEvery = 20,
    [switch]$Safe,
    [switch]$Baseline,
    [hashtable]$More = @{}
)
$ErrorActionPreference = 'Stop'
$keys = (4..$TapUntil | Where-Object { $_ % 2 -eq 0 } | ForEach-Object { "${_}:Enter" }) -join ','
$settings = @{ VICTORY_KEYS = $keys }
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }
# The hashtable as PowerShell source for the child window.
$literal = '@{' + (($settings.GetEnumerator() | ForEach-Object { "$($_.Name)='$($_.Value -replace "'", "''")'" }) -join '; ') + '}'
$play = Join-Path $PSScriptRoot 'play-4080s.ps1'
$command = "& '$play' -Restore -Console $Console -Label '$Label' $(if ($Safe) { '-Safe' }) $(if ($Baseline) { '-Baseline' }) -More $literal"
$child = Start-Process powershell -ArgumentList '-NoProfile', '-Command', $command -PassThru

$toml = Get-Content (Join-Path $PSScriptRoot '..\victory.toml') | Where-Object { $_ -match "^\s*data_dir\s*=\s*['""](.+)['""]" } | Select-Object -First 1
if ($toml -notmatch "^\s*data_dir\s*=\s*['""](.+)['""]") { throw 'No data_dir in victory.toml.' }
$logs = Join-Path (Split-Path $Matches[1] -Parent) 'logs'
$shots = Join-Path (Join-Path $logs 'shots') $Label
if ($ShotEvery -gt 0) { New-Item -ItemType Directory -Force $shots | Out-Null }
Add-Type -AssemblyName System.Drawing, System.Windows.Forms

$began = Get-Date
$end = $began.AddMinutes($Minutes)
$next = $began
# The system's paging, every 5 s, beside the run's log: pages read from disk to resolve faults (hard
# faults: the pagefile and mapped files), pages written to the pagefile, and memory available.
$counters = if (Get-Counter -ListSet 'Memory' -ErrorAction SilentlyContinue) {
    '\Memory\Pages Input/sec', '\Memory\Pages Output/sec', '\Memory\Available MBytes'
} else {
    # (Counter names are the system's language's: these are Spanish Windows', found by patterns that
    # leave out the accented letter, as Windows PowerShell reads a script without a byte-order mark as ANSI.)
    $paths = (Get-Counter -ListSet 'Memoria').Paths
    'Entrada de p.ginas/s$', 'Salida de p.ginas/s$', 'Mbytes disponibles$' | ForEach-Object {
        $pattern = $_; $paths | Where-Object { $_ -match $pattern } | Select-Object -First 1
    }
}
$paging = Join-Path $logs "$(Get-Date -Format 'yyyyMMdd-HHmmss')-$Label-paging.csv"
"seconds,pages_in_per_s,pages_out_per_s,available_mb" | Set-Content $paging -Encoding ascii
$sampler = Start-Job -ArgumentList $counters, $paging, $began -ScriptBlock {
    param($counters, $paging, $began)
    while ($true) {
        $s = (Get-Counter $counters -SampleInterval 5 -MaxSamples 1).CounterSamples
        $line = '{0},{1:F0},{2:F0},{3:F0}' -f [int]((Get-Date) - $began).TotalSeconds, $s[0].CookedValue, $s[1].CookedValue, $s[2].CookedValue
        Add-Content $paging $line -Encoding ascii
    }
}
while ((Get-Date) -lt $end -and -not $child.HasExited) {
    if ($ShotEvery -gt 0 -and (Get-Date) -ge $next) {
        $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
        $picture = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
        $graphics = [System.Drawing.Graphics]::FromImage($picture)
        try {
            $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
            $small = New-Object System.Drawing.Bitmap $picture, ([int]($bounds.Width / 3)), ([int]($bounds.Height / 3))
            $small.Save((Join-Path $shots ('{0:000}s.jpg' -f [int]((Get-Date) - $began).TotalSeconds)), [System.Drawing.Imaging.ImageFormat]::Jpeg)
            $small.Dispose()
        } catch {
            Write-Host "No picture of the screen: $($_.Exception.Message)"
        } finally {
            $graphics.Dispose(); $picture.Dispose()
        }
        $next = $next.AddSeconds($ShotEvery)
    }
    Start-Sleep -Seconds 1
}
$ran = [int]((Get-Date) - $began).TotalSeconds
Stop-Job $sampler; Remove-Job $sampler
$rows = @(Import-Csv $paging | Where-Object { [int]$_.seconds -ge $ran - $Measure })
if ($rows.Count) {
    $avg = { param($n) ($rows | Measure-Object -Property $n -Average).Average }
    Write-Host ("paging (last {0} s, {1} samples): {2:F0} pages in/s ({3:F0} MB/s), {4:F0} pages out/s, {5:F0} MB available; {6}" -f $Measure, $rows.Count,
        (& $avg 'pages_in_per_s'), ((& $avg 'pages_in_per_s') * 4 / 1024), (& $avg 'pages_out_per_s'), (& $avg 'available_mb'), $paging)
}
if ($child.HasExited) {
    Write-Host "The run ended by itself after $ran s."
    # (A start that failed leaves latest.txt as the run before left it: nothing of it is measured.)
    if ($ran -lt 60) { Write-Host 'Nothing measured: the title did not run.'; exit 1 }
} else {
    Get-Process victory -ErrorAction SilentlyContinue | Stop-Process -Force
    $child.WaitForExit(60000) | Out-Null
    Write-Host "Closed after $ran s."
}
Start-Sleep -Seconds 2
& (Join-Path $PSScriptRoot 'measure-4080s.ps1') -Skip ([math]::Max(0, $ran - $Measure)) -Seconds $Measure
