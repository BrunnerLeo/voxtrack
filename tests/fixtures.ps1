#requires -Version 7.0
# Explicit benchmark input only. These files are never included in the app.
[CmdletBinding()]
param(
    [string] $Folder = (Join-Path $env:LOCALAPPDATA 'VoxTrackBuild\media'),
    [string] $FFmpeg = 'ffmpeg.exe',
    [switch] $Download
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
foreach ($lang in @('de','en')) {
    $stem = Join-Path $Folder $lang
    & $FFmpeg -nostdin -loglevel error -y -ss 9 -i "$stem.webm" -t 10 -ar 16000 -ac 1 -c:a pcm_s16le "$stem.wav" -t 10 -an -vf 'fps=25,scale=640:360' -f rawvideo -pix_fmt rgb24 "$stem.rgb"
    if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath "$stem.rgb").Length -ne 172800000) { throw "Unexpected $lang fixture." }
}
Write-Host "Use VOXTRACK_FIXTURES=$Folder for replay tests."
