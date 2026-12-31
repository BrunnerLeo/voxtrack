#requires -Version 7.0
# Build x64 CPU and Vulkan executables, offline portable distribution and per-user MSI.
[CmdletBinding()]
param(
    [string] $BuildRoot = (Join-Path $env:LOCALAPPDATA 'VoxTrackBuild'),
    [string] $TargetDir = $env:CARGO_TARGET_DIR,
    [string] $OutputDir = (Join-Path $PSScriptRoot '..\dist'),
    [string] $Binaries,
    [string] $VerifyKit,
    [string] $VerifyFixtures,
    [switch] $CompressChecks,
    [switch] $StreamZip,
    [switch] $FreshOutput
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\env.ps1" -BuildRoot $BuildRoot -TargetDir $TargetDir
$OutputDir = [IO.Path]::GetFullPath($OutputDir)
if (-not (Test-Path -LiteralPath "$VoxWix\light.exe")) { throw 'Run scripts/bootstrap.ps1 with installer tools enabled.' }
$oldHash = $env:VOXTRACK_VULKAN_SHA256
Push-Location $VoxRepo
try {
    $metadata = & cargo.exe metadata --no-deps --frozen --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cannot get package version.' }
    $version = ($metadata.packages | Where-Object { $_.name -eq 'voxtrack' }).version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Use an MSI-compatible package version.' }
    $product = "VoxTrack-$version-win-x64"
    $work = Join-Path $VoxBuildRoot ("package-" + [guid]::NewGuid().ToString('N'))
    # A new output folder can hold the portable files and both archives
    # directly. Only the checksum manifest signals a verified build.
    $artifacts = $work
    if ($FreshOutput) {
        if (Test-Path -LiteralPath $OutputDir) { throw 'Fresh output requires a new output directory.' }
        $artifacts = (New-Item -ItemType Directory -Path $OutputDir -ErrorAction Stop).FullName
        [IO.Directory]::CreateDirectory($work) | Out-Null
    }
    $stage = Join-Path $artifacts $product
    [IO.Directory]::CreateDirectory($stage) | Out-Null
    if ($Binaries) {
        # Repeat an installer test on an existing, paired release build.
        foreach ($exe in @('VoxTrack-Vulkan.exe','VoxTrack.exe')) {
            Copy-Item -LiteralPath (Join-Path $Binaries $exe) -Destination $stage
        }
    } else {
        & cargo.exe build --frozen --release -p voxtrack --features vulkan
        if ($LASTEXITCODE -ne 0) { throw 'Vulkan build failed.' }
        Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\voxtrack.exe" -Destination "$stage\VoxTrack-Vulkan.exe"
        $env:VOXTRACK_VULKAN_SHA256 = (Get-FileHash -LiteralPath "$stage\VoxTrack-Vulkan.exe" -Algorithm SHA256).Hash
        & cargo.exe build --frozen --release -p voxtrack --no-default-features
        if ($LASTEXITCODE -ne 0) { throw 'CPU build failed.' }
        Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\voxtrack.exe" -Destination "$stage\VoxTrack.exe"
    }
    $crt = Get-ChildItem -LiteralPath "$VoxVS\VC\Redist\MSVC" -Directory |
        Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' } |
        Sort-Object { [version]$_.Name } -Descending | ForEach-Object {
            Get-ChildItem -Path "$($_.FullName)\x64\Microsoft.VC*.CRT" -Directory -ErrorAction SilentlyContinue
        } | Select-Object -First 1
    if (-not $crt) { throw 'Install the Visual Studio x64 redistributable files first.' }
    foreach ($dll in @('msvcp140.dll','msvcp140_1.dll','vcruntime140.dll','vcruntime140_1.dll')) {
        Copy-Item -LiteralPath (Join-Path $crt.FullName $dll) -Destination $stage
    }
    foreach ($dll in @('DirectML.dll','onnxruntime.dll','onnxruntime_providers_shared.dll')) {
        Copy-Item -LiteralPath (Join-Path (Split-Path -Parent $env:ORT_DYLIB_PATH) $dll) -Destination $stage
    }
    Copy-Item -LiteralPath "$PSScriptRoot\windows\Getting-started.txt" -Destination $stage
    & "$PSScriptRoot\notices.ps1" -Output "$stage\THIRD-PARTY-NOTICES.txt" -Deps $VoxDeps
    # Embed the actual DirectML license in the WiX welcome dialog. RTF text is
    # escaped, including non-ASCII UTF-16 code units.
    $terms = Join-Path $work 'terms.rtf'
    $licenseText = [IO.File]::ReadAllText("$VoxDeps\dml\LICENSE.txt")
    $rtf = [Text.StringBuilder]::new('{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs19 ')
    $null = $rtf.Append('\b VoxTrack for Windows\b0\par This per-user setup includes Microsoft DirectML. The following terms apply to that component. Optional models are installed separately. See THIRD-PARTY-NOTICES.txt for the other components.\par\par ')
    foreach ($char in $licenseText.ToCharArray()) {
        $num = [int]$char
        if ($num -eq 10) { $null = $rtf.Append('\par ') }
        elseif ($num -eq 9) { $null = $rtf.Append('\tab ') }
        elseif ($num -gt 126) {
            if ($num -gt 32767) { $num -= 65536 }
            $null = $rtf.Append(('\u{0}?' -f $num))
        } elseif ($num -ge 32) {
            if ($char -in @('\','{','}')) { $null = $rtf.Append('\') }
            $null = $rtf.Append($char)
        }
    }
    $null = $rtf.Append('}')
    [IO.File]::WriteAllText($terms,$rtf.ToString(),[Text.Encoding]::ASCII)
    $obj = Join-Path $work 'VoxTrack.wixobj'
    & "$VoxWix\candle.exe" -nologo -arch x64 "-dStage=$stage" "-dVersion=$version" "-dTerms=$terms" -out $obj "$PSScriptRoot\windows\VoxTrack.wxs"
    if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed.' }
    $msi = Join-Path $artifacts "$product.msi"
    # ICE91 warns about per-user directories in dual-scope installers. This
    # package only installs for the current user. Treat other warnings as errors.
    $symbols = Join-Path $work "$product.wixpdb"
    & "$VoxWix\light.exe" -nologo -sice:ICE91 -wx -ext WixUIExtension -cultures:en-us -pdbout $symbols -out $msi $obj
    if ($LASTEXITCODE -ne 0) { throw 'Installer linking or validation failed.' }
    $zip = Join-Path $artifacts "$product.zip"
    [IO.Compression.ZipFile]::CreateFromDirectory($stage,$zip,[IO.Compression.CompressionLevel]::Optimal,$true)
    & "$PSScriptRoot\verify-package.ps1" -Portable $stage -Zip $zip -Installer $msi -WorkDir $work -StreamZip:$StreamZip -CompressChecks:$CompressChecks -VerifyKit $VerifyKit -VerifyFixtures $VerifyFixtures
    $files = @(Get-ChildItem -LiteralPath $stage -File | Sort-Object -Property Name)
    if (-not $FreshOutput) {
        $dest = Join-Path $OutputDir $product
        [IO.Directory]::CreateDirectory($dest) | Out-Null
        foreach ($item in $files) { Copy-Item -LiteralPath $item.FullName -Destination $dest -Force }
        foreach ($file in @($msi,$zip)) { Copy-Item -LiteralPath $file -Destination $OutputDir -Force }
    }
    $hashes = foreach ($file in (@("$product.msi","$product.zip") + @($files | ForEach-Object { "$product/$($_.Name)" }))) {
        $digest = Get-FileHash -LiteralPath (Join-Path $OutputDir $file) -Algorithm SHA256
        "$($digest.Hash.ToLowerInvariant())  $file"
    }
    $hashes | Set-Content -LiteralPath "$OutputDir\SHA256SUMS.txt" -Encoding ascii
    Write-Host "Verified Windows artifacts in $OutputDir"
} finally {
    $env:VOXTRACK_VULKAN_SHA256 = $oldHash
    Pop-Location
}
