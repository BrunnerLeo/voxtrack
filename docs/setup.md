# Set up VoxTrack

## Windows 11 x64

Use an AVX2-capable x64 computer with an OpenGL-capable display driver. The primary target is the ThinkPad P14s Gen 6 AMD with a Ryzen AI 7 PRO 350 and Radeon 860M. Use a current graphics driver for Vulkan and DirectML. The app does not require the Vulkan SDK, a Python installation, a cloud account or an API key to run.

### Run a Windows package

- **Installer**. Open `VoxTrack-0.1.9-win-x64.msi`. The per-user installation goes under `%LOCALAPPDATA%\Programs\VoxTrack`. The Start menu includes normal and CPU-safe shortcuts.
- **Portable**. Extract the entire ZIP into an application folder you control. Run `VoxTrack.exe`. Keep `VoxTrack-Vulkan.exe` and the supplied DLLs next to it.
- **Integrity**. This build is unsigned. Compare the SHA-256 of the package against a trusted copy of `SHA256SUMS.txt`. PowerShell can show the digest with `Get-FileHash -Algorithm SHA256 .\VoxTrack-0.1.9-win-x64.msi`. Follow your organization’s software installation policy.
- **Data**. Both editions use the current user’s data folder by default. Uninstalling the app leaves that data in place. See [privacy and storage](privacy.md).

The repository contains source and build scripts. Generated packages live under `dist` on the build computer.

### Install the models

Select a speech model in **Studio** and click **Review model files**. You can also open **Models**, click a model name and choose **Review setup**. The review lists the missing files, their licenses and the total download size. Choosing a model alone never starts a download. When the current choice is missing and exactly one speech model is installed, an empty Studio also offers a button to use that model immediately. Use **Download models** for the selected items or **Import folder** for local copies. Canceling keeps files already verified and installed.

![Model selection dialog showing the Small kit, local folder import and download](model-setup.png)

The initial choice is Whisper Small with YuNet for detection, Light-ASD for speaker inference and SFace for voluntary enrollment. The Small kit uses about 233 MB on disk. A temporary copy of each file is verified before installation. You can also install individual entries. Only speech weights are necessary for audio-only sessions.

| ID | Exact filename for folder import | Disk space, decimal MB |
| --- | --- | ---: |
| `tiny` | `ggml-tiny-q5_1.bin` | 32.2 |
| `base` | `ggml-base-q5_1.bin` | 59.7 |
| `small` | `ggml-small-q5_1.bin` | 190.1 |
| `medium` | `ggml-medium-q5_0.bin` | 539.2 |
| `large-v3-turbo` | `ggml-large-v3-turbo-q5_0.bin` | 574.0 |
| `yunet` | `yunet.onnx` | 0.2 |
| `light-asd` | `light-asd.onnx` | 4.1, embedded |
| `sface` | `sface.onnx` | 38.7 |

For offline transfer, copy the exact files from another installation’s `models` folder. Choose the folder containing the files directly. The embedded classifier fills in for an absent `light-asd.onnx`. Folder import makes no network requests. Single-file import accepts another filename if the bytes match. See the [catalog](../models/catalog.json) for the exact revisions, sizes and SHA-256 digests. Other quantizations, English-only weights and arbitrary ONNX graphs are rejected. Remove unused models from **Models** when idle.

### Studio controls

The sidebar opens **Studio** (Ctrl+1), **History** (Ctrl+2), **Participants** (Ctrl+3) and **Models** (Ctrl+4). Press Ctrl+Comma for **Settings**. In a narrow window, **People** opens the participant manager.

Click anywhere on a menu row to choose a value. With the keyboard, focus a field with Tab, press Down to open it and use the arrow keys or type the start of a name. For example, type `base` to find Whisper Base. Enter confirms the highlighted option. Esc cancels. The check mark shows the current choice.

Settings are saved locally. If a preference cannot be written, use **Retry saving settings** after fixing the reported problem. See [help with selections](troubleshooting.md#devices-and-settings).

| Settings tab | What you can change |
| --- | --- |
| Speech | Model, language, speed and accuracy, speech backend |
| Devices | Microphone, camera, resolution and frame rate |
| Recognition | Vision backend, detection frequencies, participant recognition and match threshold |
| Storage | Microphone recording, WAV retention, data location and removal of saved profiles |

### Run a session

1. Get permission from everyone involved. In Windows **Settings → Privacy & security**, allow desktop access to the microphone and, if used, the camera.
2. Select a microphone, camera and language. **Auto-detect** uses multilingual Whisper. Choose **German** or **English** for a known language, especially for short turns. Select **Camera → Audio only** in Studio to run without vision. The previous camera selection is kept under **Settings → Devices**.
3. **Start preview** opens the camera without a microphone or a saved session. Check lighting, framing and face visibility. Automatic camera selection prefers the integrated device. The default request is 1280 × 720 at 30 FPS. The device may provide a nearby supported mode. Changing the camera or its format ends a preview. Choose **Start preview** again when you are ready.
4. **Start recording** starts transcription. Model verification and warm-up run first. A red indicator shows active recording. From another page, click the recording timer to return to Studio. The model, language, microphone and camera shown there stay fixed for that recording. Changes to these preferences in Settings apply to the next session. The input meter shows the incoming level. By default VoxTrack retains the transcript only. Enable **Settings → Storage → Keep microphone recording** before starting if you want playback.
5. For a temporary label, click the face during recording, enter a name and choose **Use name for this track**. **Keep unnamed** suppresses an incorrect name. Preview and recording have separate track lifetimes. Lost or ambiguous tracks can lose temporary labels.
6. For a persistent participant, click a clearly visible face, choose a new or existing profile and confirm consent before **Collect four samples**. Stay in view and turn slightly when prompted. Enable **Recognize saved participants** in **Participants** to match enrolled profiles on later appearances. The manager supports rename, additional samples, disabling and deletion. Hover over a face to see [why a name is missing](troubleshooting.md#when-the-box-stays-but-a-name-disappears).
7. Open **Performance** to inspect actual backends, latency, throughput and drops. Green indicates speaking, blue indicates a recognized person, gray indicates inactive or unnamed, and orange indicates uncertainty. A simultaneous highlight does not split a shared microphone into individual voice recordings.
8. Stop and wait for finalization. Open **History**, search by text, speaker or timestamp, and click a timestamp to navigate. Retained audio can play from that point after recording stops. Click rows to toggle selection or Shift-click for a range. Use **Set speaker** for a batch correction. Double-click to edit a single line.

### Label a single speaker

If one person will speak for the entire recording, choose **One speaker** under the microphone. Type a name. If you have saved participants, **Choose** can fill the field for you. Click **Use for next recording**. Studio shows **Solo** and the name. Click the **×** beside the name to go back to automatic attribution before starting.

This label applies to every word, including interruptions. It works with **Audio only** and clears after one recording. Camera and recognition choices stay as set. To run without camera processing, select **Camera → Audio only**.

### Fix Unknown lines

Hover over **Unknown** or click the speaker label to see [the reason](troubleshooting.md#why-a-line-says-unknown) when available. VoxTrack records this information with new transcripts. Older sessions and labels you set to Unknown yourself have no recorded explanation.

1. Open a transcript in Studio or History and close the search field. Click the **Unknown** count beside the search button. In a narrow panel the button shows a speaker icon and a number.
2. Check the number of selected lines. This action includes only existing **Unknown** lines. It leaves named, numbered and **Off-camera** lines alone. If the rest of the transcript has just one consistent name, the dialog offers it for your review. If several people spoke, cancel and select only the lines that belong together.
3. Edit the label directly or use **Choose** to fill it from your participants or this transcript. **Enter a new label** clears the field. Click **Apply to selection**. The words and timestamps stay intact. Export again if you want a file with the changes.

For a single correction, click the speaker label. To select a range, click the first line’s text and Shift-click the last, then use **Set speaker**. A colored bar connects nearby lines from the same track. Colors repeat, so use the name or number to tell tracks apart. The percentage in **In view** measures speaking activity.
9. **Export** offers six formats. JSON keeps available word-level timing. Editing line text preserves the line interval and clears its old word timings. Speaker corrections preserve word timings. Review the [privacy implications](privacy.md) before sharing.

### Speed and accuracy

Start with **Whisper Small** and **Balanced** on the Radeon 860M. **Low latency** updates partials more often and uses shorter speech windows. All modes keep full encoder context for the saved text. **Higher accuracy** uses longer windows and beam search, which can increase latency considerably.

If one language is used throughout, choose it in advance. On a [64-clip sample](../benchmarks/README.md#model-choice-on-the-development-sample), specifying the language reduced Small’s total decode time from 271 to 157 seconds, with a similar word error rate. Compare [live delay by model](../benchmarks/README.md#live-latency-by-model) before choosing a larger model.

Speech and vision providers are independent. For CPU-only live work try **Tiny** first, then compare Base on your own inputs. The measured Small CPU path can fall far behind. Lowering face detection and active speaker frequency also frees up compute capacity. CPU-safe mode temporarily overrides both provider settings. Restart normally to use the saved choices. Start the next session after changing capture or inference settings.

On the Radeon 860M, check **Performance → Preview · tracking** during speech. If tracking stays below 10 fps while the speech queue is short, try **Settings → Recognition → Face detection frequency → 15 Hz** for the next session. In [four short trials](../benchmarks/README.md#adjusting-the-face-detection-frequency) this delivered 11.04–12.61 detections per second under load. The default is 12 Hz. Watch the queue and dropped video count. Reduce the frequency if transcription starts falling behind.

## Build from source on Windows

Use x64 PowerShell 7 from the repository root. Start with a current Rust stable MSVC toolchain with rustfmt and Clippy, Visual Studio 2022 Desktop development with C++, a Windows SDK, CMake, Ninja, Clang with `libclang.dll` and MSVC redistributable files. Git, `curl.exe` and `tar.exe` must be on the path. Use a short build directory outside the checkout and any synchronized drive.

```powershell
git clone --branch main --single-branch https://github.com/BrunnerLeo/voxtrack.git
Set-Location .\voxtrack
.\scripts\bootstrap.ps1
. .\scripts\env.ps1
cargo build --frozen --release -p voxtrack --features vulkan
& "$env:CARGO_TARGET_DIR\release\voxtrack.exe"
```

On a machine missing the basic toolchain, `.\scripts\bootstrap.ps1 -InstallMissingTools` invokes WinGet and rustup for the necessary installers. Review the script first. System installers may prompt for elevation. For an existing Visual Studio installation add missing SDK or CMake components in Visual Studio Installer. Open a new PowerShell window if tool locations change.

The bootstrap script downloads pinned ONNX Runtime, DirectML, WiX and Vulkan SDK packages under `%LOCALAPPDATA%\VoxTrackBuild`. It checks hashes before extracting build inputs and fetches the locked Rust dependencies. It does not install a GPU driver or any optional model. Rerun with `-Offline` if all inputs are cached. Dot-source `scripts\env.ps1` in each new shell. The default Cargo target directory is `$env:USERPROFILE\vtb` unless `CARGO_TARGET_DIR` is already set. Pass the same `-BuildRoot` and `-TargetDir` to the scripts if using custom paths.

A CPU-only development build can skip the Vulkan SDK and installer tools.

```powershell
.\scripts\bootstrap.ps1 -CpuOnly -SkipInstaller
. .\scripts\env.ps1 -CpuOnly
cargo run --frozen --release -p voxtrack -- --cpu-safe
```

### Package and verify

Run with the full bootstrap environment. The packaging script builds the Vulkan companion, pins its SHA-256 into the CPU launcher, bundles native runtimes and notices, and uses WiX to create the per-user MSI. It verifies ZIP contents, an administrative MSI extraction and non-capturing self-checks before copying outputs to `dist`. This procedure leaves installed applications unchanged.

```powershell
.\scripts\package.ps1
Get-Content .\dist\SHA256SUMS.txt
```

If free space is limited, supply `-FreshOutput -OutputDir C:\Builds\VoxTrack-0.1.9` with a new folder name. The script builds the portable files and both archives directly in that folder, then performs the same extraction and launch checks. It refuses to reuse an existing folder. Treat the output as incomplete until the command succeeds and `SHA256SUMS.txt` is present. The build directory still holds temporary test extractions.

Add `-StreamZip` to avoid writing a second copy of the portable files during verification. The checker reads each ZIP entry and compares its path, length and SHA-256 with the portable folder. It rejects duplicate or unexpected entries and runs the portable checks on those matching files. The MSI still gets a separate administrative extraction and launch checks. Omit the switch to test a full physical ZIP extraction.

On NTFS, pass **-CompressChecks** to keep new extraction folders compressed. The switch leaves previous checks and distributed files alone. Omit it on volumes that do not support compression.

To validate the actual extracted executables with real inference, first prepare the Small kit and the two inputs in the [test guide](../tests/README.md). Then pass `-VerifyKit $env:VOXTRACK_MODELS -VerifyFixtures $env:VOXTRACK_FIXTURES` to `scripts\package.ps1`. This adds an English pipeline replay from the ZIP and a German CPU-safe replay from the MSI. The optional check needs disk space for temporary model copies. It opens no live devices.

To prepare an explicit model kit for another offline computer or the [test suite](../tests/README.md), use a separate folder. The `install` subcommand below performs the selected downloads. `verify` reads local files only.

```powershell
$kit = Join-Path $env:LOCALAPPDATA 'VoxTrackBuild\models'
cargo run --frozen --release -p inference --example models -- install $kit small yunet sface light-asd
cargo run --frozen --release -p inference --example models -- verify $kit small yunet sface light-asd
```

## Linux source build

The CPU configuration passed a Linux x86-64 cross-target Rust check on Windows. The following native path has not been run on Linux. Use a recent stable Rust compiler, a C/C++ toolchain, CMake, Clang and libclang, pkg-config, ALSA and Video4Linux development headers, X11 or Wayland with OpenGL and the desktop file-picker portal. Typical Debian-family packages include `build-essential cmake clang libclang-dev pkg-config libasound2-dev libv4l-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev xdg-desktop-portal`.

Provide the absolute path to a compatible ONNX Runtime CPU shared library supporting API 24 via `ORT_DYLIB_PATH`. Set `VOXTRACK_KEY` using a local secret manager as described in [privacy](privacy.md#linux-key-management) before creating profiles or sessions. Keep that key stable. For the CPU build use `cargo run --locked --release -p voxtrack`. Vulkan additionally requires a Vulkan driver, development headers, shader compiler and `--features vulkan`. DirectML is Windows-only. No Linux installer is provided.
