#requires -Version 7.0
# Acquire verified build dependencies. Never installs transcription models or opens devices.
[CmdletBinding()]
param(
    [string] $BuildRoot = (Join-Path $env:LOCALAPPDATA 'VoxTrackBuild'),
    [string] $TargetDir = $env:CARGO_TARGET_DIR,
    [switch] $InstallMissingTools,
    [switch] $Offline,
    [switch] $CpuOnly,
    [switch] $SkipInstaller,
    [switch] $SkipCargoFetch
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitProcess) { throw 'Run in Windows x64 PowerShell 7.' }
if ($Offline -and $InstallMissingTools) { throw 'System tools must be present in offline mode.' }
$BuildRoot = [IO.Path]::GetFullPath($BuildRoot)
$deps = Join-Path $BuildRoot 'deps-1'
[IO.Directory]::CreateDirectory($deps) | Out-Null
if ($InstallMissingTools) {
    # This optional step invokes ordinary installers and may request elevation.
    $locator = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vs = if (Test-Path -LiteralPath $locator) { & $locator -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath }
    if (-not $vs) {
        & winget.exe install --exact --id Microsoft.VisualStudio.2022.BuildTools --override '--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --add Microsoft.VisualStudio.Component.VC.Llvm.Clang --add Microsoft.VisualStudio.Component.VC.CMake.Project'
        if ($LASTEXITCODE -ne 0) { throw 'Install the Visual Studio C++ build tools and Windows SDK, then retry.' }
    } elseif (-not (Test-Path -LiteralPath "$vs\VC\Tools\Llvm\x64\bin\libclang.dll") -and -not (Test-Path -LiteralPath "$env:ProgramFiles\LLVM\bin\libclang.dll") -and -not $env:LIBCLANG_PATH) {
        & winget.exe install --exact --id LLVM.LLVM
        if ($LASTEXITCODE -ne 0) { throw 'Install LLVM or the Visual Studio Clang component.' }
    }
    if (-not (Get-Command rustup.exe -ErrorAction SilentlyContinue)) {
        & winget.exe install --exact --id Rustlang.Rustup
        if ($LASTEXITCODE -ne 0) { throw 'Install rustup for the x64 MSVC target and retry.' }
        $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    }
    & rustup.exe toolchain install stable-x86_64-pc-windows-msvc --profile minimal --component rustfmt,clippy
    if ($LASTEXITCODE -ne 0) { throw 'Rust stable installation failed.' }
}
function Get-VoxDependency([string] $File, [string] $Url, [string] $Digest) {
    $out = Join-Path $BuildRoot $File
    [IO.Directory]::CreateDirectory((Split-Path -Parent $out)) | Out-Null
    if (Test-Path -LiteralPath $out -PathType Leaf) {
        if ((Get-FileHash -LiteralPath $out -Algorithm SHA256).Hash -ne $Digest) {
            throw "Hash mismatch. Check or remove the damaged cache entry $out."
        }
        Write-Host "Verified cached $File"
        return $out
    }
    if ($Offline) { throw "Missing $out in offline mode." }
    $tmp = "$out.$([guid]::NewGuid().ToString('N')).part"
    try {
        Write-Host "Fetching $File"
        & curl.exe --fail --location --retry 3 --proto '=https' --proto-redir '=https' --output $tmp $Url
        if ($LASTEXITCODE -ne 0) { throw "Failed to download $Url" }
        if ((Get-FileHash -LiteralPath $tmp -Algorithm SHA256).Hash -ne $Digest) { throw "Hash mismatch for $Url" }
        [IO.File]::Move($tmp,$out)
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
    }
    return $out
}
function Expand-VoxArchive([string] $Source, [string] $Output, [string[]] $Members = @()) {
    [IO.Directory]::CreateDirectory($Output) | Out-Null
    & tar.exe -xf $Source -C $Output @Members
    if ($LASTEXITCODE -ne 0) { throw "Cannot extract $Source" }
}
$ort = Get-VoxDependency 'nuget\ort.zip' 'https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.4/microsoft.ml.onnxruntime.directml.1.24.4.nupkg' '57E9F11B73437BEF7A309496135D4C1F96B1A8E9DDBA60013FA27BFC1D788681'
$dml = Get-VoxDependency 'nuget\dml.zip' 'https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/microsoft.ai.directml.1.15.4.nupkg' '4E7CB7DDCE8CF837A7A75DC029209B520CA0101470FCDF275C1F49736A3615B9'
Expand-VoxArchive $ort "$deps\ort" @('runtimes/win-x64/native','LICENSE','ThirdPartyNotices.txt','Privacy.md')
Expand-VoxArchive $dml "$deps\dml" @('bin/x64-win/DirectML.dll','LICENSE.txt','LICENSE-CODE.txt','ThirdPartyNotices.txt')
Copy-Item -LiteralPath "$deps\dml\bin\x64-win\DirectML.dll" -Destination "$deps\ort\runtimes\win-x64\native\DirectML.dll" -Force
if (-not $SkipInstaller) {
    $wix = Get-VoxDependency 'wix.zip' 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip' '6AC824E1642D6F7277D0ED7EA09411A508F6116BA6FAE0AA5F2C7DAA2FF43D31'
    Expand-VoxArchive $wix "$deps\wix"
}
if (-not $CpuOnly) {
    $sdk = Get-VoxDependency 'sdk\Vulkan.exe' 'https://vulkan.lunarg.com/sdk/download/1.4.370.0/windows/vulkansdk-windows-X64-1.4.370.0.exe' '05B984F7279C82B5E4CEE9DB326ADE1F759230FA07A37F5F1F486F158F3A4102'
    # This exact SHA-256-pinned Qt installer contains 7z subarchives. Only local
    # compiler, header and link inputs are extracted. Never run the SDK installer.
    $parts = @(
        @{ Start = 34778972;  Length = 171067028; Member = 'Bin/glslc.exe' },
        @{ Start = 251802071; Length = 2016613;   Member = 'Include' },
        @{ Start = 253818724; Length = 22927079;  Member = 'Lib/vulkan-1.lib' }
    )
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($sdk))
    try {
        foreach ($part in $parts) {
            $reader.BaseStream.Position = $part.Start
            $chunk = Join-Path $deps "sdk-$($part.Start).7z"
            try {
                [IO.File]::WriteAllBytes($chunk,$reader.ReadBytes($part.Length))
                Expand-VoxArchive $chunk "$deps\vulkan" @($part.Member)
            } finally {
                if (Test-Path -LiteralPath $chunk) { Remove-Item -LiteralPath $chunk -Force }
            }
        }
    } finally { $reader.Dispose() }
    & "$deps\vulkan\Bin\glslc.exe" --version
    if ($LASTEXITCODE -ne 0) { throw 'Vulkan shader compiler check failed.' }
}
. "$PSScriptRoot\env.ps1" -BuildRoot $BuildRoot -TargetDir $TargetDir -CpuOnly:$CpuOnly
if (-not $SkipCargoFetch) {
    Push-Location $VoxRepo
    try {
        $extra = @()
        if ($Offline) { $extra += '--offline' }
        & cargo.exe fetch --locked --target x86_64-pc-windows-msvc @extra
        if ($LASTEXITCODE -ne 0) { throw 'Locked Rust dependency fetch failed.' }
    } finally { Pop-Location }
}
Write-Host 'Ready. In a new shell, dot-source scripts/env.ps1 before building.'
