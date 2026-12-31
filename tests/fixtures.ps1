#requires -Version 7.0
# Explicit benchmark input only. These files are never included in the app.
[CmdletBinding()]
param(
    [string] $Folder = (Join-Path $env:LOCALAPPDATA 'VoxTrackBuild\media'),
    [string] $FFmpeg = 'ffmpeg.exe',
    [switch] $Download,
    [switch] $Meeting,
    [switch] $ExtraLight,
    [switch] $TestCompetition,
    [switch] $StressCompetition
)
$ErrorActionPreference = 'Stop'
$Folder = [IO.Path]::GetFullPath($Folder)
[IO.Directory]::CreateDirectory($Folder) | Out-Null
function Get-VoxFixture([string] $Name,[string] $Url,[string] $Sha) {
    $file = Join-Path $Folder $Name
    if (-not (Test-Path -LiteralPath $file)) {
        if (-not $Download) { throw "Missing $Name. See tests/README.md and use -Download to fetch licensed fixtures." }
        $tmp = "$file.$([guid]::NewGuid().ToString('N')).part"
        try {
            & curl.exe -fL --retry 3 --proto '=https' --proto-redir '=https' --output $tmp $Url
            if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $tmp).Hash -ne $Sha) { throw "Download or integrity error for $Name" }
            [IO.File]::Move($tmp,$file)
        } finally {
            if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
        }
    }
    if ((Get-FileHash -LiteralPath $file).Hash -ne $Sha) { throw "Unexpected source data for $Name. Check the original file." }
    Write-Host "Verified $Name"
}
Get-VoxFixture 'de.webm' 'https://upload.wikimedia.org/wikipedia/commons/a/ae/Liebich%2C_Stefan.webm' '1B9230F460A6D8B364AF5218BE300610DC6BBD729BF2C5A4E542737735FD9BC0'
Get-VoxFixture 'en.webm' 'https://upload.wikimedia.org/wikipedia/commons/1/1b/2013-08-03_President_Obama%27s_Weekly_Address.webm' 'C1546193F4E442BAB18B054A5CD1E1477151D6E20B2C3C4BD08032ABA5C7761D'
Get-VoxFixture 'astronaut.png' 'https://raw.githubusercontent.com/scikit-image/scikit-image/v0.24.0/skimage/data/astronaut.png' '88431CD9653CCD539741B555FB0A46B61558B301D4110412B5BC28B5E3EA6CB5'
function ConvertTo-VoxFixture([string] $Lang, [int] $Start, [string] $Stem) {
    $source = Join-Path $Folder "$Lang.webm"
    & $FFmpeg -nostdin -loglevel error -y -ss $Start -i $source -t 10 -ar 16000 -ac 1 -c:a pcm_s16le "$stem.wav" -t 10 -an -vf 'fps=25,scale=640:360' -f rawvideo -pix_fmt rgb24 "$stem.rgb"
    if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath "$stem.rgb").Length -ne 172800000) { throw "Unexpected $lang fixture." }
}
foreach ($lang in @('de','en')) {
    ConvertTo-VoxFixture $lang 9 (Join-Path $Folder $lang)
}
# A separate excerpt from the same source, disjoint from the enrollment frames.
ConvertTo-VoxFixture 'en' 125 (Join-Path $Folder 'en-return')
if ($ExtraLight) {
    foreach ($start in 20,36,75) {
        ConvertTo-VoxFixture 'en' $start (Join-Path $Folder "en$start")
    }
}
if ($Meeting) {
    # Two fixed tiles over one minute. Keep the inactive face still. Each
    # soundtrack has its own one-second trailing pause, including at the seam.
    $stem = Join-Path $Folder 'meeting'
    # Rebuild timestamps after padding. Some FFmpeg versions carry the
    # pre-trim end timestamp into a padded sequence and drop frames at the join.
    $filter = @(
        '[0:v]fps=25,scale=640:360,crop=320:360:160:0,trim=end_frame=1200,setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop=300,setpts=N[left]',
        '[1:v]fps=25,scale=640:360,crop=320:360:160:0,trim=end_frame=250,setpts=PTS-STARTPTS,tpad=start_mode=clone:start=1225:stop_mode=clone:stop=25,setpts=N[right]',
        '[left][right]hstack=inputs=2[v]',
        '[0:a]aresample=16000,atrim=end_sample=768000,asetpts=PTS-STARTPTS,apad=whole_len=784000[first]',
        '[1:a]aresample=16000,atrim=end_sample=160000,asetpts=PTS-STARTPTS,apad=whole_len=176000[second]',
        '[first][second]concat=n=2:v=0:a=1[a]'
    ) -join ';'
    & $FFmpeg -nostdin -loglevel error -y -ss 20 -i "$Folder\en.webm" -ss 4 -i "$Folder\de.webm" -filter_complex $filter -map '[a]' -ar 16000 -ac 1 -c:a pcm_s16le "$stem.wav" -map '[v]' -f rawvideo -pix_fmt rgb24 "$stem.rgb"
    if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath "$stem.rgb").Length -ne 1036800000) { throw 'Unexpected meeting fixture.' }
}

Write-Host "Use VOXTRACK_FIXTURES=$Folder for replay tests."

if ($TestCompetition -or $StressCompetition) {
    if (-not $env:VOXTRACK_MODELS) { throw 'Set VOXTRACK_MODELS before running the extra controls.' }
    $previous = $env:VOXTRACK_FIXTURES
    $work = Join-Path ([IO.Path]::GetTempPath()) ('VoxTrack-controls-' + [guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $work
    Push-Location (Join-Path $PSScriptRoot '..')
    try {
        $env:VOXTRACK_FIXTURES = $work
        Copy-Item -LiteralPath (Join-Path $Folder 'astronaut.png') -Destination $work
        # Keep the two slot names for the replay harness. Each row gives
        # left source, offset in seconds, right source and offset in seconds.
        $cases = @(
            @('en', 20, 'de', 4),
            @('en', 36, 'en', 75),
            @('en', 125, 'de', 9)
        )
        if ($StressCompetition) {
            # Same inputs and order as the two reported comparison groups.
            # The repeated pairs check variation on identical excerpts.
            $cases = @(
                @('en', 9, 'en', 75), @('en', 125, 'en', 36),
                @('en', 36, 'en', 75), @('en', 9, 'de', 9),
                @('en', 20, 'de', 4), @('en', 125, 'de', 9),
                @('en', 75, 'en', 125), @('en', 20, 'en', 125),
                @('de', 4, 'en', 125), @('de', 9, 'en', 20),
                @('en', 9, 'en', 75), @('en', 125, 'en', 36),
                @('en', 36, 'en', 75),
                # Six additional pairings.
                @('en', 9, 'en', 36), @('en', 125, 'en', 20),
                @('en', 36, 'de', 4), @('en', 20, 'en', 75),
                @('de', 9, 'en', 36), @('en', 75, 'de', 4)
            )
        }
        $failed = @()
        $index = 0
        foreach ($case in $cases) {
            $index++
            $left, $leftAt, $right, $rightAt = $case
            Write-Host "Case $index of $($cases.Count) · left $left $leftAt s, right $right $rightAt s"
            ConvertTo-VoxFixture $left $leftAt (Join-Path $work 'en')
            ConvertTo-VoxFixture $right $rightAt (Join-Path $work 'de')
            & cargo.exe test --frozen --release -p engine --features vulkan --test scenes -- only_the_soundtrack --ignored --nocapture --test-threads=1
            if ($LASTEXITCODE -ne 0) {
                if (-not $StressCompetition) { throw 'Moving distractor control failed.' }
                $failed += $index
            }
        }
        if ($failed.Count) { throw "Moving distractor checks failed in cases $($failed -join ', ')." }
    } finally {
        Pop-Location
        $env:VOXTRACK_FIXTURES = $previous
        foreach ($name in @('astronaut.png','en.rgb','en.wav','de.rgb','de.wav')) {
            [IO.File]::Delete((Join-Path $work $name))
        }
        [IO.Directory]::Delete($work, $false)
    }
}
