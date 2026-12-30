#requires -Version 7.0
# Use from a Windows developer shell prepared by scripts/env.ps1.
# Explicit local inputs only. No downloads, device access or user databases.
[CmdletBinding()]
param(
    [ValidateSet('Timings','Prompts','Corpus','Endurance','Replay','Vision','Meeting')]
    [string] $Suite = 'Timings',
    [string] $Output = (Join-Path ([IO.Path]::GetTempPath()) ('VoxTrack-bench-' + [guid]::NewGuid().ToString('N'))),
    [ValidateSet('tiny','base','small','medium','large-v3-turbo')]
    [string] $Model = 'small',
    [ValidateSet('vulkan','cpu')]
    [string] $Backend = 'vulkan',
    [ValidateSet('auto','cpu','gpu')]
    [string] $Vision = 'auto',
    [ValidateSet('dev','test')]
    [string] $Split = 'dev',
    [ValidateRange(0,10000)]
    [int] $Limit = 32,
    [ValidateSet('auto','fixed')]
    [string] $Language = 'auto',
    [ValidateSet('balanced','fast','accurate','clip')]
    [string] $Mode = 'balanced',
    [ValidateRange(1,10000)]
    [int] $Repeats = 720,
    [switch] $SkipBuild
)
$ErrorActionPreference = 'Stop'
if ($Suite -eq 'Meeting' -and -not $PSBoundParameters.ContainsKey('Repeats')) { $Repeats = 120 }
if ($Mode -eq 'clip' -and $Suite -ne 'Corpus') { throw 'Clip mode requires the Corpus suite.' }
if (-not $env:CARGO_TARGET_DIR) { throw 'Dot-source scripts/env.ps1 first.' }
if (-not $env:VOXTRACK_MODELS) { throw 'Set VOXTRACK_MODELS to a verified catalog model folder.' }
if ($Suite -in @('Timings','Endurance','Replay','Vision','Meeting') -and -not $env:VOXTRACK_FIXTURES) {
    throw 'Set VOXTRACK_FIXTURES to the licensed test inputs. See tests/README.md.'
}
if ($Suite -eq 'Corpus' -and -not $env:VOXTRACK_FLEURS) { throw 'Prepare the selected split with tests/fleurs.ps1.' }
if ($Suite -eq 'Prompts' -and -not $env:VOXTRACK_REFERENCE_DIR) { throw 'Run tests/synthetic-speech.ps1 first.' }
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Choose a new results directory.' }
$null = New-Item -ItemType Directory -Path $Output
$bin = Join-Path $env:CARGO_TARGET_DIR 'release\examples'
$media = $env:VOXTRACK_FIXTURES
function Invoke-VoxMeasurement {
    param([string] $Program, [string] $RunName, [string[]] $Parameters, [string] $Extension = 'jsonl')
    $file = Join-Path $bin "$Program.exe"
    $outFile = Join-Path $Output "$RunName.$Extension"
    $errFile = Join-Path $Output "$RunName.log"
    # Windows path components cannot contain a double quote. No shell is used.
    $arguments = ($Parameters | ForEach-Object { '"' + $_ + '"' }) -join ' '
    Write-Host "Running $RunName"
    $child = Start-Process -FilePath $file -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile
    if ($child.ExitCode -ne 0) { throw ("{0} failed ({1}). See {2}" -f $RunName, $child.ExitCode, $errFile) }
    if ((Get-Item -LiteralPath $outFile).Length -eq 0) { throw "$RunName did not produce any observations." }
    if ($Extension -eq 'jsonl') {
        $rows = @(Get-Content -LiteralPath $outFile | ConvertFrom-Json)
        if ($Program -eq 'speech_bench' -and $rows.Count -ne 10) { throw 'Incomplete speech timing run.' }
        if ($Program -eq 'corpus' -and ($rows.Count -ne 2 -or ($rows | Where-Object nonpositive_words -gt 0))) { throw 'Incomplete corpus or bad timestamps.' }
        if ($Program -eq 'replay') {
            $s = $rows[-1]
            if (-not $s.words -or $s.audio_drops -or $s.window_drops -or $s.final_depth -or -not $s.av_windows) {
                throw 'Incomplete replay results.'
            }
            if ($s.speech_backend -ne $Backend -or ($Vision -eq 'gpu' -and ($s.asd_backend -ne 'DirectML' -or $s.detector_backend -ne 'DirectML')) -or ($Vision -eq 'cpu' -and ($s.asd_backend -ne 'CPU' -or $s.detector_backend -ne 'CPU'))) {
                throw 'Requested backend unavailable. Inspect the reported providers.'
            }
            $count = [int] $Parameters[2]
            if ($s.mode -ne $Mode -or $s.model -ne $Model -or $s.repeats -ne $count) { throw 'Replay settings did not match.' }
            $blocks = if ($Suite -eq 'Meeting') { 6 * $count } else { $count }
            if ($s.audio_frames -ne (625 * $blocks) -or $s.camera_frames -ne (250 * $blocks)) {
                throw 'Replay did not deliver the expected input in full.'
            }
            if ($Suite -eq 'Meeting') {
                $t = $s.turns
                if (-not $t.polls -or -not $t.both_visible -or $t.correct.Count -ne 2) { throw 'No two-person measurements.' }
                $total = $t.excluded
                foreach ($outcome in @('correct','wrong_side','crossed','unseen','withheld')) {
                    $total += $t.$outcome[0] + $t.$outcome[1]
                }
                if ($total -ne $s.words) { throw 'Incomplete word accounting.' }
                if (-not $t.correct[0] -or -not $t.correct[1]) { throw 'Missing word attribution for a turn.' }
            }
        }
        if ($Program -eq 'streaming' -and ($rows.Count -ne 6 -or ($rows | Where-Object backend -ne $Backend))) {
            throw 'Incomplete prompt run or unexpected backend.'
        }
    }
}
$saved = @{}
foreach ($key in @('VOXTRACK_TEST_SPEECH','VOXTRACK_TEST_VISION','VOXTRACK_REFERENCE_FIXED','VOXTRACK_REFERENCE_DIR','RUST_LOG')) {
    $saved[$key] = [Environment]::GetEnvironmentVariable($key,'Process')
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
    if (-not $SkipBuild) {
        & cargo.exe build --frozen --release --workspace --examples --features vulkan
        if ($LASTEXITCODE -ne 0) { throw 'Benchmark build failed.' }
    }
    $env:VOXTRACK_TEST_SPEECH = if ($Backend -eq 'cpu') { 'cpu' } else { 'gpu' }
    $env:VOXTRACK_TEST_VISION = $Vision
    $env:VOXTRACK_REFERENCE_FIXED = if ($Language -eq 'fixed') { 'yes' } else { $null }
    if ($Suite -ne 'Prompts') { $env:VOXTRACK_REFERENCE_DIR = $null }
    $env:RUST_LOG = 'warn'
    $revision = $null
    if ((Test-Path -LiteralPath '.git') -and (Get-Command git.exe -ErrorAction SilentlyContinue)) {
        $revision = & git.exe rev-parse --verify HEAD
        if ($LASTEXITCODE -ne 0) { $revision = $null }
        elseif (& git.exe status --porcelain --untracked-files=no) { $revision += ' (modified)' }
    }
    $meta = [ordered]@{
        source_checkout = $revision
        suite = $Suite
        started = [DateTime]::UtcNow.ToString('O')
        rust = (& rustc.exe --version)
        model = $Model
        mode = if ($Suite -eq 'Prompts') { 'all' } elseif ($Suite -ne 'Vision') { $Mode }
        language = if ($Suite -in @('Corpus','Prompts')) { $Language } else { 'auto' }
        split = if ($Suite -eq 'Corpus') { $Split }
        limit = if ($Suite -eq 'Corpus') { $Limit }
        repeats = if ($Suite -in @('Endurance','Meeting')) { $Repeats } elseif ($Suite -in @('Replay','Timings')) { 1 }
        speech = $Backend
        vision = $Vision
        prebuilt = [bool]$SkipBuild
    }
    $meta | ConvertTo-Json | Set-Content -LiteralPath "$Output\run.json" -Encoding utf8
    if ($Suite -eq 'Timings') {
        $catalog = Get-Content -Raw -LiteralPath 'models\catalog.json' | ConvertFrom-Json
        foreach ($entry in ($catalog | Where-Object role -eq 'Speech')) {
            $modelPath = Join-Path $env:VOXTRACK_MODELS $entry.file
            if ((Get-Item -LiteralPath $modelPath).Length -ne $entry.bytes -or (Get-FileHash -LiteralPath $modelPath -Algorithm SHA256).Hash -ne $entry.sha256) {
                throw "Check the selected model $($entry.id)."
            }
            foreach ($provider in @('cpu','vulkan')) {
                Invoke-VoxMeasurement speech_bench "speech-$($entry.id)-$provider" @($modelPath, $provider, "$media\en.wav", "$media\de.wav")
            }
        }
    }
    if ($Suite -in @('Timings','Vision')) {
        Invoke-VoxMeasurement detect yunet @("$media\astronaut.png") txt
        Invoke-VoxMeasurement embed sface @("$media\astronaut.png") txt
        foreach ($locale in @('de','en')) {
            Invoke-VoxMeasurement av_bench "asd-$locale" @("$media\$locale") txt
        }
    }
    if ($Suite -in @('Timings','Replay','Endurance')) {
        $locales = if ($Suite -eq 'Endurance') { @('de') } else { @('de','en') }
        $count = if ($Suite -eq 'Endurance') { $Repeats } else { 1 }
        foreach ($locale in $locales) {
            Invoke-VoxMeasurement replay "replay-$locale" @("$media\$locale", $Model, $count, $Mode)
        }
    }
    if ($Suite -eq 'Meeting') {
        Invoke-VoxMeasurement replay 'replay-meeting' @("$media\meeting", $Model, $Repeats, $Mode, 'meeting')
    }
    if ($Suite -eq 'Prompts') {
        Invoke-VoxMeasurement streaming prompts @($Model, $Backend, 'all')
    }
    if ($Suite -eq 'Corpus') {
        Invoke-VoxMeasurement corpus corpus @($Model, $Backend, $Mode, $Split, $Limit, $Language)
    }
    $meta.finished = [DateTime]::UtcNow.ToString('O')
    $meta | ConvertTo-Json | Set-Content -LiteralPath "$Output\run.json" -Encoding utf8
    Write-Host "Measurements saved to $Output"
} finally {
    foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key], 'Process') }
    Pop-Location
}
