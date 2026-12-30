# Windows performance and accuracy

These are local measurements of VoxTrack 0.1.0. They describe the test machine and the specified inputs. Room acoustics, speaker visibility, input gain, thermal limits, drivers and concurrent work can change the results.

## Test environment

- Lenovo ThinkPad P14s Gen 6 AMD, Ryzen AI 7 PRO 350, 8 cores and 16 logical threads, 64 GB installed memory. Windows 11 Pro x64, build 26300. Rust 1.101.0 stable MSVC, locked dependencies and optimized release builds.
- AMD Radeon 860M, driver 32.0.31044.3001. A second Quadro P400 was visible during the comparison runs. Whisper used the Radeon through Vulkan. ONNX Runtime 1.24.4 used the Radeon through DirectML or CPU. The two providers enumerate hardware independently. No NPU was used.
- Benchmarks ran sequentially without other VoxTrack inference jobs during the timing sweep. Ordinary background activity was present. System CPU load includes other processes. A process working set does not include every driver or GPU allocation.
- Only a short, expressly authorized capture check used the integrated webcam and microphone. It discarded input in memory. All model tests used the [documented licensed and generated inputs](../tests/README.md#inputs-and-credits). No test recording, personal data or transcript text is included with these results.

## What the numbers mean

- **Startup** includes preparation, model verification and warm-up before the session clock starts. **First partial** and **first final** run from the start of capture to the first nonempty partial or first committed transcript. Initial silence adds to both.
- **Word lag** measures each word from its estimated end time through context collection, decode, attribution and database commit. P50 and p95 are upper bounds from 100 ms bins. The final overflow bin uses the maximum. Later words can wait longer than the first line.
- **Real-time factor** for an individual decode is compute time divided by the input window duration. The same sound can be processed more than once. Total decoder work divided by session duration includes partials and overlap. Latency and queue depth are separate measures.
- **Preview FPS** counts frames delivered to the engine. **Tracking FPS** counts completed face detection calls. Video skips include the replacement of an unread camera frame or a pending AV job. Intentional subsampling is separate. A 25 Hz replay cannot demonstrate 30 Hz physical capture.

## Hardware and desktop

The seven-second hardware check received 192 color frames at 1280 × 720, 30.10 FPS over the measured frame span, with a maximum reported frame age of 55 ms. The integrated four-channel 48 kHz microphone yielded 410 resampled 16 ms frames. No discontinuity appeared in the frame times. CPAL reported **one drop or xrun event**. The production microphone path was not tested continuously for two hours.

The native egui QA run used the English fixture, real model inference, an isolated profile directory and a moving preview. With Small Q5 and automatic providers, the compact 800 × 590 window averaged 119.99 repaints/s (1,086 sampled frames, p95 interval 9.07 ms). The 1260 × 806 window averaged 120.00 (1,078 samples, p95 9.04 ms). The test requested continuous repaint, sampled egui frame intervals after two seconds of recording and included screenshot capture. Physical display presentation and click latency were not measured. Idle rendering slows down.

## Speech throughput

Use **Small Q5 with Vulkan** as a starting point on this Radeon. **Base** or **Tiny** leaves more headroom on CPU. Small CPU used almost a full second of compute per second of audio even before live partials. Medium and Large v3 Turbo CPU were slower than real time. An accelerated backend can have higher startup costs.

The [speech example](../crates/transcription/examples/speech_bench.rs) ran the same ten-second English and German inputs in that order. Each model and backend used a fresh process, automatic language detection and six CPU threads. Each fixture had two 1.2 s prefix decodes and three full decodes. We exclude the first pass of each length on each input. Prefix numbers are the mean of two warm measurements. Full-clip numbers are means of four warm measurements. These are isolated model calls. The prefix time excludes waiting for the audio itself.

| Multilingual model | CPU prefix | Vulkan prefix | CPU full | Vulkan full | CPU factor | Vulkan factor |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tiny Q5_1 | 143.5 ms | 79.5 ms | 1.331 s | 0.382 s | 0.133 | 0.038 |
| Base Q5_1 | 295.0 ms | 70.5 ms | 2.785 s | 0.438 s | 0.279 | 0.044 |
| Small Q5_1 | 1,088.5 ms | 208.5 ms | 9.624 s | 1.110 s | 0.962 | 0.111 |
| Medium Q5_0 | 3,222.5 ms | 338.5 ms | 28.257 s | 2.686 s | 2.826 | 0.269 |
| Large v3 Turbo Q5_0 | 5,496.5 ms | 408.5 ms | 45.967 s | 3.227 s | 4.597 | 0.323 |

All warm full-clip calls returned the expected language. Word counts could differ by backend. For Small, the four full Vulkan calls took 965–1,276 ms and the four CPU calls took 9,487–9,689 ms. When changing models, measure partials and finals in the actual meeting environment. One clip cannot establish quality.

## Vision and audiovisual inference

| Task | CPU mean | DirectML mean | Input and comparison |
| --- | ---: | ---: | --- |
| YuNet detection | 11.69 ms | 10.90 ms | 15 warm passes on the NASA image. Both reported one face and a top score of 0.9435. |
| SFace embedding | 15.63 ms | 6.59 ms | 20 warm passes on the same aligned subject. Cross-provider cosine rounded to 1.00000. |
| Light-ASD German | 65.41 ms | 35.97 ms | 17 valid one-face windows, excluding the first for timing |
| Light-ASD English | 68.04 ms | 35.92 ms | 23 valid one-face windows, excluding the first for timing |

These times cover the example’s input preparation and model call after a warm-up. AV timing includes audio feature extraction and crop sampling. Detection and file reads are separate. Maximum absolute differences between AV providers were at most 0.000001 at the reported precision. In the CPU controls, replacing the aligned audio with silence changed scores by 0.7620 and 0.7092 on average for German and English. Replacing the aligned face sequence with constant pixels changed scores by 0.7389 and 0.7078. This demonstrates sensitivity to both inputs on these clips. No population-level recognition or speaker accuracy follows from this control.

## Whole engine at real time

The ten-second inputs ran through VAD, overlapping partial and final recognition, vision, synchronization, protected autosave, stop and a database reload. The application used Small Q5 in Balanced mode with automatic language detection, Radeon Vulkan speech, DirectML vision, detection requested at 12 Hz and active speaker scoring requested at 5 Hz. The source was 640 × 360 RGB at 25 FPS plus 16 kHz PCM. Audio-only throughput in the preceding table does not include these additional workers.

| Capture metric | German | English |
| --- | ---: | ---: |
| Preparation before clock | 1.614 s | 1.612 s |
| First partial | 1.396 s | 1.356 s |
| First saved line | 3.576 s | 3.522 s |
| Median word lag, upper bound | 3.1 s | 2.3 s |
| P95 word lag, upper bound | 4.7 s | 5.0 s |
| Maximum word lag | 5.088 s | 5.032 s |
| Camera / detection calls per second | 24.98 / 12.18 | 24.96 / 11.87 |
| All Whisper calls / total decode time | 7 / 3.501 s | 10 / 6.586 s |
| Words with a visible track / total words | 16 / 20 | 35 / 38 |
| Peak queue / remaining at stop | 1 / 0 | 1 / 0 |
| Final worker drain | 0.113 s | 1.090 s |
| Process working-set peak | 297 MiB | 298 MiB |

Both runs delivered 625 audio blocks and 250 camera frames. There were no dropped audio blocks, overwritten video jobs or dropped final windows. The session reopened with the same rows that were committed. The first-partial and first-final targets were met for both of these examples. The four-second target did not hold across every word. The assigned fraction measures coverage. Correctness requires a separate comparison with the speaker at each timestamp.

### Switching modes and providers

These separate runs use the same ten-second inputs, initial warm-up and automatic language detection. Each cell gives German / English in seconds. Drain measures time after the last block of audio until workers exited. All 14 runs delivered all 625 audio blocks and 250 video frames. All speech queues drained and all segments matched the database after reopening.

| Speech · vision | Mode | First partial | First saved | P95 word lag | Drain |
| --- | --- | ---: | ---: | ---: | ---: |
| Small Vulkan · DirectML | Low latency | 1.23 / 1.17 | 2.90 / 2.86 | 3.50 / 4.80 | 0.11 / 0.68 |
| Small Vulkan · DirectML | Balanced | 1.40 / 1.40 | 3.50 / 3.54 | 4.70 / 4.86 | 0.08 / 0.70 |
| Small Vulkan · DirectML | Higher accuracy | 1.87 / 1.80 | 8.89 / 6.08 | 8.60 / 5.50 | 0.10 / 1.37 |
| Small Vulkan · CPU | Balanced | 1.51 / 1.36 | 3.61 / 3.53 | 4.80 / 4.90 | 0.01 / 0.75 |
| Tiny CPU · CPU | Balanced | 1.36 / 1.30 | 3.64 / 3.61 | 4.30 / 5.00 | 0.01 / 1.37 |
| Base CPU · CPU | Balanced | 1.50 / 1.43 | 4.40 / 4.43 | 5.50 / 6.20 | 0.02 / 4.02 |
| Small CPU · CPU | Balanced | 2.24 / 2.15 | 8.61 / 7.79 | 14.40 / 23.44 | 7.34 / 23.42 |

On CPU alone, start with **Tiny** for live use. Base was near the target on first lines but noticeably behind on later speech. The Small CPU English run used 31.46 seconds of Whisper compute for ten seconds of input. Such a rate can fill the queue during long speech. Do not rely on that configuration for continuous live transcription. Whole-system CPU usage averaged 59–65% on the three accelerated configurations and 79–90% on the CPU-only configurations. These percentages include other software on the machine. System load and thermal conditions varied. Each short replay ran once per setting.

The additional audio-only SAPI prompts had 30 German and 32 English reference words. All three modes returned zero normalized edits with Small Vulkan. First lines took 2.90 / 2.85 s in Low latency, 3.40 / 3.44 s in Balanced and 5.04 / 3.88 s in Higher accuracy. Synthetic speech is useful for detecting regressions but does not estimate human speech accuracy.

## Word accuracy

The [corpus scorer](corpus.rs) uses FLEURS German and US English read speech. The [test guide](../tests/README.md#speech-accuracy-controls) describes the source revision, credits, sampling formula and normalization. Each utterance starts a new VAD and stitcher. The evaluator measures final words before editing. It skips waiting for real time and partial calls. Automatic detection remains enabled for each inference. Edit counts are summed over the reference words in the selected split. These results have a different scope from conversational ASR or diarization benchmarks.

The development comparison used the same 32 systematically spaced rows of each language, 634 German words and 753 US English words. Development samples guided changes to the overlap and energy gate. Earlier balanced code had 186 German and 177 English edits. Keeping more overlap and allowing the next window to finish cut-off words reduced the totals to 71 and 147. Lowering the energy gate for a positive voice decision reduced them to 65 and 90. One quiet English recording accounted for 39 deletions before the gate change and one afterwards.

The original Low latency mode shortened the final encoder context. It had 383 German and 300 English edits on this development sample. The revised path preserves full context for final lines and uses a shorter update interval. That brought the totals down to 98 and 96 on the same recordings.

| Small Q5 Vulkan, development sample | German edits / WER | US English edits / WER |
| --- | ---: | ---: |
| Low latency | 98 / 15.46% | 96 / 12.75% |
| Balanced | 65 / 10.25% | 90 / 11.95% |
| Higher accuracy | 58 / 9.15% | 94 / 12.48% |

A longer window and beam search did not improve every language on this development set. The mode names describe decoder settings. Automatic language choice can also vary between short windows.

## Speaker checks

The [integration tests](../tests/scenes.rs) use known timings, two sources and a static third subject. In the first split-screen tests, English and German alternate at 5 s. A frozen tile represents the inactive person. The score excludes the first 1.35 s and the handover interval from 4.9 to 6.2 s. The timeline is checked using the midpoint of each decoded word and the visual track’s tile. The longer version uses all ten seconds of English speech, a second of silence and ten seconds of German. It omits the first 1.35 s and the transition from 9.9 to 12.2 s. A separate scene mixes the two voices. Multiple simultaneous highlights are allowed. A shared microphone does not yield separated source audio.

| Stable interval comparison | English side | German side | Wrong side |
| --- | ---: | ---: | ---: |
| Five-second turns | 16 | 1 | 0 |
| Five-second turns with a third subject | 16 | 1 | 0 |
| Ten-second turns | 30 | 14 | 0 |

Counts represent recognized words with an observable track in the scored intervals. Five additional scored words in the longer scene were withheld or lacked an observed track. Short handovers offer little evidence for the second voice. The same source clips appear repeatedly. The tests allow unknown labels and do not establish an error rate for a natural meeting.

Neither silent mouth movement nor generated white noise produced final text or speaker highlights. The dark scene left all four lines unknown. With a usable empty view, four out of five lines were off-camera. After the English signal was divided by 64, the engine saved 35 words and attached a visual track to 17. These counts can vary with thread scheduling and input alignment.

Four-sample enrollment, another four samples, rename, a new preview, disabling, re-enabling, mistaken identity rejection and deletion ran in a temporary local store. Reusing the same source supports deterministic software tests. It cannot establish false acceptance or rejection rates in a population. Live monitor polls are correlated. All names, crops and recordings used for validation remain outside source control.

## Reproduce the measurements

On the target Windows computer, prepare the [build environment](../docs/setup.md#build-from-source-on-windows), [fixtures](../tests/README.md) and selected weights. The timing sweep needs all five speech weights. Each run creates a new measurement folder and rejects an existing path. The default is a unique directory in the Windows temporary folder. Use an absolute `-Output` path for a durable copy. No microphone or camera is opened. Do not mix other intensive jobs into a comparison run.

```powershell
. .\scripts\env.ps1
$root = Join-Path $env:LOCALAPPDATA 'VoxTrackBuild'
$env:VOXTRACK_MODELS = Join-Path $root 'models'
$env:VOXTRACK_FIXTURES = Join-Path $root 'media'
$env:VOXTRACK_REFERENCE_DIR = Join-Path $root 'synthetic'
$env:VOXTRACK_FLEURS = Join-Path $root 'fleurs'
cargo run --frozen --release -p inference --example models -- verify $env:VOXTRACK_MODELS tiny base small medium large-v3-turbo yunet sface light-asd
.\benchmarks\run.ps1 -Suite Timings
.\benchmarks\run.ps1 -Suite Replay -Backend cpu -Vision cpu -Model base
.\benchmarks\run.ps1 -Suite Prompts
.\benchmarks\run.ps1 -Suite Corpus -Split dev -Limit 32
.\benchmarks\run.ps1 -Suite Corpus -Split test -Limit 0
.\benchmarks\run.ps1 -Suite Endurance -Repeats 720
```

The [runner](run.ps1) builds the examples with the locked Rust dependencies, saves standard output and diagnostics separately and checks counts, providers and exit status. `-SkipBuild` reuses existing example executables. Use it only with a matching build. An interrupted run has no `finished` field in `run.json`. A partial checkpoint log is insufficient for endurance acceptance. `-Suite Vision` runs just the provider comparisons. `-Suite Replay` runs German then English. `-Mode` selects an ASR setting for replay and corpus runs. `-Split` applies to corpus scoring. See [the test guide](../tests/README.md#speech-accuracy-controls) for the calculation and corpus preparation. Hardware capture and UI automation are separate opt-in tests.
