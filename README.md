# VoxTrack

VoxTrack is a native Rust desktop app for local German and English transcription on Windows 11 x64. It aligns microphone audio with the faces in a webcam preview, suggests a speaker for each passage and saves an editable transcript on the computer.

![VoxTrack Studio with Whisper Small ready, camera off and no session open](docs/studio.png)

## First session

1. Open `VoxTrack.exe` from the installed or fully extracted application. For a source checkout, follow the [build instructions](docs/setup.md#build-from-source-on-windows).
2. In **Models**, choose **Whisper Small** and **Set up selected kit**. Review the files, then use **Download models** or **Import folder**. The first download is about 229 MB. Once installed, the models work offline.
3. Get consent to capture audio and video. Choose the microphone, camera and language. **Start preview** opens the camera only. **Start recording** starts transcription. Audio retention and automatic recognition both start off.
4. Click a face to give its current track a label. For future sessions, confirm the participant’s consent, collect four samples and enable **Recognize saved participants**. You can also leave everyone unnamed.
5. Stop and wait for the last lines to save. Review the speaker labels and text in **History**. Export TXT, Markdown, JSON, CSV, SRT or WebVTT.

[Setup and model management](docs/setup.md) · [Data and privacy](docs/privacy.md) · [Troubleshooting](docs/troubleshooting.md)

## How it works

- CPAL captures audio and Rubato resamples it to 16 kHz mono. Voice activity starts overlapping inference windows. Whisper runs on Vulkan or CPU with multilingual Q5 models from Tiny to Large v3 Turbo.
- Windows MediaCapture supplies the preview. YuNet locates faces. The tracker assigns temporary numbers. Light-ASD evaluates synchronized audio and face crops. SFace compares consented profiles locally when recognition is enabled.
- A monotonic timeline assigns words to visible speakers. Light-ASD can highlight two active faces at the same time. Conflicted words remain **Unknown**. **Off-camera** means speech with no convincing active face in an otherwise usable view. There is no voice identification or persistent off-camera speaker ID.
- SQLite stores protected participant records and transcript contents. A retained WAV and exported files are plaintext. The app does not save webcam photos or video. Inference uses no cloud API and requires no Python runtime.

## Validation and limits

The [benchmark report](benchmarks/README.md) records measured latency, model throughput, frontend behavior and endurance on an AMD ThinkPad. The [test guide](tests/README.md) covers reproducible synthetic and licensed inputs. A result on a short clip or controlled composite cannot establish accuracy for a room, person or meeting. Review names and words before sharing a transcript.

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
