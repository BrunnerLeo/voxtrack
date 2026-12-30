#requires -Version 7.0
# Collect the exact resolved Windows runtime graph. Do not copy host paths into notices.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Output,
    [Parameter(Mandatory)][string] $Deps
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
Push-Location $root
try {
    $metadata = & cargo.exe metadata --frozen --format-version 1 --filter-platform x86_64-pc-windows-msvc --features voxtrack/vulkan
    if ($LASTEXITCODE -ne 0) { throw 'Unable to read the locked dependency metadata.' }
    $metadata = $metadata | ConvertFrom-Json -AsHashtable
    $keys = [Collections.Generic.HashSet[string]]::new()
    foreach ($variant in @('cpu','vulkan')) {
        $extra = @()
        if ($variant -eq 'vulkan') { $extra += @('--features','vulkan') }
        $tree = & cargo.exe tree --frozen --target x86_64-pc-windows-msvc -p voxtrack @extra --edges normal --prefix none --format '{p}'
        if ($LASTEXITCODE -ne 0) { throw 'Unable to read runtime dependencies.' }
        foreach ($dep in $tree) { $null = $keys.Add(($dep -replace ' \(.*$','')) }
    }
    $packages = @($metadata.packages | Where-Object { $_.source -and $keys.Contains("$($_.name) v$($_.version)") } | Sort-Object -Property name,version)
    if ($packages.Count -lt 100) { throw 'Unexpectedly small dependency set.' }
    $locations = @{}
    foreach ($pkg in $packages) { $locations[$pkg.name] = Split-Path -Parent $pkg.manifest_path }
    $out = [Text.StringBuilder]::new()
    function Add-VoxLine([string] $text) { $null = $out.AppendLine($text) }
    function Add-VoxText([string] $label, [string] $source) {
        Add-VoxLine ''
        Add-VoxLine "----- $label -----"
        Add-VoxLine ([IO.File]::ReadAllText($source))
    }
    Add-VoxLine 'VoxTrack | Third-party software, model and font notices'
    Add-VoxLine 'This document identifies bundled components and optional model licenses.'
    Add-VoxLine 'The Visual C++ runtime DLLs are Microsoft redistributables. Keep them with this Windows application.'
    Add-VoxLine 'https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution'
    Add-VoxLine 'https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files'
    Add-VoxText 'Light-ASD, including the bundled conversion' "$root\tools\light-asd\LICENSE"
    Add-VoxText 'Whisper model weights (optional)' "$root\models\Whisper-LICENSE.txt"
    Add-VoxText 'YuNet (optional)' "$root\models\YuNet-LICENSE.txt"
    Add-VoxText 'SFace (optional)' "$root\models\SFace-LICENSE.txt"
    Add-VoxText 'Inter' "$root\apps\desktop\assets\Inter-LICENSE.txt"
    Add-VoxText 'Phosphor' "$root\apps\desktop\assets\Phosphor-LICENSE.txt"
    Add-VoxText 'whisper.cpp and ggml' "$($locations['whisper-rs-sys'])\whisper.cpp\LICENSE"
    foreach ($file in @('LICENSE','Privacy.md','ThirdPartyNotices.txt')) {
        Add-VoxText "ONNX Runtime 1.24.4 / $file" (Join-Path "$Deps\ort" $file)
    }
    foreach ($file in @('LICENSE.txt','LICENSE-CODE.txt','ThirdPartyNotices.txt')) {
        Add-VoxText "Microsoft DirectML 1.15.4 / $file" (Join-Path "$Deps\dml" $file)
    }
    foreach ($file in (Get-ChildItem -LiteralPath $locations['epaint_default_fonts'] -Filter '*.txt' -Recurse -File | Sort-Object -Property Name)) {
        Add-VoxText "egui font / $($file.Name)" $file.FullName
    }
    Add-VoxText 'Apache License 2.0, used where indicated below' "$($locations.anyhow)\LICENSE-APACHE"
    Add-VoxText 'Boost Software License 1.0, including clipboard-win' "$($locations['error-code'])\LICENSE"
    Add-VoxText 'Unlicense, including whisper-rs-sys' "$($locations['whisper-rs'])\LICENSE"
    Add-VoxLine 'Rust runtime dependencies'
    Add-VoxLine 'For crates offering Apache-2.0 or another license, the Apache-2.0 option is used.'
    foreach ($pkg in $packages) {
        $path = Split-Path -Parent $pkg.manifest_path
        Add-VoxLine ''
        Add-VoxLine "=== $($pkg.name) $($pkg.version) | $($pkg.license) ==="
        Add-VoxLine "https://crates.io/crates/$($pkg.name)/$($pkg.version)"
        $files = @(Get-ChildItem -LiteralPath $path -File | Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|UNLICENSE|COPYRIGHT|NOTICE|PATENT|THIRD[-_]?PARTY)' -and $_.Name -notmatch 'GPLv2' } | Sort-Object -Property Name)
        foreach ($file in $files) { Add-VoxText $file.Name $file.FullName }
        if ($files.Count -eq 0 -and $pkg.license -notmatch 'Apache-2\.0|BSL-1\.0|Unlicense') {
            throw "Check notices for $($pkg.name). No license file found."
        }
        if ($pkg.license -eq 'MPL-2.0') {
            Add-VoxLine 'Unmodified MPL-2.0 source is available at the following permanent crate URL and included below.'
            Add-VoxLine "https://static.crates.io/crates/$($pkg.name)/$($pkg.name)-$($pkg.version).crate"
            foreach ($file in (Get-ChildItem -LiteralPath "$path\src" -File -Recurse -Filter '*.rs' | Sort-Object -Property FullName)) {
                Add-VoxText "$($pkg.name) / $([IO.Path]::GetRelativePath($path,$file.FullName))" $file.FullName
            }
        }
    }
    [IO.File]::WriteAllText($Output,$out.ToString(),[Text.UTF8Encoding]::new($false))
    Write-Host "Collected notices for $($packages.Count) Rust dependencies plus native libraries, models and fonts."
} finally { Pop-Location }
