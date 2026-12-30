# VoxTrack verification

The default Rust tests use synthetic signals, temporary databases and evidence tables. They never open a camera or microphone. Start in the repository root with the [build environment](../docs/setup.md) prepared.

```powershell
. .\scripts\env.ps1
cargo fmt --all -- --check
cargo clippy --frozen --workspace --release --all-targets --features vulkan,voxtrack/qa -- -D warnings
cargo test --frozen --workspace --release --features vulkan
cargo test --frozen --workspace --release
```

The additional ignored tests in [scenes.rs](scenes.rs) exercise real, pinned models with specific licensed inputs. They require a separate, explicit invocation. Avoid using personal clips for these tests. The script below uses a local copy of FFmpeg for fixture preparation. The Windows application does not require FFmpeg.

```powershell
$env:VOXTRACK_MODELS = "$env:LOCALAPPDATA\VoxTrackBuild\models"
$env:VOXTRACK_FIXTURES = "$env:LOCALAPPDATA\VoxTrackBuild\media"
.\tests\fixtures.ps1 -Folder $env:VOXTRACK_FIXTURES -Download -FFmpeg ffmpeg.exe
cargo run --frozen --release -p inference --example models -- install $env:VOXTRACK_MODELS small yunet sface light-asd
cargo test --frozen --release -p engine --features vulkan --test scenes -- --ignored --nocapture --test-threads=1
.\tests\desktop.ps1
.\tests\desktop.ps1 -Compact
```

Use a dedicated fixture directory. The script checks source hashes, then regenerates `en.rgb`, `en.wav`, `de.rgb` and `de.wav` there. Omit `-Download` when the originals are already present. The published video sources are trimmed from 9 to 19 seconds, converted to RGB24 at 640×360 and 25 FPS, and paired with 16 kHz mono PCM. Test composites use crops, frozen frames, different lighting, digital silence, generated white noise, alternating audio and a two-input mix. Composites and test identities live in temporary directories. The scripts do not publish audio, video, screenshots, names or embeddings.

## Inputs and credits

- German video by Marc Rudnick, with video credits to Marc Rudnick and Manuel Schneider for Wiki Loves Parliaments. [Liebich, Stefan, Bundestag 2014](https://commons.wikimedia.org/wiki/File:Liebich,_Stefan.webm) provides the full credits and the author's [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) license option.
- English video from the White House. [Weekly address of August 3, 2013](https://commons.wikimedia.org/wiki/File:2013-08-03_President_Obama%27s_Weekly_Address.webm) is listed as a US federal public-domain work.
- The [scikit-image astronaut fixture](https://scikit-image.org/docs/stable/api/skimage.data.html#skimage.data.astronaut) is a public-domain NASA photograph. It serves as a static distractor and a numerical provider comparison.

## What the tests check

- A temporary gallery exercises an explicit consent rejection, four-sample enrollment, additional samples, recognition in a fresh engine, disabled recognition, a different unseen subject, a renamed participant, WAV alignment and deletion. This is a functional test of the matching pipeline. No population error rate follows from a same-source match.
- Two speakers alternate at five seconds. A three-person scene adds a stationary distractor. Another scene overlays simultaneous speech. Monitor polls verify activation, identity rejection and uncertainty. The source clips contain changing facial visibility. Polls are correlated and should not be treated as independent labels.
- Off-camera speech requires usable visual evidence. Dark frames must yield unknown attribution. Silent mouth movement and synthetic noise must produce no final text or highlighted speakers.
- The QA build injects egui events into its own window, imports a selected kit from disk and transitions from preview to recording. It exercises temporary naming, the performance dialog, autosave, history, selection, editing, search and export options. The script prints the location of local screenshots, model copies, test database and `result.json`. Keep this folder private and discard it after inspection. Use `-StaticOnly` for setup pages without model files. `-Cpu` runs a CPU build. The QA feature is excluded from distribution.
- See [benchmarks](../benchmarks/README.md) for timings and a real-time endurance run. Capture hardware must only be exercised with permission. The optional device-check example requires an explicit consent flag and is not part of the automatic suite.
