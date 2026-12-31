# Troubleshooting

## Before a meeting

Install the model kit, disconnect the network if required and check **Studio → Start preview** with permission. The preview has no microphone or saved session. Use a short consented test recording to check language, audio level, speaker labels and **Performance**. Stop and reopen that session in **History**. Delete it if it is no longer needed.

## Startup and models

| Symptom | What to check |
| --- | --- |
| The app cannot start or Windows reports a missing DLL | Extract the whole ZIP again or repair the MSI installation. Keep the two executables, C++ runtime DLLs, DirectML and ONNX Runtime together. Run `VoxTrack.exe`. |
| A GPU driver fails during launch or inference | Use the Start menu CPU safe mode or `VoxTrack.exe --cpu-safe`. Save work before updating display drivers. CPU-safe mode forces both inference providers to CPU and still needs a working display driver for the UI. |
| **Open local storage** appears | Close any other VoxTrack window using the folder. Reconnect removable storage and check write permissions, then use **Try again**. An unused lock file is harmless. Do not remove live database or journal files. **Choose folder** switches to a different local store and leaves the original files in place. |
| Setup cannot reach the model host | Move the [exact files](setup.md#install-the-models) from a connected computer and use **Import folder**. Do not turn off TLS checks. Keep enough free space for both the existing model and its incoming replacement. |
| A model looks installed but fails verification | The list initially checks presence and size. The worker checks the full SHA-256 before use. Remove the affected model and import or download its catalog version again. Use the filenames in the model table for a folder import. |
| No face boxes or speaker scores | Verify YuNet and Light-ASD are installed. Restore the packaged ONNX DLLs. A missing vision model permits reduced functionality. SFace is needed only for enrollment and matching. |

### Non-capturing Windows check

Run in PowerShell from the folder containing the two packaged executables. Each invocation needs a fresh JSON destination. The check runs the bundled audiovisual model on zero audio and constant pixels in a temporary directory. It does not open a camera, microphone, user database or network connection.

```powershell
$out = Join-Path $env:TEMP ("voxtrack-" + [guid]::NewGuid().ToString('N') + ".json")
$app = Start-Process -FilePath .\VoxTrack.exe -ArgumentList ('--self-check "{0}"' -f $out) -WindowStyle Hidden -Wait -PassThru
if ($app.ExitCode -ne 0) { throw "Self-check failed with code $($app.ExitCode)" }
Get-Content -LiteralPath $out
```

A successful report includes the build, architecture, Vulkan device list, ONNX provider and 25 finite probabilities counted under `light_asd_scores`. Repeat with `--cpu-safe --self-check` and a new filename to isolate acceleration. This check enumerates speech hardware. Start an actual test session to validate the selected Whisper weights. A developer shell may override the runtime through `ORT_DYLIB_PATH`. Use a fresh shell for the installed build.

### Full packaged replay for maintainers

After preparing the [licensed inputs](../tests/README.md) and verified Small kit, append `--verify-pipeline "MODEL_FOLDER" "FIXTURE_STEM"` to the self-check arguments. Supply a stem such as `C:\local\test media\en` without an extension. Both the ten-second `.wav` and `.rgb` files must be present. The extended check imports the kit into a temporary directory, runs the normal workers, reloads the committed transcript and reports aggregate timings and counts. Automatic identity recognition and microphone retention stay off. On a normal exit the temporary directory is removed. No transcript text is included in the diagnostic file.

## Devices and settings

- **A choice looks unchanged.** Click the row, or move the highlight with the arrow keys and press Enter. The check mark identifies the current value. Esc closes the menu without applying the highlight. Selecting a model saves the choice. If Studio offers **Use** followed by a model name, that model is already installed. Use **Review model files** or **Models → Review setup** to install missing files.
- **An input says Unavailable.** Reconnect the device and click **Refresh devices** in **Settings**. Under **Devices**, choose the intended input. Devices with the same name have numbered entries. Confirm the right camera with a preview before starting.
- **A choice changed in Settings but Studio still shows a lock.** The current recording keeps its original inputs. Finish it normally before using the new settings. Changing the camera, resolution or frame rate during preview ends that preview.
- **A preference disappears after restart.** Check the footer for **Retry saving settings**. Verify there is space and write access in the default VoxTrack folder, then retry before closing. The preferences file stays in the [default folder](privacy.md) even after a storage change. CPU-safe mode temporarily overrides the saved backends.

## Audio and camera

- **No microphone level.** Choose the correct input and check Windows desktop microphone permission and the hardware mute switch. Some Bluetooth devices switch profiles when the microphone opens. For a known source, select the device explicitly. The default may follow an OS device change.
- **Disconnected input.** The app retries the selected source. Restore the microphone or camera, or stop and start with a different device. Missing audio cannot be recovered. The retained WAV uses silence to align any gap before the next received sample. Reconnecting the camera cancels enrollment and temporary labels for interrupted tracks.
- **Camera blocked or slow.** Check the ThinkPad shutter, camera permission and other apps using the camera. Use a color camera. Try 1280 × 720 at 30 FPS, then 640 × 480. Device negotiation may change the requested mode. In Studio, select **Camera → Audio only** to keep using the microphone.
- **Preview is smooth but tracking is slow.** **Performance → Preview · tracking** reports two different rates. If tracking stays under 10 fps while the speech queue stays short, try a [15 Hz detection frequency](../benchmarks/README.md#adjusting-the-face-detection-frequency) for the next session. Return to 12 Hz or lower if the queue grows or more frames are dropped.
- **Camera preview without active speaker scores.** Preview alone has no audio. Start a session with consent. Allow at least a second of synchronized face crops and speech. Severe darkness, a covered mouth, motion, audio delay or multiple overlapping voices can keep the result uncertain.
- **Missing or incorrect names.** See [what to check when a name disappears](#when-the-box-stays-but-a-name-disappears).
- **Two faces highlighted for one voice.** The model can mistake unrelated mouth movement for speech, especially when people speak in a room with a TV or a remote call. It may show both as active and leave a passage unnamed. Review the saved lines and apply a speaker correction in History.
- **Off-camera or Unknown.** Off-camera means the system heard speech while the visible faces appeared inactive. [Check the reason for an Unknown label](#why-a-line-says-unknown). Choosing a less restrictive face match threshold will not resolve missing speech evidence. For solo dictation, use [One speaker](setup.md#label-a-single-speaker) before recording. For a saved meeting, [review Unknown lines](setup.md#fix-unknown-lines).
- **Check the cause.** During a recording, open **Performance**. The word counts reflect the automatic decisions at save time. **Missing** includes audio-only speech or insufficient usable video. **Competing** indicates ambiguity. **Weak** means the available speech scores did not support assignment. If **Active speaker** is off in automatic mode, check the camera and Light-ASD under Models. A nearby speech count is already included in the visible count.
- **Quiet voices lose labels.** **Performance → Quiet voice adjustment** appears when VoxTrack has raised the level for the speaker model. Each check covers one face in a short audio window. If this happens often and **Weak** stays high, check the selected microphone and move it closer. The adjustment leaves your microphone settings, speech decoder input and saved audio unchanged. It cannot recover an obscured face or separate overlapping voices.

## When the box stays but a name disappears

The box means VoxTrack is tracking a face. A saved name needs two clear matches. Hover over the box or its label for details. In **Participants**, check that **Recognize saved participants** and the individual profile are both enabled.

| Preview label | What to do |
| --- | --- |
| Checking… | Keep your face in view while the camera gets a second clear match. |
| Check light | Try soft light in front of you. Avoid a bright window behind you. |
| Move closer | Face the lens with your whole face in the frame. |
| No match | For a saved participant, click the face and choose the existing profile. With renewed consent, add four samples at your usual distance. Turn slightly as prompted. If several profiles look similar, choose the correct participant manually. |
| Check model | Open **Models** and check SFace. Restore the packaged inference files if necessary. |

Start in clear light so VoxTrack can confirm your name. If the room gets dimmer while you stay in view, VoxTrack can keep your name when the original and brightened views both match. This extra check runs with one face in view, even while speech processing is busy. It cannot introduce a name. If the box already says **Check light**, try turning toward a lamp so the camera gets a clear view again.

For a temporary correction, click the face and choose **Use name for this track**. It applies while that track stays visible. If an automatic match is wrong, choose **Keep unnamed** or supply the right name. Existing transcript lines can be edited in History.

**Speech** on the preview is the estimated speaking activity. Even a clearly recognized face can be a silent listener. Check [why a line says Unknown](#why-a-line-says-unknown) before changing recognition settings. Lowering the face threshold can admit incorrect names.

On a Radeon 860M with Vulkan speech, leave **Settings → Recognition → Vision backend** on **Automatic**. During recording, **Performance** should show CPU for detection and name checks. Speaking activity can still use DirectML. Preview can show different providers because it runs without speech decoding.

**Performance → Name checks** shows how many comparisons ran sooner than the ordinary interval. **Matches kept** appears when a fresh check on a temporary crop supported the same participant during dim light or motion. Both counts refer to checks in the current run. They do not measure accuracy.

## Why a line says Unknown

Hover over the label or click it to see the explanation. The same explanation appears when you select several lines with the same cause. A reason describes the evidence available when the words were saved. It cannot say exactly what happened in the room.

| Label | What to check |
| --- | --- |
| Audio only | The camera was disabled. Choose **One speaker** before a solo recording, or turn the camera on for automatic speaker matching. |
| Limited evidence | There was too little synchronized speech and video. Check the microphone meter, camera view, lighting and any interruptions. |
| Weak match | The visible activity did not match the audio closely enough. Keep your mouth in frame and check the microphone level. |
| Conflicting signals | More than one face may be active, or identity evidence may disagree. Review the turn before entering a name. |
| Multiple reasons | The words or selected lines have different causes. Inspect individual lines. |

A manually cleared label and a session recorded before this feature have no recorded reason. A plain text export contains only the usual times, labels and text. JSON can include the optional reason. A correction removes it.

## Slow transcription

VoxTrack keeps up to 64 final speech windows in memory and limits their allocated audio buffers to 16 MiB in total. Overlapping audio counts each time it is queued. A pause can produce a short window, so the queue depth does not translate to a fixed number of seconds. The oldest waiting speech takes priority when the queue fills. Stopping normally lets the decoder finish the accepted work. Sustained overload can still lose speech, and after a delay of more than three minutes the matching video evidence may have expired.

**Transcript catching up** means speech is waiting for the decoder. Stop normally and let VoxTrack finish the queue. **Speech window lost** means some speech could not be processed. Review the saved lines for gaps. The **Performance** panel shows the current and peak queue, the number of overlapping jobs merged to catch up and separate counts for dropped audio, video and speech.

1. Inspect **Performance**. The first partial and first final include the wait for speech after capture starts. Window lag runs from the last sample in a window to the worker’s update. Saved word lag includes waiting for context, inference and autosave. The p50 and p95 figures are upper bounds for the median and 95th percentile in 100 ms bins. They use the maximum for events over 30 s. The real-time factor compares the most recent decode with that window’s duration. Repeated partials and overlap add work.
2. Watch queue depth over several turns. A persistent increase means useful work is falling behind. The app sheds preview and inference work first. Dropped audio or a full speech queue means content could be missing. Review any retained audio before relying on the transcript.
3. Pick **Tiny** for live use on CPU. Compare Base if the queue stays short. On the test machine Small on CPU took 24.11 seconds after stopping to finish a ten-second English clip. Try **Balanced** with Vulkan on the Radeon 860M. Lower face detection and active speaker frequencies before giving up the camera. If GPU contention increases, compare CPU vision with Vulkan speech. Close other compute-intensive tasks.
4. For short or mixed-language turns, first try the known language. A longer context or a larger speech model can improve results at the cost of latency. Consult the [benchmark report](../benchmarks/README.md) for measurements and test limitations.

## Playback, editing and storage

Playback requires a completed session, an existing retained WAV and an available default output device. Playback is disabled during microphone capture. Old recordings can expire independently of text. Editing a line removes stale word timestamps from that line. JSON preserves word details elsewhere.

In **History**, **Check audio** flags a completed session with a microphone outage, an audio timing or loss event, a dropped speech window or an incomplete WAV. Open the session to see counts. An audio timing warning alone does not establish missing words. Repeated connection attempts during one outage count once. Sessions saved before these counts were introduced have no final capture report.

Before a long session, check the laptop’s power, sleep settings and available storage. VoxTrack does not change Windows power settings. Sleep or a reboot can interrupt capture.

If a session stopped unexpectedly, look in **History** for committed lines. In-progress partial text can be lost. If autosave reports an error, check disk space and permissions before starting another recording. Protected records need their original account or Linux key. **Do not reset or replace a missing key to try to recover existing records.** See [privacy](privacy.md).

## Build failures

Use [PowerShell 7 and the documented toolchain](setup.md#build-from-source-on-windows). Dot-source `scripts/env.ps1` in the same shell as Cargo. A short `-TargetDir` helps MSVC and Ninja avoid long-file-name errors. If `--frozen` reports a missing crate, run the bootstrap fetch once with connectivity. The first Vulkan build compiles many shaders. Leave CPU and memory headroom. The checked-in CMake helper guards a duplicated shader include in Cargo’s temporary build tree. Do not patch the global Cargo registry.

For a reproducible report, include the app version, provider names, model ID, mode, device types, queue counts and non-sensitive errors. Omit participant names, recordings, transcripts, screenshots of meetings, database files and secrets.
