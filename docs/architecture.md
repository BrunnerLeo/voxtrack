# VoxTrack architecture

## One clock per session

The native [desktop](../apps/desktop/src/desktop.rs) controls an [engine](../crates/engine/src/lib.rs) for either camera-only preview or a recording. The supervisor verifies the selected weights, initializes the workers and warms Whisper before starting the capture clock. Every observation carries integer milliseconds relative to the same monotonic `Instant`. The database also records the calendar time of a session. Wall-clock changes cannot reorder speech and video within it.

```mermaid
flowchart LR
  A[Microphone] --> B[Packet ring]
  B --> C[Resample and detect speech]
  C --> D[Whisper windows]
  D --> E[Stable words]
  C --> F[Audio history]
  G[Camera] --> H[Latest frame]
  H --> I[YuNet and tracker]
  I --> J[Time-stamped face crops]
  J --> K[Light-ASD]
  F --> K
  I --> L[SFace on request]
  L <--> P[(Local profiles)]
  K --> M[Speaker evidence by time]
  L --> M
  E --> N[Word attribution]
  M --> N
  N --> O[(Session store)]
  O --> U[Review and export]
  H --> V[Live preview]
```

When a model fails to load, a recording requires usable speech inference. A missing detector leaves the preview available. Missing SFace disables enrollment and matching. Missing Light-ASD leaves attribution unknown. The [replay source](../crates/engine/src/source.rs) used by tests supplies explicit WAV and RGB data to the same workers. It has no path back to a live device.

## Capture and backpressure

| Boundary | Capacity and policy |
| --- | --- |
| [CPAL callback](../crates/audio-capture/src/lib.rs) → DSP | 256 preallocated packets of up to 512 mono samples. The callback downmixes on the stack, timestamps and pushes. A full ring replaces the oldest packet and counts a loss. |
| DSP → partial recognition | One replaceable window. Final work takes priority. Stale partials are discarded. |
| DSP → final recognition | Up to 64 windows in FIFO order with a 16 MiB limit on queued sample buffers. An overflow reports lost speech and increments a counter. The capture callback never waits for the decoder. |
| [Camera](../crates/video-capture/src) → tracking | One latest frame. The UI shares frame storage through `Arc`. Deliberate detection cadence is separate from overwriting an unconsumed frame. |
| Tracking → active speaker | One replaceable job with references to recent grayscale crops. The visual skip counter includes replaced frames and jobs. |
| Audio → active speaker | 384 × 16 ms frames. Device gaps invalidate discontinuous context. |
| AV scores → attribution | A rolling three-minute timeline at 40 ms resolution. Old speech with no remaining evidence stays unknown. |

Windows camera input uses MediaCapture and a real-time MediaFrameReader. The capture worker checks pitch and buffer bounds, converts BGRA to RGB and recycles frame buffers. System-relative timestamps are compared with the performance counter when available. Arrival time is the fallback. Linux uses nokhwa and frame receipt time. The Windows worker retries an unavailable camera. Device disconnects and detector failures invalidate temporary labels and cancel unfinished enrollment. Detector errors can leave the preview running. Visual jobs check the last successful detection time to avoid treating stale or missing video as an empty room.

CPAL supplies callback and capture timestamps. Sample position advances the audio clock between anchors. Large deviations or lost packets drain the FFT tail and start a fresh resampler. Rubato converts input to mono 16 kHz. Earshot scores 256-sample frames. A shared energy gate discards near-digital silence. Disk writes for the optional WAV happen outside the callback. A retry flushes the current utterance, and the recorder can pad gaps with silence.

## Recognition and timing

[Whisper](../crates/transcription/src/lib.rs) uses one state per active model and worker. The desktop can reuse a warm model across recordings with the same path and provider preference. The manager verifies the catalog hash before use. Selected speech and vision devices are independent. The Radeon 860M is preferred in both lists if present. Vulkan IDs and DirectML DXGI IDs need not match. The [ONNX layer](../crates/inference/src/lib.rs) shares one process environment and gives each model a session. A returned accelerator error can reopen the model on CPU and retry the input. A native driver crash can still terminate a process.

When the opened speech model reports Vulkan on a Radeon 860M and **Vision backend** is **Automatic**, YuNet and SFace run on CPU. This lets tracking and name checks continue during long speech dispatches. Light-ASD can still use DirectML on its own worker. Preview alone has no competing speech decoder. Other GPUs, CPU speech and explicit vision settings retain their existing selection rules. The split uses the adapter reported after loading, so a failed attempt to initialize Vulkan does not trigger it. Performance shows the three active providers separately.

[Windowing](../crates/transcription/src/window.rs) uses detected speech, a short preroll and a pause deadline. After a detected pause the next turn restarts the shorter first deadline. Only continuous speech keeps overlap and uses the longer window limit. These limits apply before model compute, scheduling and storage delays.

| Mode | First window per turn | Continuing speech | Overlap | Partial cadence | Pause |
| --- | ---: | ---: | ---: | ---: | ---: |
| Low latency | 2.320 s | 4.912 s | 2.320 s | 0.880 s | 0.368 s |
| Balanced | 2.912 s | 6.752 s | 2.912 s | 1.088 s | 0.496 s |
| Higher accuracy | 10.240 s | 12.800 s | 3.200 s | 1.488 s | 0.688 s |

The decoder joins UTF-8 token pieces, estimates word boundaries from token times and limits the intervals to the supplied audio. The stitcher matches a time-compatible suffix inside the next overlap. Up to three unfinished words near a hard cut remain tentative until the next decode or stop. Later partials leave saved lines unchanged. Timing is approximate, particularly around overlapping voices, compound words and punctuation.

Partial hypotheses use a shorter encoder context. All final decodes keep full context. Higher accuracy requests a four-candidate beam on finals. Under pressure the engine temporarily skips partials, reduces visual cadence and can fall back to greedy decoding. Queued finals can be joined up to 24 seconds when the earlier window continues and all overlapping samples match exactly. A gap or a pause prevents this merge. A single real-time factor compares model duration to window duration. The benchmark also measures actual capture-to-commit lag across words, counting the time spent waiting for context, inference and autosave.

## Visual evidence and identity

[YuNet](../crates/face-tracking/src/yunet.rs) uses a 640-pixel square input independent of preview resolution. Non-maximum suppression keeps up to 24 candidates. The [tracker](../crates/face-tracking/src/lib.rs) scores box overlap, position, size, velocity and age. It projects intermediate crops for up to 180 ms and retains geometric IDs for short gaps up to 1.4 s. A missed detection, ambiguous crossing or long delay can invalidate an identity even if the geometric ID survives.

[Light-ASD](../crates/active-speaker/src/lib.rs) uses two time-aligned inputs.

- Audio uses 16,240 mono samples, with 15 ms of extra context for the last analysis frame. The MFCC input is 100 frames of 13 coefficients at a 10 ms hop.
- When at least three 40 ms frames pass the voice gate, the speaker worker measures RMS on voiced frames. In the range from 0.0001 up to 0.012 of full scale, it targets 0.012 with one gain for the whole window. The gain is capped at 32× and the adjusted peak at 0.8, including the 15 ms tail. Gain at or below one leaves the signal unchanged. This runs on the scratch buffer read from the audio history. It cannot change the gate, decoder input, recorded WAV or input device. The adjusted face-window count is a subset of the scored windows.
- Each subject supplies 25 grayscale crops of 112 × 112 pixels at 40 ms intervals. Too few observations, stale crops or gaps can prevent a confident attribution. A usable-view check screens out very dark or overexposed images.

Inference produces 25 probabilities per evaluated face. Five-frame smoothing, a speech gate and a minimum five-frame run suppress isolated peaks. Multiple tracks can be active concurrently. The UI displays smoothed recent scores and expires old evidence. These model scores and decision rules have no person-level probability calibration.

When exactly two faces have complete evidence, [a timing check](../crates/active-speaker/src/timing.rs) compares changes in the sound with changes in each lower face. It averages four MFCC frames per crop and pools the central 48 × 40 pixels into 4 × 4 blocks. It compares distances between all pairs of frames, subtracting row and column effects and allowing 40 ms of tolerance. A second comparison removes the baseline at each time separation to account for smooth motion.

When two faces are visible, the [live preview](../crates/engine/src/vision/pair.rs) checks timing over at least three model calls spanning 400–850 ms on the same pair. Highlighting both faces requires positive timing evidence for each and two consecutive results with both above the speaking threshold. On the first result after two high scores, a close race over the preceding 400 ms can keep both faces marked uncertain even if the latest 200 ms suggest a winner.

If the lead changes during continuous speech, the preview waits for a second clear result before switching sides. During that check it marks both faces uncertain. It can delay a real handover by one model call. Quiet, two high scores or 850 ms without a clear lead end the earlier lead. A gap over 450 ms, missing timing input, a different track or reacquisition clears the comparison. A new combination of tracks cannot overwrite earlier periods when other faces were visible.

These checks can suppress a highlight. They cannot select a speaker, change a score or affect saved words. Unrelated motion can still confuse the model. Shared audio cannot establish which individual words came from each simultaneous voice.

The [synchronizer](../crates/synchronization/src/lib.rs) prefers complete observations near the middle of overlapping model contexts. It integrates scores over each word, including a small margin. At least three voiced observations are needed. If a third or more contain simultaneous activity, the word stays **Unknown**. A visible speaker needs a mean score of at least 0.70, a lead of 0.32 (the width of the uncertainty band) and consistent evidence. **Off-camera** requires at least four complete low-score observations covering 80% of voiced evidence. Missing video defaults to **Unknown**. There is no separate voice-diarization model. Off-camera speech cannot be linked across turns by voice.

With competing visible tracks, a local lead can be too brief to trust. For a direct match, the leader and the other face must both be present in every voiced sample of the word for the extra check to apply. The other face must reach 0.38 at least once. The synchronizer then checks that same pair up to 520 ms on either side. Each local sample counts twice and each nearby sample counts once. If the other face averages at least 0.38 and the lead falls below 0.32, the word stays **Unknown** with conflicting signals. This step requires at least five additional voiced samples, complete observations, the same tracks and no pause over 200 ms. Each rival is checked separately. It can only withhold an assignment. The original word score and identity evidence remain local.

With exactly two faces, overlap on one side of the word can be hidden by a much clearer lead on the other side. The synchronizer checks the earlier and later intervals separately when both faces reach 0.70 together in at least five voiced samples and at least half the voiced samples of that interval. The rival must also average at least 0.70 there. Combining the word and that interval with equal weight per sample must still yield a margin of 0.32 if the other face averages at least 0.38. The same completeness, continuity and local evidence requirements apply. This check can only withhold a label.

For short, uncertain words, the same track must be visible throughout the voiced observations, with a local mean of at least 0.55 and at least one observation at 0.70 or more. If the padded interval spans at most 900 ms, the synchronizer can check up to 520 ms on either side. It requires at least 12 voiced samples with a mean of 0.70 or higher and at least half above or at that threshold. A gap over 200 ms between voiced samples, an incomplete view, a conflicting identity, an ambiguous face, a lost track or another face at 0.38 or above vetoes this step. Only the original local observations can supply a name. The wider window cannot fill in a missing identity.

The synchronizer counts withheld words separately for incomplete input, competing signals and weak activity. Audio-only words count toward missing evidence and carry a distinct explanation. The optional `speaker.unassigned_reason` survives storage and JSON export. Possible values are `audio_only`, `insufficient_evidence`, `competing_signals`, `weak_activity` and `mixed`. Grouping different reasons on one line produces `mixed` and preserves word times and line breaks. Manual relabeling replaces the speaker and removes the reason. A missing field is valid in earlier sessions.

[SFace](../crates/face-recognition/src/lib.rs) aligns five landmarks and generates a normalized 128-value vector. Enrollment checks image quality, explicit consent and agreement between four samples. Optional matching compares the mean of the two best samples per enabled profile, requires a configurable threshold (initially 0.52), a margin of 0.07 and two consistent matches. Conflicting automatic claims for the same profile are withheld. A single manual assignment takes precedence. An overlapping model window cannot apply a name to earlier observations. A recognized track and a confidently attributed word are separate decisions.

The normal comparison interval is 450 ms. After a first direct match the next detection at least 120 ms later can confirm the same profile. A failed comparison withdraws the suggestion on that check. After a loss, the scheduler can recheck at 120 ms intervals for up to 850 ms. Only real detections count. New tracks, ambiguous crossings, reacquisition and changes to the enabled profiles invalidate evidence. Reopening an unchanged list leaves current matches alone. A gallery revision check prevents the worker from restoring a withdrawn name after an in-flight comparison.

Only a recently confirmed name can use an adjusted image. A dim but intact 112 × 112 crop with usable contrast can receive up to 3× gain. It must pass the image quality check after the adjustment. With one visible face, VoxTrack also checks the unmodified crop. This paired check stays available while speech processing is busy. Multiple tracks allow a single evaluation per face, so an adjusted match in a group cannot refresh the direct observation. A competing profile or an unclear lead there withdraws the name. If both versions independently match the same confirmed participant, the direct observation is fresh and normal 450 ms checks continue. These are two views of one detection. They cannot replace the two separate detections required for a new name.

For directional blur, one visible face with a clear lead and a near miss can receive a sharpening pass when there is spare capacity. Every adjusted result must match the same participant with a score at least as high as both 0.52 and the selected threshold, and a lead of at least 0.07. An adjusted match alone expires 1.2 seconds after the last direct match. Failed checks withdraw the name immediately. The recognition loop uses at most two model evaluations per detection cycle, independent of explicit enrollment.

**One speaker** is a user correction supplied before capture. The desktop holds the pending label in memory. Preview cannot consume it. A recording takes the label into its own engine, skips Light-ASD and saves each decoded word under that label using the usual grouping and time limits. Each saved speaker has the correction flag and no profile or track identifier. The cache and settings never receive the label. This mode works with the microphone alone. If a camera is selected, the existing capture and face recognition preferences still apply.

## Storage and shutdown

The desktop takes an exclusive file lock on its selected data folder. Tokio workers handle tasks such as device enumeration, model installation and loading history. History results are scoped to a request and session. The capture workers have dedicated OS threads. The transcript UI receives appended segments and the latest monitor snapshot. The application stores committed lines even when audio recording is off.

A stop request switches the engine to finishing, drains captured samples, flushes pending text, joins workers and finalizes the session. The completion flag and counts of microphone outages, audio events and lost speech windows are committed together with an optional WAV failure flag. An interrupted or older session has no final capture report. A returned worker error signals the group to stop. If a process terminates abruptly, previously committed rows may be available in History. Profile deletion does not change saved speaker labels. See [privacy](privacy.md) for what is protected and [troubleshooting](troubleshooting.md) for recovery.

See the [tests](../tests/README.md) for fixture sources, [measurements](../benchmarks/README.md) for empirical limitations and [Light-ASD exporter](../tools/light-asd/README.md) for graph reproduction.
