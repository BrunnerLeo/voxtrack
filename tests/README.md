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
.\tests\desktop.ps1 -Compact -Profiles
.\tests\desktop.ps1 -Selectors
.\tests\desktop.ps1 -Compact -Selectors
```

Use a dedicated fixture directory. The script checks source hashes, then regenerates `en.rgb`, `en.wav`, `de.rgb`, `de.wav`, `en-return.rgb` and `en-return.wav` there. The three pairs together use about 519 MB. Omit `-Download` when the originals are already present. The main extracts use seconds 9–19 of the published sources. The returning participant test uses seconds 125–135 of the English video. All three are converted to RGB24 at 640×360 and 25 FPS, and paired with 16 kHz mono PCM. Test composites use crops, frozen frames, different lighting, digital silence, generated white noise, alternating audio and a two-input mix. The standard scene composites and test identities live in temporary directories. The optional one-minute benchmark composite stays in the dedicated fixture directory. The scripts do not publish audio, video, screenshots, names or embeddings.

## Inputs and credits

- German video by Marc Rudnick, with video credits to Marc Rudnick and Manuel Schneider for Wiki Loves Parliaments. [Liebich, Stefan, Bundestag 2014](https://commons.wikimedia.org/wiki/File:Liebich,_Stefan.webm) provides the full credits and the author's [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) license option.
- English video from the White House. [Weekly address of August 3, 2013](https://commons.wikimedia.org/wiki/File:2013-08-03_President_Obama%27s_Weekly_Address.webm) is listed as a US federal public-domain work.
- The [scikit-image astronaut fixture](https://scikit-image.org/docs/stable/api/skimage.data.html#skimage.data.astronaut) is a public-domain NASA photograph. It serves as a static distractor and a numerical provider comparison.

## What the tests check

- `-Selectors` runs two separate desktop processes. The first selects microphone, camera, resolution, frame rate, model, language, transcription mode, available backends, detection rates, retention and export format. It exercises trackpad movement, a late install result, a save failure and retry, sidebar shortcuts, a model row and keyboard selection. The second checks the saved choices against the same isolated settings file. The device list is supplied by the test. This mode avoids physical capture, model downloads, and the normal storage folder. Check `reopened/result.json` for `restart_verified`.

- Desktop replay selects an uninstalled model and switches back using the installed alternative without downloading or capturing. It changes language during preview and again during recording, checks that the active session keeps its language, returns via the timer, and corrects speakers through the picker. With `-Profiles`, changing the enrollment target clears consent. Changing camera format in Settings ends preview without creating a session. The review flow marks a line Unknown, opens the batch action and compares every saved line with its previous state. The profile flow also clears a pending name, starts a labeled audio-only recording, reloads it and checks for leaked names in preferences. A third recording runs with the camera off and no label. It checks that every stored line reports audio-only input, the batch dialog starts empty and canceling it leaves the saved explanations intact.

- A temporary gallery exercises an explicit consent rejection, four-sample enrollment, additional samples, recognition in a fresh engine, disabled recognition, a different unseen subject, a renamed participant, WAV alignment and deletion. This is a functional test of the matching pipeline. No population error rate follows from a same-source match.
- The silent-listener control repeats one frame of an enrolled participant while unrelated speech plays from another source. It runs at the original level and again at 1/64 amplitude. Each run needs positive face matches and transcribed words. Neither may assign a word to the listener. The quiet run must exercise the level adjustment.
- The restart control enrolls a participant on the first English excerpt. A fresh test process copies the closed, protected test database into its own temporary directory. It compares a later, non-overlapping excerpt of that person with the other subject in the same frame. The test checks both live identity matches and saved words, clears the gallery copy and runs a new negative preview. The two appearances come from the same source video. Different lighting, days or cameras are outside this control.
- Two speakers alternate at five seconds. A three-person scene adds a stationary distractor. Another scene overlays simultaneous speech. Monitor polls verify activation, identity rejection and uncertainty. For the alternating scenes, the test also compares committed words to each visual track’s tile in stable time intervals. It omits the first 1.35 s and the handover interval from 4.9 to 6.2 s. A longer test plays the entire English input, one second of silence and the entire German input. Its scoring omits the first 1.35 s and the handover interval from 9.9 to 12.2 s. It requires at least five correctly attributed words per side and no wrong-side words in the scored intervals. The source clips contain changing facial visibility. Polls are correlated and should not be treated as independent labels.
- A harder control shows the same two moving tiles twice, changing only the soundtrack. During the first turn only English is audible. During the second only German is audible. It uses the same scoring intervals as the longer frozen-tile test. A highlighted face can be a false positive even if the corresponding words are saved as **Unknown**. The test reports live highlights separately from committed labels.
- Off-camera speech requires usable visual evidence. Dark frames must yield unknown attribution. Silent mouth movement and synthetic noise must produce no final text or highlighted speakers. A separate control divides English PCM samples by 64. It requires the adjustment to run and at least three quarters of the words to receive a visible track. It compares every sample in the retained WAV against the quiet input. Low-level white noise must produce no words or active highlights.
- A test-only SQLite trigger in a temporary directory deliberately fails the second speech write. It checks interruption status, preservation of the first batch and successful use after the trigger is removed.
- The QA build injects egui events into its own window, imports a selected kit from disk and transitions from preview to recording. It exercises temporary naming, the performance dialog, autosave, history, selection, editing, search and export options. The script prints the location of local screenshots, model copies, test database and `result.json`. Keep this folder private and discard it after inspection. Use `-StaticOnly` for setup pages without model files. `-Cpu` runs a CPU build with a longer replay so that speech can finalize before face interaction. `-Profiles` adds the participant manager workflow using the same licensed video in an isolated directory. The test drives the consent controls with a fixture name, checks that changing this name clears consent, enrolls four samples, renames, disables and re-enables recognition, recognizes the profile in a fresh preview, appends four new samples and verifies deletion. A successful profile test reports `gallery_verified` as true. The QA feature is excluded from distribution.
- See [benchmarks](../benchmarks/README.md) for timings and two real-time endurance runs. Verify the [published measurements](../benchmarks/README.md#test-environment) locally with `pwsh -NoProfile -File .\benchmarks\check-report.ps1`. Capture hardware must only be exercised with permission. The optional device-check example requires an explicit consent flag and is not part of the automatic suite.

### Longer recording with a saved name

Optionally extend the dim-preview check into one continuous recording of the same prepared ten-second excerpt. The test reopens the temporary enrollment, uses fixed English and Higher accuracy at 12 Hz detection and 10 Hz speaker scoring, then checks the session after reopening it. It does not open capture devices or use the desktop gallery.

```powershell
$env:VOXTRACK_TEST_RETURN_REPEATS = '3'
cargo test --frozen --release -p engine --features vulkan --test scenes -- live_name_survives_dim_bursts_but_clears_on_opt_out --exact --ignored --nocapture --test-threads=1
$env:VOXTRACK_TEST_RETURN_REPEATS = $null
```

Choose 1 to 720 passes. At 720 the recording lasts two hours. Allow extra time for setup, preview and speech finalization. With the variable absent, the original preview test stops after checking opt-out and re-enabling the profile.

The [recorder check](saved_return.rs) counts distinct sampled face timestamps with exactly one unambiguous face. It reports names over visible observations and the dim subset separately. A loss is a transition from named to unnamed on the same continuously observed track. Losing the box or a change of track resets this comparison. The `assigned` fraction counts saved words carrying the test profile, while `visual` also includes anonymous tracks. Video skips include both frames and queued speaker checks superseded by newer work. Repeating one person tests continuity and stability. Use the other-person, silent-listener and competing-face cases to check incorrect matches.

## Tracking with a shared graphics processor

After preparing the fixtures and models above, run the focused recording check with the same build environment. The test enrolls the English fixture in a temporary gallery and plays two scenes with short speaker changes and two or three visible faces. No camera or microphone is opened.

```powershell
$env:VOXTRACK_TEST_FACE_BACKEND = 'auto'
cargo test --frozen --release -p engine --features vulkan --test scenes -- saved_name_and_short_turns_with_a_shared_gpu --exact --ignored --nocapture --test-threads=1
```

On a Radeon 860M used by Vulkan speech, check for CPU detection and encoding. The speaker model can still run on DirectML. The command reports named appearances over distinct sampled face timestamps after warm-up, false names, saved words assigned to each speaker outside the handover intervals, withheld words, live highlights and skipped video work. Each scene requires the enrolled person to keep their name in more than half the observations, no transfer of the name, correct live activity and at least one saved word per speaker with no incorrect assignments. The second speaker is visible for only about one second of the scored turn. Report failures under load as well as successful runs.

For a comparison, repeat with `directml` or `cpu` in the same variable. These settings request the chosen provider for all vision models in this test. Check the actual providers in the output, since fallback is possible. Clear the variable after testing.

## Face name continuity

With the licensed fixtures and verified vision models above, run the direct comparison and the live preview control. They use no physical devices or personal profiles.

```powershell
$env:VOXTRACK_TEST_VISION = 'cpu'
cargo run --frozen --release -p engine --example continuity
$env:VOXTRACK_TEST_VISION = 'auto'
cargo run --frozen --release -p engine --example continuity
Remove-Item Env:VOXTRACK_TEST_VISION
cargo test --frozen --release -p engine --features vulkan --test scenes -- live_name_survives_dim_bursts_but_clears_on_opt_out --ignored --exact --nocapture
```

[The comparison](../crates/engine/examples/continuity.rs) enrolls from the first English excerpt and measures a later, non-overlapping excerpt plus the other person from the German fixture. Each side uses the same detections, track IDs, samples and threshold. The reference reproduces the 0.1.6 recognition cadence with the original quality check. The new path uses the live recognition code. Each row counts visible, unambiguous detections, named detections, transitions from a name to a temporary label, and the time of the first match. See the [measurements and limitations](../benchmarks/README.md#face-name-continuity-in-017).

A two-profile control enrolls from the first half of each source, switches twice on the same track using separate video frames, and checks both the initial withholding and the identity on subsequent comparisons. The rejection controls deliberately reuse a previously confirmed track for a different person, a disabled profile and two identical profiles. The first due comparison and two later comparisons must all withhold the name. The separate integration test uses a temporary enrollment, the preview worker, two changes to recognition permissions and re-enabling. It checks clearance, reacquisition and the unchanged number of stored samples. The test only writes licensed fixture data in its temporary folder.

The steady-light trials hold the image at 22% brightness from 1.8 seconds onward. One variant adds deterministic noise of up to 3.5 intensity levels before rounding. Two more start in dim light or reduce brightness to 14%. Counts cover only the last 8.2 seconds. The extra rejection cases present a different face, a disabled profile and a duplicate after repeated matches in dim light. They must all clear the name on the first new comparison.

For three additional non-overlapping views of the same participant, prepare the licensed input with the fixtures script’s **-ExtraLight** option. It also converts excerpts starting at 20, 36 and 75 seconds. Set **VOXTRACK_TEST_EXTRA_LIGHT** to **yes** while running the example above, then clear it. These are controlled changes to existing video. They do not measure error rates across people or real cameras.

The separate **saved_profile_during_sustained_dim_light** recording test uses the same prepared later clip. It checks the name on the live box, the words attributed to the test profile, the reopened session, and the number of enrollment samples. The on-screen count and the saved-word count have different denominators. For a longer run, set **VOXTRACK_TEST_STEADY_REPEATS** to 1 through 720. Clear the variable after testing.

~~~powershell
cargo test --frozen --release -p engine --features vulkan --test scenes -- saved_profile_during_sustained_dim_light --exact --ignored --nocapture --test-threads=1
~~~

## Extra competing-mouth controls

The standard suite includes a 21-second test with two moving tiles. The extra command below checks three other pairings. Run it with the same model and fixture settings as above. It verifies the original media, refreshes the standard 9–19 s extracts, makes a temporary pair of inputs for each case and runs only the competition test. No further download is needed. It needs about 750 MB of temporary storage while scoring a composite.

```powershell
.\tests\fixtures.ps1 -Folder $env:VOXTRACK_FIXTURES -FFmpeg ffmpeg.exe -TestCompetition
```

| Left excerpt (seconds) | Right excerpt (seconds) |
| --- | --- |
| English 20–30 | German 4–14 |
| English 36–46 | English 75–85 |
| English 125–135 | German 9–19 |

The second case deliberately shows the same person twice at different times. The slots keep their original filenames. Every case plays the left audio, pauses for a second, then repeats the moving tiles with only the right audio. It excludes the first 1.35 s and the handover from 9.9 to 12.2 s, requires at least twelve scored words, forbids wrong-side labels, and counts unassigned or unobserved tracks separately. The silent side must be highlighted in less than a quarter of stable monitor polls and highlighted alone in less than 5%. An ambiguous clip can pass with all words withheld. Positive coverage is required separately for ordinary turn taking. These related excerpts are development controls, not an independent population benchmark.

Use `-StressCompetition` in place of `-TestCompetition` for the [longer comparison](../benchmarks/README.md#competing-faces-in-013). It runs 19 replays, including repeated pairs. The [fixture script](fixtures.ps1) lists each source and second offset in playback order. The first 13 cases and the final six pairings match the two reported groups. The script runs the current decision rule and reports fresh results, which can vary with timing. It attempts all 19 controls and reports the case numbers that failed the motion or speaker criteria. A nonzero exit is a failure even if all other cases passed.

## Repeated two-person session

The `-Meeting` option adds `meeting.wav` and `meeting.rgb` to the dedicated fixture folder, using about 1.04 GB. The normal controls above still use their ten-second extracts. This longer fixture uses the same credited sources and leaves the listener's tile still. Each minute it plays 48 seconds of English on the left (source 20–68 s), waits one second, plays ten seconds of German on the right (source 4–14 s) and waits one second. The camera input is a single 640 × 360 view at 25 FPS.

```powershell
.\tests\fixtures.ps1 -Folder $env:VOXTRACK_FIXTURES -FFmpeg ffmpeg.exe -Meeting
cargo test --frozen --release -p engine --example replay
.\benchmarks\run.ps1 -Suite Meeting -Vision gpu -Mode fast -Repeats 1
```

For two hours of continuous real-time load, use `-Repeats 120`. Each minute must deliver 3,750 audio blocks and 1,500 video frames. The [scorer](../benchmarks/turns.rs) observes temporary track positions during recording. It scores saved words by midpoint in [1.35, 47.90) seconds on the left and [50.20, 58.90) seconds on the right, excluding turn boundaries. Each stable word has one outcome. A track confined to a single tile is correct or on the wrong side. A track seen on both sides is unsafe. A track absent from the polls is unobserved. A word with no track is withheld. The report also counts the minutes in which each side received any words and at least one correct label. These are counts of the engine’s recognized words, without a reference transcript or a check for missed speech.

The runner requires observations on both sides, at least one correct label on each side, complete word accounting, complete capture and normal shutdown. Inspect all outcomes, including errors. A completed load test alone cannot establish attribution accuracy. Repeated inputs are correlated. Independent speakers, interruptions and listener movement would change the task.

## Speaker checks with a fixed speech language

The replay executable accepts **VOXTRACK_TEST_LANGUAGE** (`de`, `en`, or `auto`) and **VOXTRACK_TEST_SPEAKER_HZ** (an integer from 1 to 12) independently of face detection frequency. The defaults are automatic language detection and 5 Hz. These settings are isolated from the desktop and use the same validation for timing. The report includes the selected language and requested speaker frequency.

To compare modes with the [licensed fixtures](#what-the-tests-check), set `VOXTRACK_MODELS` and `VOXTRACK_FIXTURES` as above and supply the verified Large V3 Turbo model. Use a fresh build shell.

```powershell
cargo build --frozen --release -p engine --example replay --features vulkan
$program = Join-Path $env:CARGO_TARGET_DIR 'release\examples\replay.exe'
$stem = Join-Path $env:VOXTRACK_FIXTURES 'de'
$previousLanguage = $env:VOXTRACK_TEST_LANGUAGE
$previousRate = $env:VOXTRACK_TEST_SPEAKER_HZ
try {
    $env:VOXTRACK_TEST_LANGUAGE = 'de'
    $env:VOXTRACK_TEST_SPEAKER_HZ = '10'
    foreach ($mode in 'accurate','balanced','balanced','accurate') {
        & $program $stem large-v3-turbo 1 $mode
        if ($LASTEXITCODE) { throw 'Replay failed' }
    }
} finally {
    $env:VOXTRACK_TEST_LANGUAGE = $previousLanguage
    $env:VOXTRACK_TEST_SPEAKER_HZ = $previousRate
}
```

Compare first saved line, drain time, missing audio and word assignments. `contextual_words` is a subset of `visual_words`. Missing, competing and weak evidence add up to `unknown_words`. An assigned word can still have a temporary speaker label. Use the independent [speech accuracy controls](#speech-accuracy-controls) to measure text errors.

### One speaker with video

Use the same model and fixture paths. In the PowerShell block above, replace the loop with these commands to compare ordinary attribution with the explicit **One speaker** setting. Each 30-second pass repeats the same ten-second excerpt three times.

```powershell
& $program $stem large-v3-turbo 3 accurate
if ($LASTEXITCODE) { throw 'Automatic replay failed' }
& $program $stem large-v3-turbo 3 accurate solo
if ($LASTEXITCODE) { throw 'One-speaker replay failed' }
```

The `solo` argument supplies a fixed test label to the same recording method as Studio. The benchmark checks that video frames arrive, the active speaker model stays idle and every word keeps the manual label after reloading. A manual label has no face track, profile or reason for being unassigned. Check `manual_words`, `visual_words` and `unknown_words` separately. The manual count measures whether the requested label persisted. It provides no evidence of facial recognition accuracy.

## Quiet speech comparison

Prepare the three licensed ten-second clips from the instructions above. Run the fixed-language replay with **Small**, **Balanced**, 12 Hz detection and 10 Hz speaker scoring. Use English for `en` and `en-return` and German for `de`. The [measurement table](../benchmarks/README.md#quiet-speech-in-012) compares the original input with an attenuated copy.

For the quiet copy, keep each RGB file identical. Preserve the WAV header and sample count. Divide the signed 16-bit samples by 64 for `en` and `de`, and by 16 for `en-return`, truncating toward zero. Use a different directory for the derived inputs. The [integration test](scenes.rs) shows the same operation on the English clip and on an unrelated voice paired with a frozen listener.

For a matched comparison, run the three quiet inputs on the earlier build, then on the updated build. Repeat in reverse order. Run each clip in a new process. Check `visual_words`, `unknown_words`, `off_camera_words`, both drop counters and the actual backends. On the updated build `leveled_av_windows` counts the subset of `av_windows` that used adjusted audio. Each window represents a scored face, so two simultaneous faces count twice.

## Face detection rate comparison

The `replay` example accepts `VOXTRACK_TEST_DETECTION_HZ` to exercise **Settings → Recognition → Face detection frequency**. It uses the engine's settings validation and reports `requested_detection_hz` alongside `mean_tracking_fps`. This variable affects the example only. It never writes application preferences. With the variable unset, the example uses the desktop default of 12 Hz.

After preparing the [two-person fixture](#repeated-two-person-session), run four two-minute sessions per input. The order balances which rate goes first. Each run starts a new process and uses the existing 8 Hz reduction under speech pressure.

```powershell
cargo build --frozen --release -p engine --example replay --features vulkan
$previous = $env:VOXTRACK_TEST_DETECTION_HZ
try {
    foreach ($suite in 'Endurance','Meeting') {
        $mode = if ($suite -eq 'Meeting') { 'fast' } else { 'balanced' }
        $count = if ($suite -eq 'Meeting') { 2 } else { 12 }
        foreach ($hz in 12,15,15,12) {
            $env:VOXTRACK_TEST_DETECTION_HZ = [string]$hz
            .\benchmarks\run.ps1 -SkipBuild -Suite $suite -Vision gpu -Mode $mode -Repeats $count
        }
    }
} finally {
    $env:VOXTRACK_TEST_DETECTION_HZ = $previous
}
```

Report detection calls per second, audio events, lost speech windows, replaced visual work, queue depth, tail word lag and shutdown time together. The requested rate can exceed the completed rate.

## Speech accuracy controls

The [synthetic prompts](synthetic-speech.ps1) are original sentences. This optional helper sends them to Windows SAPI voices Hedda and Zira using a file stream. It writes 16 kHz PCM and reference text only to the selected test directory. `streaming` replays the WAV through the audio-only engine in real time, checks for lost speech windows and overlapping lines, then scores the final words. Set `VOXTRACK_REFERENCE_FIXED` to use the prompt language. Leave it unset for automatic detection.

```powershell
$env:VOXTRACK_REFERENCE_DIR = "$env:LOCALAPPDATA\VoxTrackBuild\synthetic"
.\tests\synthetic-speech.ps1 -Folder $env:VOXTRACK_REFERENCE_DIR
cargo run --frozen --release -p engine --features vulkan --example streaming -- small vulkan all
cargo test --frozen --release -p engine --example streaming --example corpus
```

For human speech, [FLEURS](https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd) by Conneau et al. is available under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). See the [paper](https://arxiv.org/abs/2205.12446) for collection and evaluation details. The optional helper checks published files from the German and US English splits and extracts the WAVs locally. Use a dedicated test folder with several gigabytes free. The first run with `-Download` fetches about 399 MB for development or 860 MB for test. Omit the flag for offline use. The recordings and reference text are excluded from distribution.

```powershell
$env:VOXTRACK_FLEURS = "$env:LOCALAPPDATA\VoxTrackBuild\fleurs"
.\tests\fleurs.ps1 -Split dev -Download
cargo run --frozen --release -p engine --features vulkan --example corpus -- small vulkan balanced dev 32 auto
```

The arguments are the catalog model ID, CPU or Vulkan backend (`cpu` or `vulkan`), mode (`fast`, `balanced`, `accurate` or `clip`), split (`dev` or `test`), per-language row limit and language policy (`auto` or `fixed`). Limit zero uses all rows. A positive limit samples every ⌊N × i / limit⌋ row for i from zero through limit − 1. When the limit exceeds N all rows are used.

Each row starts with a fresh VAD and stitcher. The benchmark uses the actual 16 kHz float waveform and decodes final windows without real-time sleeps or partials. The `clip` comparison bypasses VAD, treats each file as a single utterance and counts excluded clips above Whisper’s 30 s limit separately. Metrics use the normalized transcript in column four of the original TSV. Both reference and prediction are lowercased and split on non-alphanumeric characters. Word error rate is the sum of word edit distances divided by the sum of reference word counts. Punctuation, spacing and numeric presentation affect the result. No transcript text is printed. This is a VoxTrack regression benchmark on read speech. It uses its own normalization and should not be ranked against published benchmark scores.

The evaluator reports substitutions, insertions and deletions separately. If two alignments have the same total cost it prefers the diagonal step, followed by an insertion and then a deletion. Set `VOXTRACK_CORPUS_DETAILS=1` to add local per-row diagnostics on standard error. Each window array gives start and end milliseconds, detected language, raw word count, committed word count and held word count. These last counts use the decoder’s word boundaries before the punctuation normalization used for scoring. Clear the variable for aggregate-only logs.
