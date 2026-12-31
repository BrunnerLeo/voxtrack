#requires -Version 7.0
# Run from a shell prepared by scripts/env.ps1. No physical input devices.
[CmdletBinding()]
param(
    [string] $Models = $env:VOXTRACK_MODELS,
    [string] $Fixtures = $env:VOXTRACK_FIXTURES,
    [string] $Output = (Join-Path ([IO.Path]::GetTempPath()) ("VoxTrack-QA-" + [guid]::NewGuid().ToString('N'))),
    [switch] $Compact,
    [switch] $StaticOnly,
    [switch] $Profiles,
    [switch] $Selectors,
    [switch] $Cpu
)
$ErrorActionPreference = 'Stop'
if ($Selectors) { $StaticOnly = $true }
if ($StaticOnly -and $Profiles) { throw 'Profile testing requires the explicit replay inputs.' }
if (-not $env:CARGO_TARGET_DIR) { throw 'Dot-source scripts/env.ps1 first.' }
if (Test-Path -LiteralPath $Output) { throw 'Choose a new QA output directory.' }
if (-not $StaticOnly -and (-not $Models -or -not $Fixtures)) { throw 'Set VOXTRACK_MODELS and VOXTRACK_FIXTURES.' }
$features = if ($Cpu) { 'qa' } else { 'vulkan,qa' }
Push-Location (Join-Path $PSScriptRoot '..')
$save = @{}
foreach ($key in @('VOXTRACK_QA','VOXTRACK_QA_COMPACT','VOXTRACK_QA_STATIC','VOXTRACK_QA_SELECTORS','VOXTRACK_QA_REOPEN','VOXTRACK_QA_PROFILES','VOXTRACK_MODELS','VOXTRACK_FIXTURES')) {
    $save[$key] = [Environment]::GetEnvironmentVariable($key,'Process')
}
try {
    & cargo.exe build --frozen --release -p voxtrack --features $features
    if ($LASTEXITCODE -ne 0) { throw 'QA build failed.' }
    $root = [IO.Path]::GetFullPath($Output)
    $env:VOXTRACK_QA_COMPACT = if ($Compact) { 'yes' } else { $null }
    $env:VOXTRACK_QA_STATIC = if ($StaticOnly) { 'yes' } else { $null }
    $env:VOXTRACK_QA_SELECTORS = if ($Selectors) { 'yes' } else { $null }
    $env:VOXTRACK_QA_PROFILES = if ($Profiles) { 'yes' } else { $null }
    $env:VOXTRACK_MODELS = $Models
    $env:VOXTRACK_FIXTURES = if ($Fixtures) { $Fixtures } else { $root }
    $argsList = @{}
    if ($Cpu) { $argsList.ArgumentList = '--cpu-safe' }
    $launches = if ($Selectors) { 2 } else { 1 }
    for ($i = 0; $i -lt $launches; $i++) {
        $env:VOXTRACK_QA_REOPEN = if ($i) { 'yes' } else { $null }
        $env:VOXTRACK_QA = if ($i) { Join-Path $root 'reopened' } else { $root }
        $app = Start-Process -FilePath "$env:CARGO_TARGET_DIR\release\voxtrack.exe" @argsList -WindowStyle Hidden -PassThru -Wait
        foreach ($errorFile in @('error.txt','launch-error.txt')) {
            $path = Join-Path $env:VOXTRACK_QA $errorFile
            if (Test-Path -LiteralPath $path) { throw (Get-Content -Raw -LiteralPath $path) }
        }
        if ($app.ExitCode -ne 0) { throw "QA process failed with exit code $($app.ExitCode)." }
        $result = Get-Content -Raw -LiteralPath "$env:VOXTRACK_QA\result.json" | ConvertFrom-Json
        if ($Selectors -and (-not $result.selectors_verified -or ($i -and -not $result.restart_verified))) {
            throw 'Selector test did not verify both launches.'
        }
        if (-not $StaticOnly -and -not $result.batch_unknown_verified) {
            throw 'The Unknown correction was not verified.'
        }
        if ($Profiles -and (-not $result.one_speaker_verified -or -not $result.suggestion_verified -or -not $result.reasons_verified)) {
            throw 'The single-speaker or audio-only explanation checks did not finish.'
        }
        $result | ConvertTo-Json
    }
    Write-Host "Local QA output in $root"
} finally {
    foreach ($key in $save.Keys) { [Environment]::SetEnvironmentVariable($key,$save[$key],'Process') }
    Pop-Location
}
