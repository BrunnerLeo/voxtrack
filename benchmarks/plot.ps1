#requires -Version 7.0
# Windows-only report helper. Use the two completed real-time benchmark folders.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Endurance,
    [Parameter(Mandatory)][string] $Meeting,
    [Parameter(Mandatory)][string] $Output
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'This chart uses Windows System.Drawing.' }
if (Test-Path -LiteralPath $Output) { throw 'Use an empty, new output path.' }

function Read-VoxTrend([string] $Folder, [string] $Suite, [string] $Stem, [int] $Repeats, [string] $Mode, [int] $Hz) {
    $meta = Get-Content -Raw -LiteralPath (Join-Path $Folder 'run.json') | ConvertFrom-Json
    if (-not $meta.finished -or $meta.suite -ne $Suite -or $meta.repeats -ne $Repeats -or
        $meta.model -ne 'small' -or $meta.mode -ne $Mode -or $meta.language -ne 'auto') {
        throw "Expected a complete two-hour $Suite run using Small with automatic language selection."
    }
    $rows = @(Get-Content -LiteralPath (Join-Path $Folder "replay-$Stem.jsonl") | ConvertFrom-Json)
    $final = $rows[-1]
    $requested = $final.requested_detection_hz
    # The original endurance runner used the fixed default and did not report this field.
    if ($null -eq $requested -and $meta.source_checkout -eq '8ce7800f4a85bfaab46288b3fafc7580a5b0b4da') {
        $requested = 12
    }
    if ($requested -ne $Hz) { throw "Expected a $Hz Hz detection request for $Suite." }
    if ($final.audio_frames -ne 450000 -or $final.camera_frames -ne 180000 -or
        $final.audio_drops -or $final.window_drops -or $final.final_depth -or
        $final.speech_backend -ne 'Vulkan' -or $final.detector_backend -ne 'DirectML' -or
        $final.asd_backend -ne 'DirectML' -or -not $final.words -or $final.elapsed_ms -lt 7199500) {
        throw "Unexpected providers or incomplete $Suite session."
    }
    $checkpoints = @($rows | Where-Object { $_.t -ge 60000 })
    if ($checkpoints.Count -lt 100 -or $checkpoints[-1].t -lt 7100000) { throw "Too few $Suite checkpoints." }
    $prev = 0
    foreach ($row in $checkpoints) {
        if ($row.t -le $prev -or -not $row.ram_mib -or -not $row.p95_ms -or $row.audio_drops -or $row.window_drops) {
            throw "Check $Suite telemetry."
        }
        $prev = $row.t
        # Only aggregate counters and timings. No samples, transcripts or face measurements.
        [pscustomobject][ordered]@{
            t = $row.t
            fps = [string][Math]::Round($row.fps, 3)
            track_fps = [string][Math]::Round($row.track_fps, 3)
            cpu = [string][Math]::Round($row.cpu, 3)
            ram_mib = $row.ram_mib
            depth = $row.depth
            peak_depth = $row.peak_depth
            audio_drops = $row.audio_drops
            window_drops = $row.window_drops
            words = $row.words
            p95_ms = $row.p95_ms
            drops = $row.drops
            av_windows = $row.av_windows
        }
    }
}

$solo = @(Read-VoxTrend $Endurance 'Endurance' 'de' 720 'balanced' 12)
$pair = @(Read-VoxTrend $Meeting 'Meeting' 'meeting' 120 'fast' 15)
$Output = [IO.Path]::GetFullPath($Output)
$null = New-Item -ItemType Directory -Path $Output
function Write-VoxSeries([object[]] $Rows, [string] $File) {
    $csv = $Rows | ConvertTo-Csv -NoTypeInformation -UseQuotes AsNeeded
    [IO.File]::WriteAllText((Join-Path $Output $File), ($csv -join [char]10) + [char]10)
}
Write-VoxSeries $solo 'endurance-minutes.csv'
Write-VoxSeries $pair 'meeting-minutes.csv'

Add-Type -AssemblyName System.Drawing
$canvas = [Drawing.Bitmap]::new(1920, 1152)
$g = [Drawing.Graphics]::FromImage($canvas)
$g.ScaleTransform(2, 2)
$g.SmoothingMode = 'AntiAlias'
$g.TextRenderingHint = 'AntiAliasGridFit'
$g.Clear([Drawing.ColorTranslator]::FromHtml('#101820'))

function Write-VoxLabel([string] $Label, [float] $X, [float] $Y, [int] $Size = 14, [string] $Ink = '#B2C4D0', [string] $Style = 'Regular', [string] $Align = 'Near') {
    $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($Ink))
    $font = [Drawing.Font]::new('Segoe UI', $Size, [Drawing.FontStyle]$Style, [Drawing.GraphicsUnit]::Pixel)
    $format = [Drawing.StringFormat]::new()
    try {
        $format.Alignment = $Align
        $g.DrawString($Label, $font, $brush, [Drawing.PointF]::new($X, $Y), $format)
    } finally { $brush.Dispose(); $font.Dispose(); $format.Dispose() }
}

function New-VoxPen([string] $Ink, [float] $Width) {
    [Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml($Ink), $Width)
}

$base = New-VoxPen '#33424F' 1
$green = New-VoxPen '#50E2C2' 2.5
$amber = New-VoxPen '#FFBB68' 2.5
$amber.DashPattern = [float[]] @(4, 2)
$left = 82
$width = 840
$height = 144

function Write-VoxPlot([string] $Key, [string] $Title, [int] $Top, [double] $Unit, [double] $Step) {
    # Use one range for both series in each panel. Center the observed span
    # on four equal intervals and keep all tick marks in the labeled units.
    $extent = ($solo + $pair) | Measure-Object -Property $Key -Minimum -Maximum
    $minimum = $extent.Minimum / $Unit
    $maximum = $extent.Maximum / $Unit
    $tick = [Math]::Max(1.0, [Math]::Ceiling(($maximum - $minimum) / (4 * $Step))) * $Step
    $low = [Math]::Max(0.0, [Math]::Round((($minimum + $maximum) / 2 - 2 * $tick) / $Step) * $Step)
    if ($low -gt $minimum -or $low + 4 * $tick -lt $maximum) {
        $low = [Math]::Floor($minimum / $Step) * $Step
        $tick = [Math]::Ceiling(($maximum - $low) / (4 * $Step)) * $Step
    }
    $suffix = if ($Key -eq 'ram_mib') { 'MiB' } else { 's' }
    $first = [Math]::Round($solo[-1].$Key / $Unit, 1)
    $second = [Math]::Round($pair[-1].$Key / $Unit, 1)
    Write-VoxLabel 'Last sample' 739 ($Top - 33) 13 '#B2C4D0' Regular Far
    Write-VoxLabel "$first $suffix" 831 ($Top - 35) 15 '#50E2C2' Bold Far
    Write-VoxLabel "$second $suffix" 925 ($Top - 35) 15 '#FFBB68' Bold Far
    Write-VoxLabel $Title 35 ($Top - 34) 16 '#EFF5F9' Bold
    foreach ($i in 0..4) {
        $y = $Top + $height * (1 - $i / 4)
        $g.DrawLine($base, $left, $y, ($left + $width), $y)
        Write-VoxLabel ([string]($low + $i * $tick)) 70 ($y - 10) 13 '#B2C4D0' Regular Far
    }
    foreach ($i in 0..4) {
        $x = $left + $width * $i / 4
        $g.DrawLine($base, $x, $Top, $x, ($Top + $height))
        if ($Key -eq 'ram_mib') { Write-VoxLabel ([string]($i * 30)) $x ($Top + $height + 7) 13 '#B2C4D0' Regular Center }
    }
    foreach ($series in @(@{Data=$solo;Pen=$green}, @{Data=$pair;Pen=$amber})) {
        $points = foreach ($p in $series.Data) {
            $x = $left + $width * [Math]::Min(1.0, $p.t / 7200000)
            $y = $Top + $height * (1 - ($p.$Key / $Unit - $low) / ($tick * 4))
            [Drawing.PointF]::new($x, $y)
        }
        $g.DrawLines($series.Pen, [Drawing.PointF[]]$points)
    }
}

try {
    Write-VoxLabel 'Two hours of real-time transcription' 32 19 24 '#F3F8FC' Bold
    Write-VoxLabel 'Whisper Small Q5    /    Vulkan + DirectML' 925 28 14 '#B2C4D0' Regular Far
    $g.DrawLine($green, 38, 77, 77, 77)
    Write-VoxLabel 'One person, Balanced, 12 Hz' 85 65 15 '#50E2C2' Bold
    $g.DrawLine($amber, 365, 77, 404, 77)
    Write-VoxLabel 'Two people, Low latency, 15 Hz' 412 65 15 '#FFBB68' Bold
    Write-VoxPlot 'p95_ms' 'Cumulative p95 word lag  (seconds, upper bound)' 143 1000 0.5
    Write-VoxPlot 'ram_mib' 'Process working set  (MiB)' 358 1 10
    Write-VoxLabel 'Elapsed minutes' 502 538 14 '#B2C4D0' Regular Center
    $canvas.Save("$Output\replay-trends.png", [Drawing.Imaging.ImageFormat]::Png)
} finally {
    $base.Dispose(); $green.Dispose(); $amber.Dispose(); $g.Dispose(); $canvas.Dispose()
}
