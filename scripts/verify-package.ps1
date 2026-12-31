#requires -Version 7.0
# Administrative extraction does not register or launch an installation.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Portable,
    [Parameter(Mandatory)][string] $Zip,
    [Parameter(Mandatory)][string] $Installer,
    [string] $WorkDir = [IO.Path]::GetTempPath(),
    [string] $VerifyKit,
    [string] $VerifyFixtures,
    [switch] $CompressChecks,
    [switch] $StreamZip
)
$ErrorActionPreference = 'Stop'
if ([bool]$VerifyKit -ne [bool]$VerifyFixtures) { throw 'Supply both -VerifyKit and -VerifyFixtures, or neither.' }
if ($VerifyKit) {
    $VerifyKit = [IO.Path]::TrimEndingDirectorySeparator((Resolve-Path -LiteralPath $VerifyKit).Path)
    $VerifyFixtures = (Resolve-Path -LiteralPath $VerifyFixtures).Path
}
$check = Join-Path $WorkDir ("check-" + [guid]::NewGuid().ToString('N'))
# Only the new extraction folder inherits NTFS compression. Do not alter
# existing test directories, the installer or the files being shipped.
$testDir = New-Item -ItemType Directory -Path $check -ErrorAction Stop
if ($CompressChecks) {
    & "$env:SystemRoot\System32\compact.exe" /C /Q $testDir.FullName | Out-Null
    $testDir.Refresh()
    if ($LASTEXITCODE -ne 0 -or -not ($testDir.Attributes -band [IO.FileAttributes]::Compressed)) {
        throw 'Use an NTFS work folder that supports compression or omit -CompressChecks.'
    }
}
$zipRoot = Join-Path $check 'portable'
$msiRoot = Join-Path $check 'administrative image'
# Verify one flat, versioned directory. Reject missing, extra, duplicate
# and case-changed entries before starting any portable runtime checks.
function Test-VoxTrackPortableArchive([string] $ArchivePath, [string] $SourceDir) {
    $source = Get-Item -LiteralPath $SourceDir
    $expected = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
    foreach ($file in Get-ChildItem -LiteralPath $source.FullName -Force) {
        if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'The portable folder must contain only regular files.'
        }
        $expected.Add($source.Name + '/' + $file.Name, $file.FullName)
    }
    $archive = [IO.Compression.ZipFile]::OpenRead($ArchivePath)
    try {
        if (!$expected.Count -or $archive.Entries.Count -ne $expected.Count) {
            throw 'Unexpected ZIP entry count.'
        }
        foreach ($entry in $archive.Entries) {
            $name = $entry.FullName
            if (!$expected.ContainsKey($name)) { throw 'Unexpected or repeated ZIP entry.' }
            $path = $expected[$name]
            if ((Get-Item -LiteralPath $path).Length -ne $entry.Length) {
                throw 'Unexpected ZIP entry length.'
            }
            $stream = $entry.Open()
            try { $actual = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
            finally { $stream.Dispose() }
            if ($actual -cne (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash) {
                throw 'ZIP content differs from the portable build.'
            }
            [void]$expected.Remove($name)
        }
        if ($expected.Count) { throw 'A file is missing from the ZIP.' }
    } finally { $archive.Dispose() }
}

if ($StreamZip) {
    Test-VoxTrackPortableArchive $Zip $Portable
    [IO.Directory]::CreateDirectory($zipRoot) | Out-Null
    Write-Host 'Verified the ZIP in memory. Running portable checks on matching source files.'
} else {
    [IO.Compression.ZipFile]::ExtractToDirectory($Zip,$zipRoot)
}
$msiLog = Join-Path $check 'extract.log'
$msiArgs = '/a "{0}" /qn /norestart TARGETDIR="{1}" /l*v "{2}"' -f $Installer,$msiRoot,$msiLog
$result = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $msiArgs -WindowStyle Hidden -Wait -PassThru
if ($result.ExitCode -ne 0) { throw "Administrative extraction failed with code $($result.ExitCode). Review $msiLog" }
$original = @(Get-ChildItem -LiteralPath $Portable -File)
if ($original.Count -ne 11) { throw 'Unexpected release file count.' }
$savedRuntime = $env:ORT_DYLIB_PATH
try {
    $env:ORT_DYLIB_PATH = $null
    # Run an unchanged launcher with the Vulkan companion absent as well as an
    # explicit safe-mode launch. No changes are made to system drivers or DLLs.
    $fallback=Join-Path $check 'no companion'
    [IO.Directory]::CreateDirectory($fallback) | Out-Null
    foreach ($file in $original) {
        if ($file.Name -ne 'VoxTrack-Vulkan.exe') { Copy-Item -LiteralPath $file.FullName -Destination $fallback }
    }
    $fallbackPath=Join-Path $fallback 'fallback.json'
    $fallbackResult=Start-Process -FilePath (Join-Path $fallback 'VoxTrack.exe') -ArgumentList ('--self-check "{0}"' -f $fallbackPath) -WindowStyle Hidden -Wait -PassThru
    if ($fallbackResult.ExitCode -ne 0 -or (Get-Content -Raw -LiteralPath $fallbackPath | ConvertFrom-Json).vulkan_build) {
        throw 'Missing companion fallback failed.'
    }
    Write-Host 'Verified fallback without the Vulkan companion.'
    foreach ($root in @($zipRoot,$msiRoot)) {
        # Always keep runtime check reports outside the portable folder.
        $runFrom = if ($StreamZip -and $root -eq $zipRoot) { $Portable } else { $root }
        $app = @(Get-ChildItem -LiteralPath $runFrom -File -Recurse -Filter 'VoxTrack.exe')
        if ($app.Count -ne 1) { throw "Could not locate the app in $runFrom" }
        $folder = $app[0].DirectoryName
        foreach ($f in $original) {
            $expected = (Get-FileHash -LiteralPath $f.FullName).Hash
            $actual = (Get-FileHash -LiteralPath (Join-Path $folder $f.Name)).Hash
            if ($expected -ne $actual) { throw "Unexpected content in $($f.Name)" }
        }
        foreach ($mode in @('normal','cpu')) {
            $dest = Join-Path $root "$mode.json"
            $arguments = '--self-check "{0}"' -f $dest
            # Exercise each provider once using the verified release executables.
            $pipeline = $VerifyKit -and (($root -eq $zipRoot -and $mode -eq 'normal') -or ($root -eq $msiRoot -and $mode -eq 'cpu'))
            if ($pipeline) {
                $stem = Join-Path $VerifyFixtures $(if ($mode -eq 'normal') { 'en' } else { 'de' })
                $arguments += ' --verify-pipeline "{0}" "{1}"' -f $VerifyKit,$stem
            }
            if ($mode -eq 'cpu') { $arguments += ' --cpu-safe' }
            $test = Start-Process -FilePath $app[0].FullName -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
            if ($test.ExitCode -ne 0) { throw "The $mode executable returned $($test.ExitCode)." }
            $d = Get-Content -Raw -LiteralPath $dest | ConvertFrom-Json
            if ($d.light_asd_scores -ne 25 -or $d.arch -ne 'x86_64') { throw 'Runtime check failed.' }
            if ($mode -eq 'cpu' -and ($d.onnx_backend -ne 'CPU' -or $d.vulkan_build)) { throw 'The CPU fallback path did not load.' }
            if ($mode -eq 'normal' -and (Test-Path -LiteralPath "$env:SystemRoot\System32\vulkan-1.dll") -and -not $d.vulkan_build) {
                throw 'Expected the packaged Vulkan companion on this machine.'
            }
            if ($pipeline) {
                $p = $d.pipeline
                if (-not $p.saved_segments -or -not $p.attributed_words -or $p.audio_frames -ne 625 -or $p.audio_drops -or $p.window_drops) {
                    throw 'Packaged pipeline validation failed.'
                }
                if ($mode -eq 'cpu' -and ($p.speech_backend -ne 'CPU' -or $p.active_speaker_backend -ne 'CPU' -or $p.detection_backend -ne 'CPU' -or $p.recognition_backend -ne 'CPU')) {
                    throw 'CPU-safe mode did not apply to all models.'
                }
                Write-Host "Replayed $($p.words) words with $($p.speech_backend) and $($p.active_speaker_backend). Saved $($p.saved_segments) segments."
            }
            Write-Host "Verified $mode ($($d.onnx_backend)) from $runFrom"
        }
    }
} finally { $env:ORT_DYLIB_PATH = $savedRuntime }
