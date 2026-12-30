#requires -Version 7.0
# Explicit optional speech benchmark. See tests/README.md for credits and license.
[CmdletBinding()]
param(
    [string] $Folder = (Join-Path $env:LOCALAPPDATA 'VoxTrackBuild\fleurs'),
    [ValidateSet('dev','test')] [string] $Split = 'dev',
    [switch] $Download
)
$ErrorActionPreference = 'Stop'
$revision = '70bb2e84b976b7e960aa89f1c648e09c59f894dd'
$source = "https://huggingface.co/datasets/google/fleurs/resolve/$revision/data"
$digests = @{
    'de_de-dev.tsv' = '055b6ddecc9ad493d9ead86babe3ebe225148dd3c174fa6f95cb83a4f9586e18'
    'de_de-dev.tar.gz' = '72cac13bbddbddf674d8102a9e7b90a3b1db5d777ed92e88eccc5ae69cb8fc9d'
    'en_us-dev.tsv' = '9d57ee7e91e9d4c92edb39f6bbea668ef8dc2a3ff96eb510d5580b2ad05d17ec'
    'en_us-dev.tar.gz' = '2658fda72f199e12676ecac9415094667a4e14e149b146e568ea00b2a2f0954c'
    'de_de-test.tsv' = '82fab72c58a347345675c238f2492bb997105a4ab45d69e2a2b34ed29082fa97'
    'de_de-test.tar.gz' = 'e86b42dfcdef749926cd92135045f87c25966c09e50d01c401adb04ee7d8628f'
    'en_us-test.tsv' = '74c046239374deeb60fa63f258f907388093a32bcaa3140965f70ef05c79f7ca'
    'en_us-test.tar.gz' = 'd9c2e37b41aacd41bc283554a0a82b5476b36887049774ecb2819dcaaa55a356'
}
$Folder = [IO.Path]::GetFullPath($Folder)
[IO.Directory]::CreateDirectory($Folder) | Out-Null
foreach ($locale in @('de_de','en_us')) {
    foreach ($item in @("$Split.tsv","audio/$Split.tar.gz")) {
        $filename = "$locale-$([IO.Path]::GetFileName($item))"
        $path = Join-Path $Folder $filename
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            if (-not $Download) { throw "Missing $filename. Supply the original files or use -Download." }
            $part = "$path.$([Guid]::NewGuid().ToString('N')).part"
            try {
                & curl.exe -fsSL --proto '=https' --retry 3 --connect-timeout 20 -o $part "$source/$locale/$item"
                if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $part).Hash -ne $digests[$filename]) {
                    throw "Download or checksum failed for $filename"
                }
                Move-Item -LiteralPath $part -Destination $path
            } finally {
                if (Test-Path -LiteralPath $part -PathType Leaf) { Remove-Item -LiteralPath $part }
            }
        }
        if ((Get-FileHash -LiteralPath $path).Hash -ne $digests[$filename]) { throw "Checksum mismatch for $filename" }
    }
    $dest = Join-Path $Folder $locale
    [IO.Directory]::CreateDirectory($dest) | Out-Null
    & tar.exe -xf (Join-Path $Folder "$locale-$Split.tar.gz") -C $dest
    if ($LASTEXITCODE -ne 0) { throw "Could not extract $locale $Split" }
    $tsv = Get-Content -LiteralPath (Join-Path $Folder "$locale-$Split.tsv") -Encoding utf8
    $samples = 0L
    foreach ($row in $tsv) {
        $fields = $row.Split([char]9)
        if ($fields.Length -ne 7 -or $fields[1] -notmatch '^\d+\.wav$' -or
            -not (Test-Path -LiteralPath (Join-Path $dest "$Split\$($fields[1])") -PathType Leaf)) {
            throw "Unexpected metadata or missing file at $locale $Split"
        }
        $samples += [long]$fields[5]
    }
    Write-Host "$locale $Split. $($tsv.Count) source rows, $([Math]::Round($samples / 16000,1)) seconds."
}
