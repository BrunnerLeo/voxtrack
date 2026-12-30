#requires -Version 7.0
# Create two original, synthetic test utterances with the local Windows voices.
# No sound is sent to the speakers and no capture device is used.
[CmdletBinding()]
param([string] $Folder = (Join-Path $env:LOCALAPPDATA 'VoxTrackBuild\synthetic'))
$ErrorActionPreference = 'Stop'
$Folder = [IO.Path]::GetFullPath($Folder)
[IO.Directory]::CreateDirectory($Folder) | Out-Null
$examples = @(
    @{ Language='de'; Match='Hedda'; Text='Am Montag treffen wir uns im kleinen Besprechungsraum. Bitte bringt die aktuellen Zahlen und den neuen Entwurf mit. Danach entscheiden wir gemeinsam, welche Aufgaben wir noch vor Freitag abschließen können.' },
    @{ Language='en'; Match='Zira'; Text='On Monday we will meet in the small conference room. Please bring the latest figures and a copy of the new plan. Then we can decide which tasks to finish before Friday.' }
)
foreach ($example in $examples) {
    $speaker = New-Object -ComObject SAPI.SpVoice
    $voice = $speaker.GetVoices() | Where-Object { $_.GetDescription() -match $example.Match } | Select-Object -First 1
    if (-not $voice) { throw "Local SAPI voice missing. Install $($example.Match) to run this optional test." }
    $speaker.Voice = $voice
    $stem = Join-Path $Folder ("reference-" + $example.Language)
    $stream = New-Object -ComObject SAPI.SpFileStream
    $stream.Format.Type = 18
    $stream.Open("$stem.wav",3,$false)
    try {
        $speaker.AudioOutputStream = $stream
        $null = $speaker.Speak($example.Text,0)
    } finally { $stream.Close() }
    $pcm = [IO.File]::ReadAllBytes("$stem.wav")
    if ($pcm.Length -lt 32000 -or [BitConverter]::ToInt32($pcm,24) -ne 16000 -or [BitConverter]::ToInt16($pcm,22) -ne 1 -or [BitConverter]::ToInt16($pcm,34) -ne 16) {
        throw 'Expected mono 16 kHz 16-bit PCM.'
    }
    [IO.File]::WriteAllText("$stem.txt",$example.Text,[Text.UTF8Encoding]::new($false))
    Write-Host "$($voice.GetDescription()) saved as $stem.wav"
}
