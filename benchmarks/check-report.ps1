#requires -Version 7.0
# Cross-check the published 0.1.0 aggregates. No devices, weights, network or Rust build.
[CmdletBinding()]
param([string] $Folder = $PSScriptRoot)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$data = Get-Content -Raw -LiteralPath (Join-Path $Folder 'windows-0.1.0.json') | ConvertFrom-Json
if ($data.format -ne 1 -or $data.version -ne '0.1.0') { throw 'Expected the VoxTrack 0.1.0 report.' }

function Test-VoxPair([object] $Run) {
    $score = $Run.turns
    if ($score.both_visible -le 0 -or $score.both_visible -gt $score.polls) { throw 'Check track observations.' }
    $total = $score.excluded
    foreach ($key in 'correct','wrong_side','crossed','unseen','withheld') {
        $values = $score.$key
        if ($values.Count -ne 2 -or $values[0] -lt 0 -or $values[1] -lt 0) { throw "Invalid $key counts." }
        $total += $values[0] + $values[1]
    }
    if ($total -ne $Run.words) { throw 'Turn outcomes do not cover the saved words.' }
    foreach ($side in 0,1) {
        if ($score.minutes_with_correct[$side] -gt $score.minutes_with_words[$side] -or
            $score.minutes_with_words[$side] -gt $Run.repeats) { throw 'Invalid handover minute count.' }
    }
}

function Test-VoxSeries([object] $Run, [string] $File) {
    $series = @(Import-Csv -LiteralPath (Join-Path $Folder $File))
    if ($Run.audio_frames -ne 450000 -or $Run.elapsed_ms -lt 7199500 -or
        $series.Count -lt 100 -or [long]$series[-1].t -lt 7100000) { throw "Incomplete two-hour series in $File." }
    $last = 0
    $words = 0
    foreach ($p in $series) {
        if ([long]$p.t -le $last -or [long]$p.t -gt $Run.elapsed_ms -or [int]$p.words -lt $words -or
            [int]$p.words -gt $Run.words -or [int]$p.ram_mib -gt $Run.max_ram_mib -or
            [int]$p.peak_depth -gt $Run.peak_depth -or [int]$p.depth -gt [int]$p.peak_depth -or
            [int]$p.drops -gt $Run.video_skips -or [int]$p.av_windows -gt $Run.av_windows -or
            [int]$p.audio_drops -ne 0 -or [int]$p.window_drops -ne 0) { throw "Check $File at $($p.t) ms." }
        $last = [long]$p.t
        $words = [int]$p.words
    }
    Write-Output "$File passed with $($series.Count) checkpoints."
}

if ($data.replay.Count -ne 14 -or $data.rate_comparison.trials.Count -ne 8 -or
    $data.model_replay.Count -ne 10 -or $data.desktop.Count -ne 3 -or $data.package_replay.Count -ne 2) {
    throw 'Missing trials.'
}
$runs = $data.replay + $data.model_replay + $data.rate_comparison.trials + @($data.endurance, $data.meeting)
foreach ($run in $runs) {
    $blocks = if ($run.input -eq 'meeting') { 6 * $run.repeats } else { $run.repeats }
    if ($run.audio_frames -ne (625 * $blocks) -or $run.camera_frames -ne (250 * $blocks) -or
        $run.audio_drops -or $run.window_drops -or $run.final_depth -or $run.words -le 0 -or
        $run.visual_words -gt $run.words -or $run.segments -le 0 -or $run.av_windows -le 0 -or
        $run.word_lag_p50_ms -gt $run.word_lag_p95_ms -or $run.word_lag_p95_ms -gt $run.word_lag_max_ms -or
        $run.elapsed_ms -gt $run.wall_ms) { throw "Check $($run.input) replay with $($run.model) in $($run.mode)." }
    if ($run.input -eq 'meeting') { Test-VoxPair $run }
}
if ($data.endurance.requested_detection_hz -ne 12 -or $data.meeting.requested_detection_hz -ne 15) {
    throw 'Check the detection settings shown in the chart.'
}
Test-VoxSeries $data.endurance 'endurance-minutes.csv'
Test-VoxSeries $data.meeting 'meeting-minutes.csv'

if ($data.fleurs.Count -ne 8 -or $data.model_comparison.Count -ne 12) { throw 'Missing speech measurements.' }
foreach ($row in ($data.fleurs + $data.model_comparison)) {
    if ($row.reference -le 0 -or $row.edits -ne ($row.substitutions + $row.insertions + $row.deletions) -or
        [Math]::Abs($row.wer - $row.edits / $row.reference) -gt 0.000001) {
        throw "Check the word error rate for $($row.model) on $($row.locale), $($row.split)."
    }
}
$held = @($data.fleurs | Where-Object split -eq 'test')
if ($held.Count -ne 2 -or ($held | Measure-Object rows -Sum).Sum -ne 1509 -or
    ($held | Measure-Object reference -Sum).Sum -ne 33282) { throw 'Incomplete held-out sample.' }
foreach ($row in $held) {
    Write-Output ('{0}  {1} edits / {2} words  {3:F2}%' -f $row.locale, $row.edits, $row.reference, (100 * $row.wer))
}
Write-Output "Checked $($runs.Count) engine replays and 20 speech measurements."
