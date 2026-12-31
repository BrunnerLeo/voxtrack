# VoxTrack

VoxTrack is a native Rust desktop app for local German and English transcription on Windows 11 x64. It aligns microphone audio with the faces in a webcam preview, suggests a speaker for each passage and saves an editable transcript on the computer.

![VoxTrack Studio with Whisper Small ready, camera off and no session open](docs/studio.png)

## First session

1. Open `VoxTrack.exe` from the installed or fully extracted application. For a source checkout, follow the [build instructions](docs/setup.md#build-from-source-on-windows).
2. In **Models**, select the **Whisper Small** row and click **Review setup**. Review the files, then use **Download models** or **Import folder**. The first download is about 229 MB. Once installed, the models work offline.
3. Get consent to capture audio and video. In **Studio**, choose the microphone, camera and language. For voice alone, select **Audio only** under Camera. **Start preview** opens the camera only. **Start recording** starts transcription. Audio retention and automatic recognition both start off.
4. Click a face to give its current track a label. For future sessions, confirm the participant’s consent, collect four samples and enable **Recognize saved participants**. You can also leave everyone unnamed.
5. Stop and wait for the last lines to save. Review the speaker labels and text in **History**. Export TXT, Markdown, JSON, CSV, SRT or WebVTT.

For solo recording, select [**One speaker**](docs/setup.md#label-a-single-speaker) before starting. To fix a saved transcript, click the [**Unknown** count](docs/setup.md#fix-unknown-lines) and confirm a label for those lines. Hover over an automatic **Unknown** label in a new recording to see [why VoxTrack held it back](docs/troubleshooting.md#why-a-line-says-unknown).

If the box stays but your name disappears, hover over the face to see [what to check](docs/troubleshooting.md#when-the-box-stays-but-a-name-disappears). Start in clear light. If it fades, VoxTrack can recheck both the original and brightened views before keeping a name. The **Speech** percentage measures speaking activity.

On a Radeon 860M, leave **Settings → Recognition → Vision backend** on **Automatic**. During Vulkan speech decoding, the CPU then checks faces and names while DirectML can still score speaking activity. See [the shared GPU measurements](benchmarks/README.md#face-tracking-during-vulkan-speech-in-018).

If quiet speech loses its speaker label, check **Performance → Quiet voice adjustment**. VoxTrack can raise the level of quiet speech for the speaker model. The microphone, speech decoder and saved WAV keep the original signal. See the [quiet speech checks](benchmarks/README.md#quiet-speech-in-012).

[Studio controls and shortcuts](docs/setup.md#studio-controls) · [Setup and model management](docs/setup.md) · [Data and privacy](docs/privacy.md) · [Troubleshooting](docs/troubleshooting.md)

## How it works

- CPAL captures audio and Rubato resamples it to 16 kHz mono. Voice activity starts overlapping inference windows. Whisper runs on Vulkan or CPU with multilingual Q5 models from Tiny to Large v3 Turbo.
- Windows MediaCapture supplies the preview. YuNet locates faces. The tracker assigns temporary numbers. Light-ASD evaluates synchronized audio and face crops. SFace compares consented profiles locally when recognition is enabled.
- A monotonic timeline assigns words to visible speakers. Light-ASD can highlight two active faces at the same time. Conflicted words remain **Unknown**. **Off-camera** means speech with no convincing active face in an otherwise usable view. There is no voice identification or persistent off-camera speaker ID.
- SQLite stores protected participant records and transcript contents. A retained WAV and exported files are plaintext. The app does not save webcam photos or video. Inference uses no cloud API and requires no Python runtime.

## Validation and limits

On a ThinkPad P14s Gen 6 with Radeon 860M, **Whisper Small Q5 in Balanced mode** took 1.65–6.56 seconds to prepare across four ten-second replays. The first partial appeared 1.28–1.69 seconds after capture began and the first line was saved after 3.45–4.03 seconds. Word error rates on 1,509 held-out read-speech recordings were 18.13% for German and 9.63% for US English. Compare [live latency](benchmarks/README.md#live-latency-by-model) and [word error rates](benchmarks/README.md#model-choice-on-the-development-sample) before choosing a larger model.

Both [two-hour replays](benchmarks/README.md#latency-and-memory-over-time) completed with no lost audio or final speech windows. The German replay averaged 9.83 detections/s with the default 12 Hz request. A [bilingual test with two visible speakers](benchmarks/README.md#two-people-over-120-minutes) averaged 10.92 detections/s in Low latency mode with a 15 Hz request. If tracking falls below 10 fps, see the [frequency comparison](benchmarks/README.md#adjusting-the-face-detection-frequency).

Both tests used repeated licensed media. The [benchmark report](benchmarks/README.md) and [test guide](tests/README.md) explain the measurements and their limits. Speakers can be missed or mislabeled, especially when two mouths move at once. Review names and words before sharing a transcript.

The Windows build targets an AVX2-capable x64 CPU. It can select Vulkan for Whisper and DirectML for vision independently. CPU fallback is available. Ryzen AI NPU execution is not implemented. Linux is a secondary source-build target.

## Repository

| Area | Contents |
| --- | --- |
| [Desktop](apps/desktop) | egui Studio, Participants, Models, History, Settings, diagnostics and CPU-safe startup |
| [Engine](crates/engine) | Coordinated capture, inference workers, autosave, overload handling and shutdown |
| [Core crates](crates) | Audio, video, ASR, tracking, recognition, active speaker, synchronization, stores and inference |
| [Models](models) | File hashes, sources, license notices and bundled Light-ASD graph |
| [Exporter](tools/light-asd) | Separate maintainer workflow for reproducing the ONNX graph |
| [Scripts](scripts) | Verified dependencies, Windows release builds, packaging and extraction tests |

Read the [architecture](docs/architecture.md), [dependency and model notes](docs/dependencies.md) and [development log](PROGRESS.md) for implementation choices and open issues. The Windows builds are unsigned. Source control excludes generated packages, private recordings, profiles, test clips and downloaded weights.
