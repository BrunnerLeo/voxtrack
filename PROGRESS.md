# VoxTrack progress

See [0.1.9 recognition checks](benchmarks/README.md#keeping-a-confirmed-name-during-sustained-dim-light-in-019) for the latest results and [Windows 0.1.0 verification](#windows-010-verification) for the original release checks. The notes below follow the implementation in chronological order.

## Foundation

- Initialized a local Cargo workspace with shared monotonic timestamps, speech words and segments. Selected API-compatible dependencies and verified model sources and published licenses.
- Toolchain observed on target Windows 11 hardware: stable Rust 1.101 MSVC, VS 2022, Ryzen AI 7 PRO 350, Radeon 860M, Vulkan 1.4.
- Planned work includes capture, inference, alignment, secure profiles, session editing, desktop, evaluation and distribution. No end-to-end or speed claims yet.
- Keep generated artifacts outside iCloud during development. Store personal application data in the local user data directory by default.

## Microphone and DSP

- Implemented CPAL device selection, reconnect loop, sample-clock alignment, fixed-capacity mono ring and preallocated FFT resampling. Earshot voice scores, RMS and optional synchronized 16-bit WAV are available to callers.
- Five synthetic tests passed on Windows including 8–96 kHz resampling, alias rejection, ring overflow, silence, timeout policy and recording gaps. Physical capture and end-to-end testing remain pending.

## Speech

- Four tests passed for UTF-8 token joining, partial/final boundaries, discontinuities and time-limited overlap repair. Linked the Vulkan-enabled executable on MSVC. English and German fixture runs started, including successful Tiny CPU and Vulkan decoding.
- Build workaround guards the repeated round-to-even shader include in whisper-rs-sys 0.15's disposable source copy. Use a short CARGO_TARGET_DIR (MSVC path constraints). Backend timings and integrated latency are still pending.

## Model management and export

- Catalog pins all five Q5 speech models plus YuNet, SFace and a bundled MIT-licensed Light-ASD conversion. Installations use HTTPS or local import, cancellation, SHA-256 validation and atomic replacement. Two integrity tests passed, including corruption and cancellation.
- The standalone exporter validated four batch-one PyTorch vs ONNX CPU comparisons at maximum absolute difference 2.61e-8. Replaced an unexportable rank-4 MaxPool3d with its equal MaxPool2d operation in the export copy only. These are numerical parity tests, not speaker accuracy measurements.
- The ORT wrapper requests API 24 and disables telemetry. DirectML execution, detection, matching and synchronization still require fixture evaluation.

## Camera

- Windows MediaCapture selects color sources, negotiates format and reads the latest BGRA frame into recycled RGB buffers. Added a Linux V4L2 path, untested on hardware.
- Two unit tests passed. Seven-second, consented, discard-only check on the integrated camera and AMD array returned 192 frames at 1280×720, 30.10 FPS (55 ms max measured age), 48 kHz four-channel input, 410 output audio frames at 16 kHz, no timestamp gaps and one drop/xrun notification. No recording or face inference on live devices.
- Sustained preview, concurrent inference, unplug/replug and other cameras remain unmeasured.

## Face tracking

- Detector letterboxes RGB input at 640 px, decodes all three YuNet strides, performs NMS and projects tracks across skipped inference frames. Reacquisition and crossings flag uncertain tracks.
- Three unit tests passed. A public-domain NASA image produced one detection with a 0.9435 score on CPU and DirectML. Single-image timings were measured under background load, so clean benchmark runs are still required.
- Remaining work includes the active speaker timeline, profile storage, session pipeline, desktop and packaging.

## Face embeddings

- SFace produced a normalized 128-value embedding from the same licensed image on both providers (cosine agreement rounded to 1.00000). No image or biometric sample is included in source or logs.
- Three unit tests passed for alignment, temporal consensus, low-confidence rejection and ambiguous matches. Tune the conservative threshold for the actual environment. A one-image backend comparison does not establish a false-match rate.

## Audiovisual speaker inference

- Rust MFCC agrees with reference coefficients. Four tests passed for timing, resampling, gating and numerical parity. Under background load, 17 German and 23 English synchronized windows ran on CPU and DirectML with max output discrepancy < 0.000002. Replacing audio with silence or replacing pixels with a flat field changed mean absolute probabilities by > 0.70 on these fixtures.
- This confirms sensitivity to both inputs, not accuracy under arbitrary noise, overlap or desynchronization. Need clean timing runs, unknown-policy integration and the live worker.

## Synchronization

- Word-level grouping uses a shared monotonic session clock. The timeline resolves overlapping windows by context quality and suppresses conflicting identities. Empty or low-quality observations cannot create a named speaker.
- Eight integration scenarios passed at the evidence level including three visible faces, simultaneously active faces, unknown/off-camera behavior and 180,000 synthetic observations spanning two hours. This is not a two-hour physical capture test. Optional acoustic diarization is deferred.

## Participants and at-rest protection

- Protected local profile rows, explicit consent requirement, four-sample minimum, sample consistency and a 24-sample cap. Two-step schema migration, rename, recognition toggle, add samples, delete and clear implemented.
- Three Windows tests passed for authentication failures, database upgrades, repeated enrollment, reboot-like reopen, disable and deletion. SQLite uses secure_delete and rollback journals. Non-Windows builds require a separate user-provided 32-byte key. Hardware sign-in and Linux testing remain outside this run.

## Sessions

- Session metadata and independent, protected transcript rows support incremental append, crash recovery of committed segments, atomic multi-row edits and history. Retention targets only explicitly registered WAV files.
- Three Windows tests passed for autosave, rollback, scoped retention and TXT, Markdown, CSV, JSON, SRT and WebVTT output. WAV and export files are plaintext by design and require explicit user actions. Playback and desktop wiring remain.

## Integrated pipeline

- Worker paths for camera, microphone, recognition, audiovisual classification, transcription and supervision share a capture clock. Camera previews share frames. ASR prioritizes finals over disposable partials. The model cache reuses a warmed speech session. Manual face overrides and multi-sample enrollment are available to callers.
- Three lifecycle/config tests passed. Realtime German and English ten-second RGB/PCM fixture replays reached encrypted autosave, reload and clean shutdown. Small Q5 with Vulkan/DirectML delivered first partials in 1.35/1.32 s and first finals in 3.67/3.59 s after capture started. Both reported zero dropped audio or speech windows. Visual assignments covered 17/20 and 35/38 decoded words. Coverage is not accuracy.
- Initial replay ran tracking below 10 Hz. Preserving scheduler phase raised measured tracking above 12 Hz on the 25 FPS fixtures. Shortened the first balanced window to improve finalization latency.
- Native desktop, sustained evaluation and packaged release still in progress.

## Desktop integration

- Connected the Studio, Participants, History, Models and Settings views, including opt-in audio retention and timestamped WAV playback. The UI offers camera preview, explicit face enrollment, per-track correction, batch text/speaker editing, search, export, settings, and live performance statistics. Windows automatic camera selection prefers the integrated sensor.
- Native Windows QA replay at 1260×806 and 800×590 exercised rendering, local model loading, real inference, shutdown, reopen and two-line edit persistence. Verified compact dark/light layouts and fixed an icon font collision. The QA feature uses separate storage and a file replay. It is excluded from distribution.
- 42 tests passed in the Vulkan/QA release workspace, plus formatting and Clippy with warnings denied. The compact replay averaged 51.7 redraws/s while competing with another replay and builds. Isolated benchmarks, interaction tests, real output-device playback, deployment and documentation remain to check.

## Attribution safeguards

- Added an in-memory label for a single face track without enrollment. Optional profile collection remains distinct and requires consent. The dialog shows the selected crop from the live texture. New selections check track continuity and visual ambiguity independently of speech confidence.
- Interrupted or ambiguous tracks drop manual assignments. Disconnects cancel enrollment. Speaker indicators expire from the classification time. Sparse exposure checks withhold off-camera evidence for very dark or overexposed views.
- 46 release tests passed, including new stale selection, missing microphone, dark frames, and conflicting label checks. The compact rendering replay completed again. Exposure gating is a heuristic and needs evaluation in each room.

## Installation and native interaction

- Added explicitly selected offline folder import to the model kit and a scriptable catalog example. Only the bundled graph can fill a missing file during import. Isolated verification uses up to three Rayon workers. Tested the actual app download code with Tiny, Small, YuNet and SFace plus the bundled Light-ASD file. Reverified a second offline copy of the complete Small kit.
- Native QA now clicks the actual controls and enters text through egui. It exercised model selection and cancellation, local installation, navigation, appearance, recording via licensed replay, temporary naming without enrollment, performance, history reload, two-line correction with database roundtrip, search and export options. The 800×590 run passed. No OS-level input or physical devices are used.
- 47 tests, release Clippy and rustfmt passed. Remaining work includes sustained and multi-person evaluation, clean build and packaging.

## Reproducible Windows environment

- Added PowerShell 7 bootstrap and environment setup with optional tool installers. Pinned checksums for native runtime NuGet packages, WiX and Vulkan SDK. Verified offline extraction into a separate dependency directory, shader compiler invocation, MSVC environment and cargo fetch --locked --offline on Windows 11.
- Native dependency setup does not install ASR models or change system Vulkan drivers. A fresh-target build and packaged smoke tests remain.

## Windows runtime

- The Windows CPU executable can dispatch to a SHA-256-pinned adjacent Vulkan build when the system has the Vulkan loader. Missing companions and loader errors retain the CPU path. The --cpu-safe flag also overrides DirectML without changing saved preferences.
- Built and linted both variants. A staging-directory self-check with no runtime environment override discovered the Radeon 860M and computed 25 Light-ASD scores on DirectML. The CPU-safe check computed the same output shape on CPU. The self-check never opens a capture device or user database.
- Generated third-party notices for 209 resolved Rust dependencies and the native components, fonts and optional models. Installer extraction and clean-target validation are pending.

## Installer packaging and first clean build

- A fresh clone of 5de61cb built offline in an empty target directory. The Vulkan release build took 8 min 6 s under load. CPU and Vulkan suites each passed all 47 tests.
- Packaged a staged CPU/Vulkan pair with the local C++ runtime, DirectML, ORT, help and notices. Verified all eleven installed files by SHA-256 after MSI administrative extraction and ZIP extraction. Normal, CPU-safe and absent-companion checks passed. The MSI is per-user. It preserves user data on uninstall. Full install and uninstall have not been performed on the user's account.
- The new multiple-session evaluation uncovered a one-environment limit in ORT. The staging pair predates the fix and is not the final distribution. Rebuild and revalidate the deliverables after the regression tests.

## Repeated sessions and real model scenarios

- The first repeated preview test failed because ORT rejects a second process environment. Now a synchronized shared environment is reused while each worker owns its model session. Repeating enrollment in the same profile also refreshes the UI. The native QA path clicks preview before recording and verifies preview has no microphone or session.
- Three model integration tests passed in 116 seconds during a concurrent endurance run. Four-sample enrollment, append, rename, persistence, rejection of a second fixture, profile disable, deletion and protected session reload passed. Paired and three-person composites activated both intended tracks with no wrong-side highlights out of the measured stable intervals. The simultaneous mix produced 112 overlapping UI polls in that run. An empty camera view produced three off-camera rows out of four. Dark, silent and noise controls had no active highlights.
- Separately exercised native preview-to-record, temporary labeling, editing and reopening. The two ten-second clips and one static distractor establish functionality only. Limited visibility, same-source profile testing and correlated polling preclude real-world accuracy claims. Fixtures are documented and never shipped.

## Repeatable speech evaluation

- Added local, original German and English speech prompts (Windows SAPI Hedda and Zira) and scored the actual engine path through windowing and autosave. The standalone benchmark and streaming test now report only aggregate counts, timing and edit distance. Test data stays outside Git.
- Small Q5 Vulkan auto-language decoded the two full synthetic waveforms with zero edits. Under concurrent endurance and build load, balanced streaming produced one edit in 30 German words and none in 32 English words. First finals took 4.06 and 4.52 s in this run. Both examples passed the edit-distance test, formatting and release lint checks.
- This is a pipeline regression check. It cannot predict error rates in real rooms. Isolated benchmarks remain to run.

## Capture shutdown and compatibility

- Audio disconnect and normal stop use the same DSP drain. The last callback is preserved up to the sample boundary with only the final 16 ms frame padded. A retry flushes pending speech immediately. Queue tests confirm fresh partials replace old ones, final windows retain their order, and any overflow is reported.
- The player maintains integer sample phase across callback blocks, preserves the last buffered sample and reports playback errors. Audio playback from history is blocked during microphone capture to prevent feedback. Simulated 44.1 kHz and 48 kHz playback tests passed without physical output.
- All 53 active release tests passed with Vulkan/QA on Windows, with Clippy warnings denied. The CPU workspace passed cross-target cargo check and Clippy on Windows targeting x86_64-unknown-linux-gnu using Clang and Debian headers. Linux linking, runtime and physical device recovery are unverified.

## Ambiguous faces

- Two simultaneous tracks claiming the same participant now lose the automatic name. A single explicit user correction takes precedence. Overlapping AV windows cannot attach a newly accepted name to observations earlier than the match. A missed detection breaks visual identity continuity even when the geometric tracking ID survives.
- Rejected embedding vectors and the preallocated SFace input are cleared on validation failures. Overlapping new tracks are marked ambiguous from their first frame.
- 56 active release tests passed. All three licensed scenario tests passed again in 113.84 s. Four of seven transcript segments acquired the expected saved name. No wrong-side activation was seen in stable intervals of the alternating and three-person composites. The overlap scene activated both faces together. These controls have limited scope.

## Desktop recovery

- The desktop now reserves its active storage folder. A lock conflict or inaccessible folder opens a recovery view with retry and alternate-folder options. Invalid settings no longer silently reset storage. A failed retention pass is reported separately so history stays accessible. Stale history requests cannot replace a different open document after a folder switch.
- Verified exclusive access and release on temporary folders. Native QA deliberately held a second lock, clicked Try again after release and completed the full preview, record, edit and export-dialog flow. Both compact and regular layouts passed, including a storage path containing spaces, German and Japanese characters. Release Clippy passed.

## Human speech baseline

- The opt-in FLEURS evaluator verifies CC BY 4.0 sources, then scores final words from real development or test utterances. No predictions or source text are written to logs. Development and held-out test splits are kept separate.
- A systematic 32-row sample per development language produced 186 edits in 634 German words (29.3%) and 177 in 753 US English words (23.5%) with Small Q5 Vulkan, balanced windowing and automatic language. Five word intervals collapsed to zero at a clip limit. These preliminary results motivate improving segmentation and overlap handling before testing on the held-out split.
- Both download and offline checks passed for the dev and test archives. Release Clippy passed for the new example.

## Multi-adapter selection

- A later hardware probe listed an additional Quadro P400 before the Radeon 860M in Vulkan. GPU indices cannot be shared across providers. The app now prefers the target Radeon in each provider's own list, otherwise retaining the provider default. DXGI enumeration supplies the DirectML ID. CPU-safe mode skips accelerated inference.
- Release Clippy and 58 active tests passed. In a two-adapter setup, the startup check selected the Radeon 860M for DirectML and 25 valid outputs. Whisper Small loaded and decoded both ten-second fixtures using the Radeon Vulkan selection. Performance and diagnostic reports now include the adapter names.
- The initial two-hour background replay was interrupted by a host session change. 66 minutes of complete checkpoints preceded the interruption. No completed two-hour result follows from that run. A new endurance run on the updated engine is pending.

## Streaming boundaries

- Balanced retains 2.912 s of speech after a hard cut. The next decode can revise a cut-off word and match the last committed words even when the new audio begins mid-phrase. A pause or stop releases pending text without starting an empty inference. Word timestamps are repaired backwards inside the audio bounds.
- 61 release tests passed with Clippy warnings denied. The 32-row FLEURS development samples were decoded on the same Radeon with automatic language detection and Whisper Small Q5. The previous code reproduced 186 German and 177 English edits. The updated path had 71/634 German edits (11.2%) and 147/753 US English edits (19.5%) with no nonpositive word intervals. This is a development comparison. The unseen split and real-time checks remain pending.

## Speech error diagnostics

- Added separate word edit counts to the clip, streaming and FLEURS evaluators. Optional diagnostics use row numbers, language, timings and word counts. Both benchmark test targets passed edit accounting, empty input, Unicode and symmetry checks. Release Clippy passed.
- A longer lookback trial did not improve the systematic development sample. The diagnostics revealed that 39 missing words came from one very quiet English recording. Only 688 ms of that file cleared the original energy gate despite a speech decision over 10.4 s. The next comparison isolates the energy gate.

## Quiet voices

- Lowered the near-silence energy floor to −80 dBFS and centralized the decision on the audio frame. The neural VAD still has to detect speech. The original waveform and saved audio level do not change.
- With all other ASR choices unchanged, the Small balanced development sample improved to 65/634 German edits (10.3%) and 90/753 English edits (12.0%). The quietest failing English clip went from 39 deletions to one. The new intervals are positive and ordered. Small samples and repeated development measurements are unsuitable for extrapolation.
- All three real AV tests passed in 114.57 s. Silent mouth and noise had no highlights or lines, all four dark-view lines stayed unknown, four of five empty-view lines were off-camera, and both alternating scenes had zero wrong-side highlights during the scored intervals. The mixed scene had 137 simultaneous polls. Five of eight segments in the enrolled scene received the expected label. Hardware disconnect and long-duration verification remain separate.

## End-to-end timing

- The performance dialog now distinguishes the duration of one decode from the delay between a word ending and its durable autosave. The latter uses a fixed-size distribution with 100 ms bins and an overflow bin. The benchmark includes final worker drain, per-process CPU time and complete frame counts.
- Release Clippy, 64 active workspace tests and four additional benchmark tests passed. Native replay and editing QA passed at 800 × 590 and 1260 × 806. Mean repaint rates were 119.99 and 120.00 FPS, with 95th-percentile frame intervals of 9.07 and 9.04 ms during recording after two seconds.
- First nonempty partials for the separate German and English AV replays arrived at 1.55 and 1.42 s of capture. First committed lines arrived at 3.58 and 3.57 s. Startup took about 2 s separately. P95 word lag reached the 4.9 and 5.0 s bins. Both runs processed all 625 audio blocks and 250 frames, and each reloaded exactly what was saved. Longer-duration testing is pending.

## Filtered transcript editing

- Shift-click ranges now follow the visible search matches in either direction. Clearing selection and changing a filter drop the old anchor. Hidden intervening lines can no longer be changed by a range action. The no-results message also appears while live partial speech is available.
- The desktop checks worker completion before taking its last monitor snapshot so a terminal error cannot disappear in a race. All six desktop tests passed, including a 3,600-row, two-hour synthetic layout, German search, speaker filter, time navigation and range regression tests. Release Clippy passed.
- A separate low-latency evaluation exposed 60.4% German and 39.8% English word error on the development sample. The original shortened encoder setting needs revision for final lines. Balanced is the current recommended mode.

## Failure recovery and attribution controls

- Failed workers leave the session marked Interrupted. A controlled SQLite failure on the second insert preserved the first line and a subsequent clean session succeeded. Invalid replay files are checked before starting a new session.
- Five licensed integration tests passed in 137.61 s, including the intentional autosave failure. After attenuation by a factor of 64, 35 English words were transcribed and 17 received a visual speaker. Quiet white noise produced no speech or active highlights.
- The two- and three-person composites each had 16 matched left and one matched right word in stable scoring intervals. No scored words went to the wrong side. Evidence for the second speaker is limited. The simultaneous mix had 130 concurrent activation polls. These controls cover mechanics with two short inputs and a still image. They do not measure conversational speaker error rates.

## Low latency and backpressure

- Low latency now uses 2.32 s and 4.912 s ceilings with 2.32 s overlap. All final decodes keep full encoder context. The same 32-row Small Vulkan development sample went from 383 to 98 German edits (15.5%) and from 300 to 96 English edits (12.7%). No word had a nonpositive duration.
- When final jobs pile up, the worker can merge up to 24 seconds of contiguous audio with identical overlaps. It preserves pauses, ordering and release markers. Optional work throttles expire, allowing visual updates and partials to resume. Beam search can fall back to greedy decoding.
- Release Clippy, 71 active Rust tests and four additional example tests passed. New controls cover exact reconstruction, gaps, nonmatching samples, deadlines, release order and temporary load shedding. Longer runs remain necessary for real throughput measurements.

## Longer speaker handover

- Added 21 seconds of real-time split screen replay, with ten seconds per source, one second of silence, and the inactive tile frozen. The test ignores initial warmup and the handover itself. It requires five or more matched words per side and zero wrong-side labels in stable intervals.
- The release test passed in 23.13 s. It matched 30 English and 14 German words to their tiles, withheld or lacked evidence on five and assigned none to the wrong side. No wrong-side activity polls were observed. These observations come from two licensed source clips.

## Release executable checks

- Added optional verification of a supplied Small kit and explicit WAV/RGB inputs to the production runtime check. It uses disposable storage, rejects extra arguments, refuses to overwrite an existing report and never opens a capture device. The release script can run it on extracted ZIP and MSI files.
- The release QA executable consumed 625 audio blocks and 250 frames, produced 38 English words including 31 attributed to a track, saved seven segments and verified exact reload with no audio file. Vulkan and DirectML both selected the Radeon. The first partial took 1.400 s and the first line 3.499 s. Three invalid command tests returned errors and preserved the original output file.
- The updated extracted installer and portable binaries still need fresh release verification.

## Tracking under load

- Aligned detector and active speaker scheduling to capture time, including mode changes and long frame gaps. Load shedding now respects a user setting below 2.5 Hz. AV evidence checks the actual most recent successful detector time.
- A detector error invalidates pending enrollment, temporary assignments and crops while keeping the camera preview available. Missing or stale detections cannot establish an empty room. A camera disconnect additionally resets the device state.
- All 12 engine unit tests passed, including new rate and interrupted tracking cases. Release Clippy passed. Full licensed scenes will be repeated before release.

## Provider and latency comparisons

- Added PowerShell suites for speech and vision timings, replay, generated prompts, FLEURS and endurance. The runner keeps per-job diagnostics and rejects incomplete or mismatched replay reports. Real-time replays now take an explicit quality mode.
- Small with Vulkan and DirectML saved the first line at 2.90 / 2.86 s in Low latency, 3.50 / 3.54 s in Balanced and 8.89 / 6.08 s in Higher accuracy on the German / English clips. Balanced p95 word lag was 4.70 / 4.86 s. The controlled measurements all used the same 25 Hz replay format.
- CPU-only Tiny saved a first line at 3.64 / 3.61 s, Base at 4.40 / 4.43 s and Small at 8.61 / 7.79 s. Small took 23.42 s of additional drain on the English clip. All 14 replays had exact transcript reload and no speech or audio drops. The six ASR prompt runs had zero normalized edits. The higher-accuracy human development sample produced 58/634 and 94/753 edits. These tests predate the final cadence change. The full held-out split and endurance run are still pending.

## Desktop overload and safe mode

- The status bar distinguishes a normal queued job from sustained delays and lost final windows. The performance dialog reports merged jobs and suggests what to do if transcription falls behind. CPU-safe mode labels both overrides in Settings and preserves the user's normal preferences.
- Clippy and 74 active tests passed. Compact and full Vulkan desktop QA averaged 119.99 repaints/s with p95 intervals below 9 ms. CPU-safe QA replayed 20 seconds, showed the queue warning, reopened all 16 lines and completed batch correction and export navigation. The UI kept repainting while the worker was saving final speech.

## User and developer guides

- Added the Windows quick start, local kit workflow, consent and editing instructions, offline packaging, build environment, dependency notes, privacy and storage details, troubleshooting, and an architecture guide. The two UI images show empty Studio and model selection with no participant data.
- Checked all 63 relative Markdown links and anchors. CPU-only guidance now recommends starting with Tiny based on the replay results. The Linux native path and unattended hardware recovery still need testing on appropriate systems.

## Participant manager verification

- Added an opt-in gallery workflow to the native QA build. It requires the replay inputs, uses an isolated folder and keeps the production app free of event injection. A QA run without a replay refuses to start capture.
- The compact native test passed with the licensed fixture. It checked the unchecked initial state, reset of consent after a name edit, a four-sample enrollment, a rename, disable and re-enable, recognition in a fresh preview, four additional samples and permanent deletion. It reopened the gallery and found no remaining profile. Only the original recording created a transcript. Clippy passed.

## Durable capture diagnostics

- Session schema 3 saves audio events, microphone outages, dropped speech windows and an incomplete WAV flag in the same commit as the completion state. History marks affected sessions for review and JSON includes the available report. An older or interrupted session has no fabricated counts. An audio event may be a timing issue without missing words.
- The migration test reopened an older protected row, preserved the transcript and verified a new capture report after restart. A second finalization cannot overwrite the report. The retry test checks that repeated attempts during one outage count once. All 75 active tests passed with release Clippy. A separate 60-second baseline replay passed the new report check with 120 saved words.
- The installer and licensed scene checkers now explicitly require the completed report. Their updated assertions remain to be exercised in the final build.

## Latency after pauses

- The shorter first-line limit applies after every voice activity pause. Only continuous speech uses the larger overlapping window. Added a test for separate turns, silence and preserved overlap in all three modes. Formatting, release Clippy and 76 active tests passed.
- A 6.016 s Balanced limit cost 12–13 more German edits and six more English edits on the development sample, so the continuing speech limit stays at 6.752 s. With only the new first-line restart, the development sample had 66/634 German and 90/753 English edits, compared with 65 and 90 before.
- On a minute of German replay in two separate comparisons, the p95 word lag bins went from 7.3 to 5.1 s and from 7.0 to 4.6 s. Each run saved 120 words. In the repeated comparison, decoder calls increased from 37 to 42 and total Whisper compute increased from 13.1 s to 21.5 s. System load varied. The full timing, endurance and held-out comparisons remain pending.

## Competing visual speech

- Added a second timing check for the two-face preview. It compares synchronized acoustic changes with lower-face activity over repeated windows and can turn unsupported double highlights orange. It cannot pick a speaker. When the visible group changes, later windows no longer backfill earlier periods with the new group. Saved words need a 0.32 lead over a competing track.
- An experiment that discounted a competing face with this timing cue increased coverage but produced wrong-side words on other excerpts. That approach was discarded. Related clips were used for development. The proposed five-label minimum for the dubbed test was unreliable. The ordinary full-turn test still requires five or more per side. The moving-mouth controls check for false assignments and highlights and report withheld labels separately. They can pass with complete abstention.
- Formatting, release Clippy, 83 standard tests and 65 internal documentation links passed. The full ordinary handover had 29 and 14 correct-side words, six unassigned and no wrong-side words. The two shorter handovers had 16 and one correct-side words each. The two-voice mix still had simultaneous highlights.
- The four moving-mouth pairings had 7/49, 0/48, 4/56 and 15/40 correctly placed words in their stable intervals and zero wrong-side labels in that run. Other words were unassigned or lacked an observed track. Even a silent face still received some live highlights. These clips cannot establish accuracy on unseen meetings. The new fixture command independently regenerated the three extra controls and passed all three. The full frozen release suite, desktop QA, package extraction, endurance and held-out speech evaluation are next.

## Clean Windows build and distribution

- A fresh checkout of [3e1e2bc](https://github.com/BrunnerLeo/voxtrack/tree/3e1e2bcd4bd1394280b0007647f808a5d35d2dc6) built offline from an empty target with cached dependencies. The initial Vulkan release build took 4 min 23 s. Formatting, both Clippy configurations, 83 tests in each Windows build, four scorer tests, seven licensed integration tests and three additional moving-face controls passed. All eight catalog files passed verification.
- The compact and full native runs verified profile management and averaged 119.99 and 119.66 repaints/s. The CPU-safe run averaged 119.86 and reopened 15 saved rows. The display, long-running camera and live microphone remain separate from this test.
- The unsigned x64 MSI and ZIP were extracted without installing. Both passed launch and CPU-safe self-checks. The launcher fell back with its Vulkan companion absent. The ZIP replay saved 38 English words in eight segments using Vulkan and DirectML. The MSI replay saved 20 German words in five segments on CPU. All 13 entries in the output checksum manifest matched.
- Repeating the Visual Studio setup in the same shell eventually exceeded the Windows command line limit. The earlier initialization kept that build working. The setup script now reuses a compatible developer shell and keeps only one copy of each VoxTrack tool path. Four successive setups kept PATH at 4,190 characters here. A subsequent offline example build succeeded. Application code and the installer payload are unchanged.

## Repeated speaker handovers

- Added an optional one-minute fixture and a benchmark mode for repeated English and German turns. The inactive tile stays still. The scorer records correct, incorrect, crossed, unobserved, withheld and transition words separately, without labels or transcript contents in the output. The release application has no dependency on this scorer.
- With FFmpeg 7.1, padding a trimmed video without rebuilding its timestamps delivered only 1,202 frames. Resetting the padded sequences to the 25 Hz clock yielded 1,500 frames. The first Low latency pilot replay received all 3,750 audio blocks and 1,500 video frames. Of 184 saved words, 12 fell in transition intervals. The remaining 172 included 122 correct left, 21 correct right, 29 withheld and no observed assignment to the wrong side. This repeats familiar source material and does not predict room accuracy.
- Formatting, release Clippy, 83 workspace and six scorer tests passed. A Clippy cross-check for the Linux x86-64 CPU build passed. Native Linux devices and runtime inference have not been tested. Full held-out speech evaluation, the final comparison sweep and two-hour runs remain.

## Windows provider sweep and short replays

- The final timing sweep finished for all five speech weights. Across the four warm ten-second decodes for Small, Vulkan averaged 1.471 s and CPU 10.224 s. The DirectML Light-ASD means were 36.26 and 36.37 ms. Replacing the aligned audio or visual inputs changed predictions in both cases.
- All fourteen short engine runs received full input and completed with no reported audio, final-window or visual-work drops. Balanced Small on the Radeon needed 1.284–1.427 s for a partial and 3.446–3.696 s for the first saved line from capture. The first cold preparation added 6.56 s on German. On CPU, Tiny reached its first line in about 3.65 s. Small CPU took 24.11 s beyond the end of the English replay.
- The short-run [report](benchmarks/README.md) includes the native UI, separate startup times, false highlights, abstention counts, gallery and synthetic controls, development speech scores and reproduction commands. Repackaging after repeated setup reproduced all eleven payload hashes. Held-out and long-running results remain pending.

## Profile recovery across processes

- A new test enrolls four samples from the early English extract and starts a second process. That process opens its own temporary copy of the closed, protected test database. It sees two people, including the enrolled speaker in a separate extract from 125–135 s. It has no access to the first process’s in-memory gallery or model cache.
- The returning participant had the expected profile on 612/612 visible polls after settling. The other person received no match on 527 visible polls. In the scored turns, the label reached 21/24 words of the returning person and 0/16 of the other participant. Clearing all profiles left the next preview unmatched. These are similar camera and lighting conditions. The polls are correlated.
- The updated fixture preparation, formatting, Windows release Clippy, 83 workspace tests and all eight licensed integration tests passed. The Linux CPU cross-check passed with the added test. No production code, weights or installer files changed.

## Two-hour Balanced result

- A full two hours in one German replay session delivered 450,000 audio blocks and 180,000 video frames, saved 14,400 words in 4,274 segments and reloaded the same transcript. No audio events, lost speech windows or incomplete writes were reported. Optional visual jobs or frames were replaced 44 times. The speech queue peaked at two and finished empty after a 695 ms drain.
- The first partial took 1.536 s, first saved line 3.796 s, p95 word lag 5.7 s and maximum word lag 8.321 s. The working set peaked at 308 MiB. Mean tracking was 9.83 Hz, below target. Whole-system processor utilization averaged 93.15%. The test process consumed about 0.31 logical cores on average. These results apply to the real-time fixture, not an uninterrupted hardware recording.
- Recorded the [checkpoint series](benchmarks/endurance-minutes.csv), the separate profile restart control and the extracted program checks. Next checks include held-out read speech, alternative detection rates and a longer two-person workload.

## Held-out speech evaluation

- The clean 8ce7800 checkout completed the full German and US English FLEURS test splits once using Small Q5 in Balanced mode with automatic language selection and Radeon Vulkan. There were 1,509 recordings, 33,282 reference words and 4.93 hours of read speech. No clips were skipped or empty. No final word had an invalid duration.
- The [full test results](benchmarks/README.md#full-held-out-test-split) were 3,393 edits in 18,711 German words (18.13%) and 1,403 in 14,571 US English words (9.63%). The pooled rate was 14.41%. The German result was worse than the earlier development sample. The test data is excluded from further tuning.
- The scorer checks final words independently of the camera and real-time pacing. The results cannot measure crosstalk or meeting speaker accuracy. Comparative testing of the desktop’s existing detection-rate settings and the two-person run are next.

## Detection rate measurement

- The replay example now honors an optional detection frequency and reports the requested value. The [comparison procedure](tests/README.md#face-detection-rate-comparison) keeps the desktop defaults, production scheduler, fallback thresholds and user settings unchanged.
- The example compiled from an empty target with the locked offline toolchain. Formatting, release Clippy and the two example tests passed. A 31 Hz setting was rejected before model setup. A requested 15 Hz delivered 13.71 Hz on a ten-second German pilot, with 625 audio blocks, 250 camera frames and 20 saved words. Repeated trials under load are next.

## Detection frequency under speech load

- All eight [two-minute trials](benchmarks/README.md#adjusting-the-face-detection-frequency) delivered complete input and drained the speech queue without a reported audio event or lost final window. At the 15 Hz setting all four trials averaged over 10 completed detections/s (11.04–12.61 Hz). At 12 Hz, one in four did (9.49–10.49 Hz).
- In the four runs with alternating speakers, none of the stable words had a wrong-side label. The higher rate did not consistently assign more words. The default remains 12 Hz. Setup and troubleshooting now explain when to try 15 Hz and what to monitor.
- All 78 internal documentation links resolved. The example commands parsed successfully. Comparisons across the speech models and the two-hour speaker handover test remain in progress.

## Choosing a speech model on the Radeon 860M

- All ten additional whole-engine replays completed with full input and no lost speech. The four short Balanced Small runs across both sweeps saved a first line 3.45–4.03 s after capture began. Medium required 5.21–5.23 s and Large v3 Turbo 7.05–7.13 s on the same pair of inputs. Small remains the starting recommendation for live use.
- The [model comparison](benchmarks/README.md#model-choice-on-the-development-sample) covers 64 development recordings in six configurations. Automatic Small reproduced the earlier edit counts in a clean checkout. Providing the language reduced decode time from 271 to 157 seconds. Turbo had the fewest pooled edits but took longer than the recordings to decode. Only Small was evaluated on the full held-out split.
- All 84 local documentation links resolved. The reproduction commands parsed successfully. The original 13 package and payload checksums still match. No application code changed. The repeated bilingual two-person session is the remaining load test.

## Windows 0.1.0 verification

- The Windows x64 application, portable archive and MSI are built. Both package extractions passed the launcher and pipeline checks and their 11 payload files matched. All 13 hashes in the local package manifest and all eight model digests were verified again. Source, setup, license and privacy notes, test tools and the [benchmark report](benchmarks/README.md) are in this repository. Generated packages, downloaded models, transcripts and private data stay out of Git.
- Formatting, Clippy, 83 workspace tests in each Windows CPU and Vulkan configuration, six example tests, eight licensed integration tests and three additional competing-mouth controls passed. Native desktop checks exercised both Vulkan and CPU-safe startup. The Linux CPU build passed a Clippy cross-check. Linux runtime behavior and capture hardware remain unverified there.
- The [bilingual two-person replay](benchmarks/README.md#two-people-over-120-minutes) completed 120 one-minute cycles in one continuous session. All 450,000 audio blocks and 180,000 video frames arrived. The queue peaked at two and drained in 1.28 s. The engine skipped 17 optional visual frames or jobs, lost no audio or final speech windows and restored all 5,333 saved segments. Low latency mode with a 15 Hz request averaged 10.92 detections/s. P95 word lag was 4.5 s.
- Of 22,126 words, 1,399 fell near transitions. Of the 20,727 remaining words, 18,190 received the correct speaker track, 2,537 had no assigned track and none were assigned to the opposite tile. This fixture leaves the listener still. Competing mouth movements can cause false highlights or complete abstention. Review automatic speaker labels.
- The [consistency check](benchmarks/check-report.ps1) passed on 34 engine replays, 20 speech measurements and two sets of 125 checkpoints. It rejected altered word counts, error rates and detection settings. The chart and both checkpoint tables were regenerated from complete sessions and checked against the aggregate logs.
- The two-hour tests replayed licensed clips. The short integrated microphone check reported one timing or drop event. The default 12 Hz request averaged 9.83 Hz on the German endurance run. Validation on extended, consented live meetings, including device loss and overlapping talk, remains open. The packages are unsigned. Extraction does not verify interactive installation or upgrades. The app uses CPU, Vulkan and DirectML without NPU inference or persistent voice identification.

## Desktop selector fixes · 31 December 2026

- Reproduced three failures in egui input tests. A small pointer movement inside a row discarded a click, Down then Enter could confirm the original selection, and selecting the current row signaled a change. Dropdowns now check the pressed and released value, paint the selected label immediately and support keyboard navigation and prefix search. Identically named devices have distinct entries.
- Studio can choose a speech model directly and keeps the selected camera when switching to audio only. Finishing an earlier installation respects newer model choices. A failed preference write stays pending and offers a retry.
- All 13 dropdown tests passed. The release Vulkan workspace run passed 96 tests with eight opt-in tests skipped. Formatting and desktop Clippy with QA and warnings denied passed. The native selector checks passed at 1260 × 806 and 800 × 590, including the second process, simulated device choices, a failed write and retry. They did not open physical devices. See [desktop tests](tests/README.md).

## Studio and preferences · 31 December 2026

- Added a responsive sidebar, keyboard shortcuts, grouped preferences and a Studio view with a device panel, preview, recording controls and transcript. The recording timer links back to Studio. Active recordings show the settings they started with. A camera or format change ends preview until the user starts it again.
- Dropdowns track the highlighted device by ID across list updates. The field, menu and model rows tolerate small pointer movements. A quick drag across rows cannot choose the wrong device.
- Formatting, workspace Clippy with warnings denied and the Vulkan release workspace tests passed. The run covered 100 tests including 17 dropdown tests and skipped eight opt-in scenarios. The Windows selector flow checked changes, save recovery, keyboard input and a separate process reopening the same preferences at 800 × 590 and 1260 × 806.
- Both window sizes passed the licensed desktop replay including model import, changing preferences during capture, batch speaker correction, consent reset, enrollment and profile deletion. The test uses isolated data. Live hardware still requires a separate check on the target machine.

## Desktop 0.1.1 · 31 December 2026

- Use the actual release position for quick clicks, even when movement arrives in the same frame. Keyboard selection supports words within a model name. An empty Studio offers a direct, optional switch when exactly one speech model is installed and the selected one is missing. Updated the setup guide, troubleshooting, screenshots and package instructions.
- All 22 menu tests passed, including keyboard-only, touch, device refresh and coalesced events. CPU and Vulkan workspace release runs each passed 105 tests. All eight optional AV scenarios passed separately on Vulkan. Formatting and Clippy with warnings denied passed in both configurations.
- Windows processes reopened the saved settings at both sizes and in compact CPU-safe mode. The full and compact licensed replay flows confirmed that the installed alternative can be selected without a download. Speaker attribution can still withhold words when only a short interval has enough visual evidence. A separate evaluation is under way.

## Short-word speaker evidence · 31 December 2026

- Count direct, contextual, off-camera and withheld words. Require an unambiguous continuous track and local evidence before checking adjacent speech. A name still requires local identity evidence. Add a real-model control for a recognized silent listener.
- Formatting, Clippy with warnings denied, 109 Vulkan workspace tests and all nine opt-in licensed scenarios passed. The one-minute Small replay associated 171 of 192 words with visible tracks, eight via nearby evidence. There were no wrong-side words in the scored intervals. The listener control assigned zero of 20 words to the visible person. See [measurements and limitations](benchmarks/README.md#speaker-attribution-update-in-011).

## One-speaker recordings · 31 December 2026

- Added an engine entry point for an explicit recording label. It shares the normal word grouping, timing and autosave path. It skips active speaker inference, creates no profile and preserves camera preferences.
- All ten opt-in licensed engine scenarios plus the label validation test passed on Vulkan. Two consecutive microphone-only replays in the same model cache verified the first label on disk, an empty gallery and no label on the following recording. Unit tests cover reserved names, timing, manual counts and automatic mode.
- Automatic mode can still withhold a match. A manually labeled recording assigns interruptions to the chosen speaker too. The desktop controls and bulk review flow are being checked separately.

## Studio speaker review · 31 December 2026

- Merged the recorder's colored tracks, turn grouping and icon with Studio's sidebar, setup and input selectors. Separate speakers stay separate across search results, pauses, uncertain lines and color collisions. New notices use the status bar after a native test found a message could cover an input.
- One speaker applies to the next recording only. The Unknown button targets existing unassigned lines. When all other lines agree, it offers that label for confirmation. No changes are written before confirmation. Performance reports the original attribution counts and why words were withheld.
- Formatting, Clippy and 116 release tests passed on CPU and Vulkan. Full and compact Windows replay flows verified selecting Unknown lines, editing, reloading, canceling a pending name, saving a solo session and confirming a suggestion. The final confirmation restored every saved word and timestamp. The full, compact and CPU-safe selector restart checks passed.
- A manual name labels all speech in that recording, including interruptions. Automatic attribution still needs video evidence and can leave words unnamed. The package checks will run on the combined build.

## Windows release checks · 31 December 2026

- Built the unsigned 0.1.1 Windows ZIP and MSI from 1cecb82. All 13 manifest hashes matched. Checked the portable build, an administrative extraction of the installer and CPU fallback with no GPU companion. Real playback covered Vulkan with DirectML and CPU-only operation. No interactive upgrade was performed.
- Added optional language and speaker scoring frequency controls to the isolated replay program. Four Large v3 Turbo runs on the German fixture each assigned 19 of 20 words, including one via nearby evidence. No audio or speech windows were dropped. Both modes missed the four-second target for the first saved line. See [measurements and limitations](benchmarks/README.md#german-delivery-time-with-large-v3-turbo).
- Formatting and strict Clippy passed. CPU and Vulkan each passed 116 workspace tests with ten licensed scenarios run separately on Vulkan. Invalid language and out-of-range or malformed speaker frequencies were rejected.

## Quiet voices and speaker corrections in 0.1.2 · 31 December 2026

- Raise quiet speech only in the active speaker worker's scratch buffer, with one gain per window and peak protection. Keep the existing voice, identity and attribution rules. Show adjusted face checks in Performance. The speaker picker now shares a single editable label with the transcript correction or solo recording dialog.
- The [quiet speech comparison](benchmarks/README.md#quiet-speech-in-012) reduced Unknown words from 26 to 7 of 85 in one pair and from 29 to 5 in a second pair. An enrolled listener received zero of 40 words spoken by someone else. The quiet test verified every recorded PCM sample. Competing motion still causes missed labels and incorrect live highlights.
- Formatting, strict Clippy and 119 release tests passed on CPU and Vulkan, including 23 selector tests. All ten licensed scenarios passed separately on Vulkan. Normal, compact and CPU-safe selector restart checks passed. The full and compact Windows replay flows verified batch correction, saving, reopening, the suggested label and the one-recording limit. Package verification is separate.

## Explanations for unassigned speakers · 31 December 2026

- Show a short reason on new Unknown lines and explain it on hover or in the correction dialog. Distinguish an audio-only recording, insufficient input, competing signals, weak activity and mixed causes. Preserve the existing text, timing and grouping. Corrections replace the reason. Older sessions remain readable without assigning them a cause.
- Save the reason inside the existing protected segment and include it in JSON. Verified the other five export formats byte for byte with and without a reason. The compact Windows profile replay confirmed a new automatic audio-only session after a solo one, persisted explanations, an empty suggestion and an unchanged transcript on cancel.
- Formatting, strict Clippy and 123 release tests passed with Vulkan. The [0.1.2 German replay](benchmarks/README.md#large-v3-turbo-on-quiet-german-speech) assigned 20 of 20 quiet words in both trials, compared with 15 in both earlier trials. At the original level both builds assigned 19 of 20. Dubbed moving faces can still receive words from the other tile.

## Checking a competing face before saving a word in 0.1.3 · 31 December 2026

- A locally plausible rival now triggers a second margin check on the same pair. It gives the local scores twice the weight of the surrounding samples. It can only withhold a label. Single-face inputs and the identity rule are unchanged.
- [Comparing original timestamps on the same scores](benchmarks/README.md#comparing-the-same-observations) withheld 11 wrong and 13 correct assignments across 19 deliberately conflicting replays. In a separate fresh run, 85 of 970 words were assigned, all on the correct side. The other 885 were withheld or unseen. Two independently moving mouths remain difficult.
- Formatting, strict Clippy and 126 release tests passed on CPU and Vulkan. All ten licensed scenarios passed. Full, compact and CPU-safe selector restart checks passed. Both Windows profile flows verified the solo session followed by an automatic recording with audio-only explanations.
- Added the optional 19-case stress command. It failed the live highlight limit in case 1 with 33 wrong solo highlights over 538 polls. This remains a preview issue even when the saved transcript passes.

## Live speaker changes in 0.1.4 · 31 December 2026

- Require confirmation before switching the highlight between the same two faces during continuous speech. Check sustained activity and timing before showing two speakers. A real switch can take one more model call. The saved-word check now evaluates overlap before and after the word separately. Neither change can add a name.
- In the [comparison on the same observations](benchmarks/README.md#when-the-conflict-falls-on-one-side-of-a-word), the added word check withheld three wrong and four correct labels. A fresh run passed all 19 conflict tests. Only 73 of 964 scored words received a label, all on the correct side. The silent face was highlighted by itself on 68 of 10,215 polls. Review overlap before relying on the transcript.
- Added a [solo replay with video](benchmarks/README.md#one-speaker-with-video). All 60 words kept the explicit label on reload. Automatic assignment linked 50 words to a visible track and withheld ten. The first saved line took over nine seconds in both Higher accuracy runs, above the four-second target.
- Formatting, strict Clippy and 132 release tests passed on CPU and Vulkan. All ten licensed scenarios passed separately on Vulkan. Normal, compact and CPU-safe selector restart checks passed. Both Windows profile flows verified the one-recording label, automatic reset, batch correction and saved reasons.
- Packaging can use a fresh output directory to avoid duplicating all release files. The unsigned Windows MSI and ZIP passed extraction checks. Verified each of 13 manifest hashes, Vulkan and DirectML replay, CPU replay and startup without the Vulkan companion. The installer check used an administrative extraction. An interactive upgrade remains untested.

## Short speech turns in 0.1.6 · 31 December 2026

- A decoder that falls behind can run out of message slots even with only short phrases waiting. The audio worker now accepts up to 64 final windows and caps their allocated sample buffers at 16 MiB in total. The oldest waiting speech takes priority. The worker reports overflow and keeps the capture callback independent of decoding.
- A repeatable test feeds three minutes of samples with 30 separate turns before the decoder reads a single window. All 30 arrived in order. A second test checks allocated capacity, empty release markers, overflow reporting and reuse of the budget after the receiver catches up. Sustained overload can still lose speech. The saved lines can also lack visual evidence after a long delay.
- Formatting, strict Clippy and 134 release tests passed in both CPU and Vulkan builds. The Windows selector checks verified settings after closing and reopening the app at compact and full size and in CPU-safe mode.
- The unsigned Windows ZIP and MSI passed the extraction and startup checks. All 13 hashes matched. The ZIP replay saved 38 words with Vulkan and DirectML, the administrative MSI image saved 20 words with CPU speech and vision, and the launcher started without the Vulkan companion. Installation over an existing copy remains untested.

## Face name continuity in 0.1.7 · 31 December 2026

- A saved name still requires two matching detections. The second can now arrive after 120 ms. An unsuccessful comparison clears the name and starts a short period of quicker checks. Reloading an unchanged gallery no longer interrupts a match. Disabling a profile clears its automatic label immediately.
- A temporary brightness or directional blur correction can support a recent direct match only if the new score clears the normal separation margin, the selected threshold and the default floor. The original crop is required for enrollment and initial recognition. The preview explains a lost match and labels speaking activity separately.
- In the [same-frame comparison](benchmarks/README.md#face-name-continuity-in-017), the name stayed visible for 120 of 121 detections during short lighting changes and 108 during horizontal blur. CPU and DirectML agreed. Both withheld a name on all 435 detections of a different person. The two-profile control switched twice with no incorrect names. Two blur-related losses remain on this short clip.
- Formatting, strict Clippy and 140 release tests passed in each of the CPU and Vulkan builds. The desktop selector checks passed after restart at two window sizes and in CPU-safe mode. The licensed two-person, three-person and overlap replays also passed. Under heavy concurrent inference, additional stress runs showed intermittent missing highlights and lost speaker attribution during a short change of speaker. These checks use licensed fixtures and no personal data.

## Face tracking during Vulkan speech in 0.1.8 · 31 December 2026

- Automatic vision now keeps detection and recognition on the CPU when Vulkan speech is using the Radeon 860M. The speaker model can still run on DirectML. Performance shows the active vision adapter. An explicit provider selection takes precedence.
- In the [30-second dim recording](benchmarks/README.md#face-tracking-during-vulkan-speech-in-018), a saved name appeared at 716 of 718 sampled face timestamps, including all 225 dim views. The transcript assigned 61 of 82 words and withheld 21. One earlier attempt during packaging ended before enrollment could finish. Brief turns and heavy load still warrant review.
- Formatting, strict Clippy and 141 release tests passed in both the CPU and Vulkan builds. All 12 licensed scenarios passed in a fresh Vulkan run. The two short speaker changes kept the name on the correct participant across 353 of 353 sampled views after warm-up. A separate process recognized 23 of 24 saved words from the returning participant and assigned none of a different speaker's 16 words to the profile. The desktop checks covered saved menu choices at two sizes and in CPU-safe mode, plus profile management and corrections at both sizes.
- The optional `-StreamZip` package check compares each entry to the portable folder in memory before launching those files. All 13 manifest hashes matched. The portable replay saved 38 words using Vulkan and DirectML. The administrative MSI image saved 20 words in CPU-safe mode. Startup without the Vulkan companion passed. The unsigned installer still needs an interactive upgrade test.

## Keeping a confirmed name during sustained dim light in 0.1.9 · 31 December 2026

- A visible face can keep a previously confirmed name when the original and brightened views both independently match the profile. A clear start still requires two separate detections. A single adjusted match still expires after 1.2 seconds. With one face, the two lighting checks remain available during speech processing. Multiple faces retain the single check per track.
- In the [four-clip comparison](benchmarks/README.md#keeping-a-confirmed-name-during-sustained-dim-light-in-019), CPU and DirectML kept the confirmed name in all 396 detections at 22% brightness after a clear start. The earlier CPU build kept 48. A different person remained unnamed on all 260 detections per provider. At 14%, each excerpt still lost the name once. Starting in dim light left the profile unconfirmed.
- The first real-time recording test exposed a lost name when speech processing delayed recognition. After the fix, the [30-second replay](benchmarks/README.md#keeping-the-name-while-transcribing) kept the name on all 567 sampled dim views and assigned 67 of 82 saved words to the profile. Fifteen words still had too little evidence to identify a speaker. There were no lost audio frames or speech windows.
- Formatting, strict Clippy and 145 release tests passed in both CPU and Vulkan builds. All 13 licensed scenarios passed, including profile removal, a silent listener and conflicting visible speakers. The selector checks passed after restart at two window sizes and in CPU-safe mode. With two moving mouths and only one audible speaker at a time, the live indicator included the wrong side in 56 polls. Of 49 words outside transitions, five were placed correctly and 44 were withheld or could not be scored. None went to the wrong side in that run.
- Windows verification covered all 13 files in the manifest, all 11 ZIP entries and startup without the Vulkan companion. The portable replay saved 38 words with Vulkan speech. The extracted MSI saved 20 words in CPU-safe mode. Both completed without losing audio. New verification folders can optionally use NTFS compression. The installer remains unsigned and the interactive upgrade path is untested.
