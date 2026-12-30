# Dot-source this file from a Windows x64 PowerShell 7 shell.
[CmdletBinding()]
param(
    [string] $BuildRoot = (Join-Path $env:LOCALAPPDATA 'VoxTrackBuild'),
    [string] $TargetDir = $env:CARGO_TARGET_DIR,
    [switch] $CpuOnly
)
$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess -or $env:OS -ne 'Windows_NT') {
    throw 'Use an x64 Windows shell. Linux instructions are in docs/setup.md.'
}
$VoxRepo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$VoxBuildRoot = [IO.Path]::GetFullPath($BuildRoot)
$VoxDeps = Join-Path $VoxBuildRoot 'deps-1'
$VoxWix = Join-Path $VoxDeps 'wix'
$VoxLocator = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path -LiteralPath $VoxLocator)) { throw 'Run scripts/bootstrap.ps1 -InstallMissingTools first.' }
$VoxVS = & $VoxLocator -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $VoxVS) { throw 'Install Visual Studio 2022 or newer with Desktop development with C++.' }
$VoxCMake = Join-Path $VoxVS 'Common7\IDE\CommonExtensions\Microsoft\CMake'
$VoxToolPaths = @("$VoxCMake\CMake\bin", "$VoxCMake\Ninja", "$env:USERPROFILE\.cargo\bin")
$VoxClang = @("$VoxVS\VC\Tools\Llvm\x64\bin", "$env:ProgramFiles\LLVM\bin", $env:LIBCLANG_PATH) |
    Where-Object { $_ -and (Test-Path -LiteralPath (Join-Path $_ 'libclang.dll')) } | Select-Object -First 1
if (-not $VoxClang) { throw 'Install C++ Clang tools for Windows, or set LIBCLANG_PATH to the directory containing libclang.dll.' }
$env:LIBCLANG_PATH = $VoxClang
# Bootstrap, interactive builds and packaging can all prepare the same
# shell. Running VsDevCmd repeatedly can exceed cmd.exe's line limit.
$VoxActiveVs = $env:VSINSTALLDIR -and $env:VSINSTALLDIR.TrimEnd('\') -eq $VoxVS.TrimEnd('\') -and
    $env:VSCMD_ARG_HOST_ARCH -eq 'x64' -and $env:VSCMD_ARG_TGT_ARCH -eq 'x64' -and
    $env:INCLUDE -and $env:LIB -and (Get-Command cl.exe -ErrorAction SilentlyContinue) -and
    (Get-Command rc.exe -ErrorAction SilentlyContinue)
if (-not $VoxActiveVs) {
    Import-Module "$VoxVS\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
    Enter-VsDevShell -VsInstallPath $VoxVS -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64 -no_logo'
}
$env:CMAKE_GENERATOR = 'Ninja'
$env:GGML_NATIVE = 'OFF'
if (-not $env:CMAKE_BUILD_PARALLEL_LEVEL) { $env:CMAKE_BUILD_PARALLEL_LEVEL = '6' }
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '6' }
if (-not $TargetDir) { $TargetDir = Join-Path $env:USERPROFILE 'vtb' }
$env:CARGO_TARGET_DIR = [IO.Path]::GetFullPath($TargetDir)
if ($env:CARGO_TARGET_DIR.Length -gt 32) { Write-Warning 'Use a short CARGO_TARGET_DIR if the MSVC tools hit MAX_PATH.' }
$env:ORT_DYLIB_PATH = Join-Path $VoxDeps 'ort\runtimes\win-x64\native\onnxruntime.dll'
if (-not (Test-Path -LiteralPath $env:ORT_DYLIB_PATH)) { throw 'Run scripts/bootstrap.ps1 to prepare the native DLLs.' }
if (-not $CpuOnly) {
    $env:VULKAN_SDK = Join-Path $VoxDeps 'vulkan'
    $VoxToolPaths = @("$env:VULKAN_SDK\Bin") + $VoxToolPaths
    if (-not (Test-Path -LiteralPath "$env:VULKAN_SDK\Bin\glslc.exe")) { throw 'Run scripts/bootstrap.ps1 for the Vulkan SDK.' }
}
$env:PATH = ($VoxToolPaths + @($env:PATH.Split(';') | Where-Object { $_ -notin $VoxToolPaths })) -join ';'
foreach ($VoxTool in @('cl.exe','rc.exe','cmake.exe','ninja.exe','cargo.exe','rustc.exe')) {
    if (-not (Get-Command $VoxTool -ErrorAction SilentlyContinue)) { throw "Required build tool missing. Install $VoxTool." }
}
Write-Host "VoxTrack build environment ready. Output directory $env:CARGO_TARGET_DIR"
