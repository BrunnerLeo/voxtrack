# Windows performance and accuracy

These local measurements describe the test machine and the specified inputs. Room acoustics, speaker visibility, input gain, thermal limits, drivers and concurrent work can change the results.

## Keeping a confirmed name during sustained dim light in 0.1.9

A visible box can outlast the name inside it. In 0.1.8 an adjusted image could support a recent match for 1.2 seconds. With sustained dim light the original image often missed the brightness check even when the face was still visible. The name then expired.

With one unambiguous face in view, 0.1.9 also checks the raw image when the dim crop has enough contrast and is almost entirely in frame. Only a fresh match on both the original and brightened views can renew that name. Each check requires a clear lead and a score at least as high as both the user threshold and 0.52. A brightened image alone still expires. New names require two clear detections in ordinary light. See [recognition details](../docs/architecture.md) and [test instructions](../tests/README.md#face-name-continuity).

### Controlled lighting changes

Four ten-second excerpts of one participant came from the same licensed English source at 20, 36, 75 and 125 seconds. Enrollment used a separate excerpt at 9 seconds. For each trial, the comparison counted unambiguous face detections over the last 8.2 seconds. The detector ran at a requested 12 Hz with a 0.52 recognition threshold. The same trial code was applied to the original 0.1.8 implementation and to 0.1.9. The 0.1.8 control also reproduced all 12 original comparison lines. The table shows named detections over visible detections.

| Light after 1.8 seconds | 0.1.8 CPU | 0.1.9 CPU | 0.1.9 DirectML |
| --- | ---: | ---: | ---: |
| 22% of original intensity | 48/396 | 396/396 | 396/396 |
| 22% with added noise | 48/396 | 396/396 | 396/396 |
| 14% of original intensity | 48/396 | 180/396 | 180/396 |
| 22% from the first frame | 0/396 | 0/396 | 0/396 |
| Different person, all four conditions | 0/260 | 0/260 | 0/260 |

In each 22% trial starting in good light, same-track name losses fell from four to zero. At 14% each clip still lost the name once. When starting in dim light the known participant stayed unnamed. The other-person control used the German clip. Each 0.1.9 provider also cleared the label on the first new comparison after a switch to an unknown face, a disabled profile or a duplicate profile following sustained dim light. Two enrolled profiles exchanged places twice on a deliberately reused track. Each change withheld the name on the first check and all nine subsequent confirmations were correct.

These exposures are controlled changes to real footage. They do not model every sensor, pose or light source. Detections from the same person in adjacent frames are correlated. None of these fractions is a population accuracy estimate. A face match supplies no proof of speech. VoxTrack can display the right name and still withhold the speaker of a word.

### Keeping the name while transcribing

An early 0.1.9 build restricted each face to one comparison when speech processing fell behind. In the first licensed scene suite the name disappeared during the sustained-light test. Only 71 of 200 sampled dim views kept the label. The other 12 scenarios passed. A longer run reproduced the loss 4.84 seconds into the clip. With only one face in view, the final build keeps the paired lighting check available even when speech processing is busy. Motion sharpening still waits for spare capacity.

The recording test ran three ten-second passes in real time using Whisper Small, English, Higher accuracy, Vulkan speech, CPU detection and recognition, and DirectML active speaker detection. The camera input was a file. Each sample counted a different timestamp with one unambiguous box. A loss means that the same tracked box went from named to unnamed.

| Measurement | Early build | Final build |
| --- | ---: | ---: |
| Named views while dim | 451/580 | 567/567 |
| Named views overall | 567/712 | 696/698 |
| Losses on the same track | 1 | 0 |
| Words with the saved name | 49/82 | 67/82 |
| Words with a visible speaker | 67/82 | 67/82 |
| Unknown words | 15/82 | 15/82 |
| Skipped video updates | 0 | 1 |
| Audio drops and speech windows lost | 0 | 0 |
| Time to finish after capture | 1.21 s | 1.39 s |

The two runs sampled different numbers of updates. Both processed 750 input video frames and 1,875 audio frames. The saved session matched the in-memory result on reopening. The name now covers all 67 words with a visible speaker in this run. The same 15-word count remained unassigned because speaker attribution needs separate evidence. All 13 licensed scenarios passed on the final build, including the ten-second test with 185 of 185 sampled dim views named.

## Face tracking during Vulkan speech in 0.1.8

On the ThinkPad, a long speech operation on the Radeon 860M can delay a face check long enough for a track to expire. With **Automatic** vision and speech actually running on that GPU through Vulkan, VoxTrack now runs YuNet and SFace on the CPU. Light-ASD can still use DirectML. Preview has no speech decoder. Explicit vision choices and other graphics processors keep their previous behavior.

We used the Windows Vulkan build with Whisper Small Q5, a temporary gallery and [licensed replay inputs](../tests/README.md#what-the-tests-check). A match in the preview identifies someone in view. Assigning a word also requires evidence that they spoke.

### A saved name during changes in light

In the [30-second recording](../tests/README.md#longer-recording-with-a-saved-name), the same ten-second excerpt played three times with brief reductions to 22% brightness. The run used fixed English, Higher accuracy, 12 Hz detection and 10 Hz speaker scoring. It sampled one unambiguous face at 718 distinct timestamps. The correct name appeared at 716 of them, including all 225 dim views. No continuously observed track went from named to unnamed. This measure excludes a missing box or a change of track.

The saved transcript assigned 61 of 82 words to the profile and left 21 Unknown. The session reopened with the same rows. All 1,875 audio blocks and 750 video frames arrived. The run dropped no speech windows, skipped no video updates and took 1.51 seconds to finish saving after input ended.

In the separate preview, the profile matched all 38 sampled dim views. Disabling recognition or the profile cleared the name for all 43 checks. It returned after re-enabling both. An earlier test during concurrent packaging stopped when the enrollment worker could not obtain a consistent view of the face. The figures above come from a fresh run without packaging.

The [comparison on fixed detections](#face-name-continuity-in-017) reproduced all five results on CPU and DirectML, including two name losses during horizontal blur. Each backend again withheld a name on all 435 visible detections of a different person. Repeated inputs are useful for comparing builds but cannot predict a new user's recognition rate.

### Short changes of speaker

For the [shared GPU check](../tests/README.md#tracking-with-a-shared-graphics-processor), the enrolled speaker was on the left. The other speaker had about one second of speech in the scored intervals. The table counts distinct sampled face timestamps after warm-up. It excludes words near the handover.

| Visible people | Enrolled face named | Names on other faces | Words on correct side, left / right | Words on wrong side | Withheld or unseen | Skipped video updates |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Two | 181 / 181 | 0 | 16 / 1 | 0 | 0 | 0 |
| Three | 172 / 172 | 0 | 16 / 1 | 0 | 0 | 0 |

In each scene the 16 scored words from the enrolled participant carried the saved name. Both speakers appeared active during their turns. With three faces, the silent third participant never lit up. YuNet and SFace used the CPU and Light-ASD used DirectML.

A separate test froze the enrolled face and played unrelated speech at two volumes. None of the 40 words received the listener's name or track. In the full English and German turns, the app assigned 42 of 49 scored words to the correct side and withheld or missed seven. With both faces visibly speaking but only one audible, eight of 49 scored words went to the correct side and 41 were withheld or unseen. No scored words crossed sides. The live display highlighted both faces together on 24 of 512 polls in that conflicting case.

When a separate process reopened the test gallery on later footage, it showed the name on 608 of 608 preview polls of the enrolled speaker and on none of 524 polls of a different speaker. These polls can repeat the same observation. The profile appeared on 23 of the returning participant's 24 saved words and on none of the other participant's 16 words.

### Comparing vision settings

We repeated the two scenes separately with three vision settings. Speech used Vulkan throughout. The test order was DirectML, CPU, Automatic, then the reverse. Each row covers four scenes. None of the runs transferred the name or assigned a scored word to the wrong side.

| Vision choice | Detection and recognition | Speaking activity | Named / visible after warm-up | Scored words on correct side | Skipped video updates |
| --- | --- | --- | ---: | ---: | ---: |
| Automatic | CPU | DirectML | 701 / 701 | 68 / 68 | 0 |
| CPU | CPU | CPU | 703 / 703 | 68 / 68 | 71 |
| DirectML | DirectML | DirectML | 726 / 726 | 68 / 68 | 4 |

The skip counter includes video frames and speaker checks superseded by newer work. The sampling loop can see a different number of distinct face timestamps on each run. These short trials showed fewer skips with Automatic. They do not establish an accuracy difference between settings or rule out missed turns under heavy load.

### Desktop checks

The full-size and compact profile checks averaged 105.5 and 110.2 frames per second respectively. These are redraw rates in the Windows test app during a scripted interaction, including setup and review. They do not measure camera frame rates. Each run checked participant controls, a one-recording label, reasons for Unknown and corrections to multiple lines. Separate checks at both sizes and in CPU-safe mode confirmed that menu choices persisted after restarting the app.

## Face name continuity in 0.1.7

We ran the [recognition comparison](../tests/README.md#face-name-continuity) on CPU and again with DirectML for both YuNet and SFace. Both runs gave the same counts. These are visible detections carrying a name, measured on a ten-second return clip after enrollment on an earlier excerpt. Both methods used the same detector, tracker, four samples and 0.52 threshold. The reference reproduces the original 0.1.6 crop check, 450 ms interval and two-match confirmation.

| View | Reference named / visible | 0.1.7 named / visible | Name losses before → after |
| --- | ---: | ---: | ---: |
| Original | 115 / 121 | 120 / 121 | 0 → 0 |
| Brightness reduced to 22% | 42 / 121 | 120 / 121 | 5 → 0 |
| Horizontal blur, 19 pixels | 48 / 121 | 108 / 121 | 5 → 2 |
| Brightness reduced to 26%, shifted timing | 90 / 121 | 120 / 121 | 3 → 0 |
| Vertical blur, 15 pixels, shifted timing | 103 / 121 | 120 / 121 | 1 → 0 |

The first name appeared at 120 ms of clip time in each 0.1.7 run, compared with 520 ms in the reference. The detector sampled the 25 fps input about 12 times a second. Changes lasted 760 ms every two seconds from 1.80 s or, in the shifted cases, 1.21 s. We counted a loss each time a previously named detection became unnamed. The reference checked the same visible track at a slower cadence, so the results combine the effect of scheduling and image adjustments. On the vertical test, the earlier checks alone avoided the loss. On the horizontal test, four adjusted checks supported the existing name. Two losses remained.

With only the first participant enrolled, a different person received no name on any of 435 visible detections across the five conditions per backend. Seven controls reused the same confirmed track after a change of person, profile disablement or introduction of a duplicate profile. None of the 21 checks retained the name. A further control enrolled both people, then changed the person in the same track twice at a scheduled comparison. The first comparison of each person withheld the name. All nine confirmed results were correct. A change between comparisons can still take time to appear.

The sample is small and the images repeat. The two main challenges were used during development. These counts describe the fixtures and do not estimate the error rate for a new person, webcam or room. A box can stay while the name disappears, particularly during longer periods of blur or darkness. No speech attribution was measured by this comparison.

## Live speaker changes in 0.1.4

The [preview check](../crates/engine/src/vision/pair.rs) waits for a second clear result when the lead changes between two visible people during continuous speech. Before highlighting both faces, it checks that both remain active. When the overlap ends, it checks the lead over the last 400 ms. It can delay a real switch by one inference. It has no effect on a single visible face, the words decoded or the scores used to save speaker labels.

All ten [standard scenarios](../tests/README.md#what-the-tests-check) passed with the Vulkan build and Whisper Small Q5 in Balanced mode. On the longer English and German turns, 45 of 49 scored words went to the correct side. Four were withheld or unseen. Both the short alternating case and the three-face case assigned 17 of 17 correctly. The mixed soundtrack produced 30 simultaneous highlights in 229 preview polls. An enrolled listener who stayed still received zero of 40 words spoken off camera at two volume levels. In a separate test after a process restart, the saved profile matched 23 of 24 words for the returning speaker and 0 of 16 for a different speaker.

In the standard moving-listener control, both videos showed speech but only one soundtrack was audible. Of 49 scored words, 8 went to the correct side, 41 were withheld or unseen and none crossed sides. The silent face was highlighted on 24 of 538 polls, each time along with the audible face. A preview poll samples the current display state. Many adjacent polls share the same model result.

### When the conflict falls on one side of a word

After the preview change, all [19 stress cases](../tests/README.md#extra-competing-mouth-controls) passed their highlight checks on the first run. The app saved three words on the wrong side in case 18, with the German excerpt starting at second 9 on the left and English at second 36 on the right. It assigned 89 words correctly and withheld or missed 881 of 973 scored words. During the original failing preview case, the silent face was highlighted by itself on 6 of 537 polls and on 20 of 538 when the same input was repeated.

A diagnostic replay reproduced the three wrong assignments while both faces were visible. Strong simultaneous activity just before or just after each word was masked by a much clearer lead on the opposite side of the time window. The [updated check](../docs/architecture.md) evaluates each adjacent interval separately for a pair with sustained simultaneous activity. It can only withhold a result.

We compared both versions of the Rust synchronizer on the same recorded observations, with the original word timestamps. The earlier rule reproduced every scored track assignment. These figures exclude the artificial timing offsets used separately during development.

| Inputs | Rule | Correct side | Wrong side | Withheld or unseen |
| --- | --- | ---: | ---: | ---: |
| 12 conflicting replays | Before | 79 | 3 | 491 |
| Same observations | After | 75 | 0 | 498 |
| Ordinary long and short turns, plus three faces | Before | 79 | 0 | 4 |
| Same observations | After | 79 | 0 | 4 |

The change withheld three wrong labels and four correct ones. All seven came from the conflicting clips. Five of the twelve replays used the pair from case 18. The other seven used the pairings from cases 10, 6, 4, 19, 1, 14 and 2. They reuse source videos. These are development checks, with no estimate of the error rate in a new room.

In a fresh run after this change, **all 19 cases passed** with the original limits. Of 964 scored words, 73 were attributed correctly, none crossed sides and 891 were withheld or unseen. Case 18 had 6 correct assignments and 38 words withheld or unseen. **Coverage remains low** when both videos show speech but only one is audible.

The silent face was highlighted by itself on 68 of 10,215 polls. Both faces were highlighted together on 929 more. For the pair that failed the previous preview limit, the two runs had 9 of 537 and 12 of 538 wrong solo highlights. The [0.1.3 run](#fresh-013-replays) had 135 wrong solo highlights and 1,193 double highlights across 10,212 polls. These are separate real-time replays. Scheduling affects the samples and decoded boundaries, and a passing run cannot rule out a wrong label or a misleading highlight.

### One speaker with video

In a [separate comparison](../tests/README.md#one-speaker-with-video), the same ten seconds of German video played three times per recording. This comparison preceded the last overlap check, which requires two visible faces. Large V3 Turbo used German, Higher accuracy and Vulkan. The face detector ran on DirectML with 12 Hz requested. Automatic speaker scoring used DirectML at a requested 10 Hz. Both passes processed 750 frames, saved all 60 words, and reloaded the transcript with exactly the original labels and timings. No audio or speech windows were dropped.

| Mode | Visible track | Manual label | Unknown | First partial | First saved |
| --- | ---: | ---: | ---: | ---: | ---: |
| Automatic | 50 | 0 | 10 | 2.09 s | 9.81 s |
| One speaker | 0 | 60 | 0 | 2.07 s | 10.85 s |

The ten automatic misses had weak activity evidence. One recovered word is included in the 50 visible words. **One speaker** used the explicit test label for the whole recording, including speech that automatic matching would have left uncertain. The active speaker model made zero calls in this mode. This tests that the requested label is saved. It does not measure facial recognition accuracy. First saved lines took longer than the four-second target in these Higher accuracy runs.

## Competing faces in 0.1.3

If two visible faces look like they are talking, a short dip in one score can give the other face a misleading lead. We checked a stricter [speaker decision](../docs/architecture.md) on two moving videos played side by side. Only one soundtrack was audible. The second turn used the same videos with the other soundtrack. Each replay lasted 21 seconds.

### Comparing the same observations

A diagnostic build collected the final speech and face scores in memory. We compared the previous rule and the new check at the original word timestamps on that same timeline. The earlier rule reproduced the number of correct and incorrect assignments saved in each replay. We also tried timing offsets during development. None of those altered timestamps count in this table.

| Trials | Rule | Correct side | Wrong side | Unassigned or unseen |
| --- | --- | ---: | ---: | ---: |
| 13 development replays | Previous | 87 | 6 | 571 |
| Same observations | With the check | 78 | 0 | 586 |
| 6 additional pairings | Previous | 27 | 5 | 282 |
| Same observations | With the check | 23 | 0 | 291 |

The check withheld **11 incorrect and 13 correct assignments**. Of the 978 words scored outside the warmup and handover intervals, only 101 were assigned under the stricter rule. Most of the withheld correct labels came from showing two different excerpts of the same speaker side by side. With two different people, the previous rule assigned 52 words correctly and one incorrectly. The check kept 51 correct assignments and withheld the error.

This comparison used the Vulkan-enabled build, Whisper Small Q5 in Balanced mode and automatic backend selection. All trials reused two licensed sources. Some pairs were repeated and adjacent words share evidence. These counts describe the selected material. They cannot establish an error rate for a new meeting. The change only affects saved speaker decisions and has no effect on a single visible face, the words decoded or the live highlights. [Replay instructions](../tests/README.md#extra-competing-mouth-controls) include the complete set of pairings.

### Fresh 0.1.3 replays

In the standard suite, 10 of 10 scenarios passed. During the longer English-to-German handover, 42 words went to the correct side, seven were withheld or unseen and none crossed sides. When both videos showed talking mouths and only one was audible, seven of 49 words were attributed. All seven went to the correct side. The quiet English recording assigned 34 of 35 words. The silent enrolled listener received zero of 40 words.

The separate 19-case stress command **failed one live preview check**. It attributed 85 of 970 scored words, with zero wrong-side labels and 885 withheld or unseen. On case 1, the silent tile was highlighted alone on 33 of 538 polls, above the 5% limit. The second run of that pair recorded zero such polls. Across the 19 replays, the silent face was highlighted on 1,328 of 10,212 polls, including 1,193 with both faces highlighted. Polls are correlated. Different scheduling and decoder boundaries can change the number of scored words between runs.

## Quiet speech in 0.1.2

In the first comparison, adjusting quiet speech for Light-ASD reduced **Unknown** assignments from 26 to 7 of 85 words. Reversing the order gave 29 and 5 respectively. Each test used the same three ten-second videos. Only the [speaker worker's audio buffer](../docs/architecture.md) changed. The voice gate, probability thresholds and recognition rules were unchanged.

| Audio | Adjustment | English / 38 | German / 20 | Later English / 27 | Visible / 85 | Unknown | Off-camera |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Quiet, first pair | Off | 19 | 15 | 21 | 55 | 26 | 4 |
| Quiet, first pair | On | 32 | 19 | 26 | 77 | 7 | 1 |
| Quiet, reverse order | On | 35 | 19 | 26 | 80 | 5 | 0 |
| Quiet, reverse order | Off | 18 | 15 | 21 | 54 | 29 | 2 |
| Original level | Off | 30 | 18 | 26 | 74 | 11 | 0 |
| Original level | On | 36 | 18 | 26 | 80 | 5 | 0 |

The baseline was [89bae42](https://github.com/BrunnerLeo/voxtrack/commit/89bae42b8ea7c1f40ee48465d5a1b5c6b0ff4843). The comparison build added the bounded level adjustment before computing the speaker features. [Replay instructions](../tests/README.md#quiet-speech-comparison) describe the amplitude changes. Whisper Small Q5 ran in Balanced mode with fixed language, Vulkan speech and DirectML vision on the Radeon 860M. Detection was set to 12 Hz and speaker scoring to 10 Hz. No audio or speech windows were dropped in these 18 runs.

Each language column counts words assigned to the visible track. Recognition was off. The two English excerpts feature the same person. Repeated inputs are correlated, system load varied and reducing the level of a clean recording does not reproduce room noise, echo or microphone distortion. The comparison measures speaker assignment on these clips. It cannot establish name accuracy, text accuracy or performance on another recording.

A separate end-to-end control assigned 32 of 35 quiet English words to a visible track. The saved WAV matched all 160,000 input samples. Low-level white noise produced no words or active highlights. The enrolled listener received zero of 40 words across two runs with another person's speech, once at each volume. In the harder two-moving-face control, only 7 of 51 words in the scored intervals were assigned. All seven went to the correct side, but the live display also highlighted the wrong side on 66 polls. Competing motion remains a limitation. Review labels before sharing.

### Large V3 Turbo on quiet German speech

For this check, we selected German and Higher accuracy and used the same detection frequencies, hardware and backends as above. Each run replayed the same ten seconds of German video in a fresh process. For the quieter version we divided the audio amplitude by 64. We ran [89bae42](https://github.com/BrunnerLeo/voxtrack/commit/89bae42b8ea7c1f40ee48465d5a1b5c6b0ff4843) first, [0.1.2](https://github.com/BrunnerLeo/voxtrack/commit/fe3d64363fdf185b697eac65ef207058d72fdb41) twice, then the earlier build again.

| Input | Before, both trials | 0.1.2, both trials |
| --- | ---: | ---: |
| Quiet | 15 visible, 5 Unknown | 20 visible, 0 Unknown |
| Original level | 19 visible, 1 Unknown | 19 visible, 1 Unknown |

Each cell gives the counts **per run**. All eight runs produced 20 words, with no Off-camera assignments and no dropped audio or speech windows. On the quiet input, the updated speaker worker adjusted 62 of 62 face checks. At the original level it adjusted one of 62. These are repeated measurements on a single clip. The comparison says nothing about the identity behind a label or the accuracy of the words.

The direct two-face test above used the standard source positions. In a separate [moving face check](../tests/fixtures.ps1) using seconds 36 and 75 of the same English source as two tiles, a run gave one word to the silent tile. Repeats sometimes produced no wrong labels and few positive labels. A clean run on one composite does not establish reliable separation of two moving mouths.

## Speaker attribution update in 0.1.1

The [licensed replays](../tests/README.md) below used Small Q5, Balanced mode, Vulkan speech and DirectML vision on the Radeon 860M. The direct and additional columns count words on the **same** decode. Additional words needed [nearby speech evidence](../docs/architecture.md). A visible track can be anonymous. None of these counts measure name accuracy or transcription word error rate.

| Input | Words | Direct | Additional | Unknown |
| --- | ---: | ---: | ---: | ---: |
| English | 38 | 33 | 0 | 5 |
| German | 20 | 16 | 1 | 3 |
| Later English appearance | 27 | 23 | 3 | 1 |
| Alternating tiles, one minute | 192 | 163 | 8 | 21 |

For the minute replay, 14 words near boundaries were excluded from the side check. Of the 178 scored words, 137 were assigned correctly on the left and 22 on the right, 19 were withheld and none went to the wrong side. Both people were visible and the listener's tile was still. One short scripted example cannot establish a general error rate. A separate test enrolled a visible, stationary listener and paired that image with someone else's audio. Zero of the 20 words were assigned to the listener.

### German delivery time with Large v3 Turbo

The [fixed-language replay](../tests/README.md#speaker-checks-with-a-fixed-speech-language) used the same ten-second German fixture in each new process. Speech ran on the Radeon 860M with Vulkan. Detection and active speaker inference used DirectML. Requested rates were 12 Hz for face detection and 10 Hz for speaker scoring. Times start at capture, after model preparation. The last column counts time spent finishing the transcript after the input ended.

| Run | Mode | First partial | First saved line | Tracking per second | System CPU | Drain |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | Higher accuracy | 2.18 s | 11.27 s | 12.05 | 80% | 1.32 s |
| 2 | Balanced | 1.85 s | 6.47 s | 9.48 | 97% | 0.62 s |
| 3 | Balanced | 1.83 s | 5.93 s | 9.40 | 86% | 0.15 s |
| 4 | Higher accuracy | 2.11 s | 10.12 s | 12.10 | 75% | 0.17 s |

In all four runs 19 of 20 words were assigned to the visible track, including one using nearby evidence. One word had weak speech evidence. No audio or speech windows were dropped. The first saved line missed the four-second target in both modes. Balanced saved it earlier on this clip. The system was under varying load, including Windows packaging work, and two runs per mode cannot establish a typical latency. A count of assigned words says nothing about text errors. See [speech accuracy](#model-choice-on-the-development-sample) for a separate comparison.

## Original 0.1.0 measurements

## Results at a glance

**Start with Whisper Small Q5, Balanced and automatic providers on the Radeon 860M.** Across four short German and English replays the first partial appeared 1.28–1.69 s after capture began and the first line was saved after 3.45–4.03 s. Engine preparation took another 1.65–6.56 s. On CPU alone, try Tiny. Small on CPU took 24.11 s after the English input ended to finish queued work.

| Test | Measured result |
| --- | --- |
| Held-out FLEURS read speech | 18.13% German and 9.63% US English word error rate, with automatic language selection |
| Two hours, one person, Balanced, detection set to 12 Hz | 14,400 saved words, 9.83 tracking calls/s and 5.7 s p95 word lag |
| Two hours, two people, Low latency, detection set to 15 Hz | 22,126 saved words, 10.92 tracking calls/s and 4.5 s p95 word lag |
| Speaker labels, two-person replay | 18,190 of 20,727 words in stable intervals on the expected side, 2,537 withheld, none on the wrong side. |
| Native rendering and capture | 119.66 or more repaints/s in three UI runs. A separate brief physical check delivered 30.10 FPS and reported one microphone event. |

Both two-hour replays ended with empty speech queues and no audio or final-window losses. These loops used repeated licensed videos. They did not exercise a live webcam or microphone for two hours. Active speaker labels remain suggestions. In the challenging two-moving-face controls the system sometimes withheld every label.

## Test environment

- Lenovo ThinkPad P14s Gen 6 AMD, Ryzen AI 7 PRO 350, 8 cores and 16 logical threads, 64 GB installed memory. Windows 11 Pro x64, build 26300. Rust 1.101.0 stable MSVC, locked dependencies and optimized release builds.
- AMD Radeon 860M, driver 32.0.31044.3001. An additional Quadro P400 was visible during the comparison runs. Whisper used the Radeon through Vulkan. ONNX Runtime 1.24.4 used the Radeon through DirectML or CPU. The two providers enumerate hardware independently. No NPU was used.
- Benchmarks ran sequentially without other VoxTrack inference jobs during the timing sweep. Ordinary background activity was present. System CPU load includes other processes. A process working set does not include every driver or GPU allocation.
- Only a short, expressly authorized capture check used the integrated webcam and microphone. It discarded input in memory. All model tests used the [documented licensed and generated inputs](../tests/README.md#inputs-and-credits). No test recording, personal data or transcript text is included with these results.

The Windows packages, standard tests, native QA and scene checks used [revision 3e1e2bc](https://github.com/BrunnerLeo/voxtrack/tree/3e1e2bcd4bd1394280b0007647f808a5d35d2dc6). The speech timings, short model replays, one-person endurance run and held-out speech tests used [8ce7800](https://github.com/BrunnerLeo/voxtrack/tree/8ce7800f4a85bfaab46288b3fafc7580a5b0b4da), which adds measurement code and reuses an existing build shell. Application code and dependency versions are identical. The tracking-rate trials and the two-person endurance run use a [later benchmark](https://github.com/BrunnerLeo/voxtrack/tree/11067140252d62e2c071ec3bb5436e72f823d898) that exposes the existing face detection setting. The earlier development mode comparison used [10d2bc9](https://github.com/BrunnerLeo/voxtrack/tree/10d2bc97d223719b377a3dce1e2ec09b1d1e95cd). Its Balanced run was recorded with a modified worktree. The later model comparison repeats that configuration in the clean 8ce7800 checkout. Hardware capture, desktop QA, model timings and engine replay are separate experiments. The [measurements](windows-0.1.0.json), [one-person checkpoints](endurance-minutes.csv) and [two-person checkpoints](meeting-minutes.csv) contain aggregate data only.

For a quick consistency check after cloning, run `pwsh -NoProfile -File .\benchmarks\check-report.ps1` from the repository root. The [checker](check-report.ps1) reads the published counts, checkpoint tables and word error rates without loading models or opening devices. It does not rerun inference.

## What the numbers mean

- **Startup** includes preparation, model verification and warm-up before the session clock starts. **First partial** and **first final** run from the start of capture to the first nonempty partial or first committed transcript. Initial silence adds to both.
- **Word lag** measures each word from its estimated end time through context collection, decode, attribution and database commit. P50 and p95 are upper bounds from 100 ms bins. The final overflow bin uses the maximum. Later words can wait longer than the first line.
- **Real-time factor** for an individual decode is compute time divided by the input window duration. The same sound can be processed more than once. Total decoder work divided by session duration includes partials and overlap. Latency and queue depth are separate measures.
- **Preview FPS** counts frames delivered to the engine. **Tracking FPS** counts completed face detection calls. Video skips include the replacement of an unread camera frame or a pending AV job. Intentional subsampling is separate. A 25 Hz replay cannot demonstrate 30 Hz physical capture.

## Hardware and desktop

The seven-second hardware check received 192 color frames at 1280 × 720, 30.10 FPS over the measured frame span, with a maximum reported frame age of 55 ms. The integrated four-channel 48 kHz microphone yielded 410 resampled 16 ms frames. No discontinuity appeared in the frame times. CPAL reported **one drop or xrun event**. The production microphone path was not tested continuously for two hours.

The native egui QA runs used the English fixture, real model inference with Small Q5, a moving preview and isolated profile directories. Each window sampled egui frame intervals after two seconds of recording. Screenshots were enabled. The Vulkan runs exercised the participant workflow including consent and deletion. The CPU-safe run used a longer input to exercise a busy speech queue.

| Native QA | Repaints/s | Samples | P95 interval | Saved lines |
| --- | ---: | ---: | ---: | ---: |
| Vulkan, 800 × 590 | 119.99 | 1,145 | 9.25 ms | 9 |
| Vulkan, 1260 × 806 | 119.66 | 1,072 | 9.22 ms | 9 |
| CPU-safe, standard window | 119.86 | 5,384 | 9.05 ms | 15 |

The test requested continuous repaint. Physical display presentation and click latency were not measured. Idle rendering slows down.

The packaged ZIP and MSI were extracted and checked separately. Both matched all eleven release files and passed normal and CPU-safe self-checks. The portable ZIP replay saved eight segments with 38 English words using Vulkan and DirectML. The MSI administrative image saved five segments with 20 German words on CPU. The normal launcher also started a CPU build when its Vulkan companion was absent. Administrative extraction does not exercise interactive installation, upgrade or uninstall.

## Speech throughput

Use **Small Q5 with Vulkan** as a starting point on this Radeon. **Base** or **Tiny** leaves more headroom on CPU. Small on CPU took slightly longer than the duration of the input even before live partials. Medium and Large v3 Turbo CPU were slower than real time. An accelerated backend can have higher startup costs.

The [speech example](../crates/transcription/examples/speech_bench.rs) ran the same ten-second English and German inputs in that order. Each model and backend used a fresh process, automatic language detection and six CPU threads. Each fixture had two 1.2 s prefix decodes and three full decodes. We exclude the first pass of each length on each input. Prefix numbers are the mean of two warm measurements. Full-clip numbers are means of four warm measurements. These are isolated model calls. The prefix time excludes waiting for the audio itself.

| Multilingual model | CPU prefix | Vulkan prefix | CPU full | Vulkan full | CPU factor | Vulkan factor |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tiny Q5_1 | 150.5 ms | 75.0 ms | 1.434 s | 0.394 s | 0.143 | 0.039 |
| Base Q5_1 | 311.0 ms | 113.0 ms | 2.969 s | 0.605 s | 0.297 | 0.061 |
| Small Q5_1 | 1,132.5 ms | 242.0 ms | 10.224 s | 1.471 s | 1.022 | 0.147 |
| Medium Q5_0 | 3,253.5 ms | 427.0 ms | 29.242 s | 3.204 s | 2.924 | 0.321 |
| Large v3 Turbo Q5_0 | 5,528.5 ms | 540.5 ms | 48.763 s | 3.722 s | 4.876 | 0.372 |

40 out of 40 warm full-clip calls returned the expected language. Word counts could differ by backend. For Small, the four full Vulkan calls took 1,169–1,863 ms and the four CPU calls took 10,052–10,469 ms. When changing models, measure partials and finals in the actual meeting environment. One clip cannot establish quality.

## Vision and audiovisual inference

| Task | CPU mean | DirectML mean | Input and comparison |
| --- | ---: | ---: | --- |
| YuNet detection | 15.37 ms | 14.71 ms | 15 warm passes on the NASA image. CPU / DirectML reported 1 / 1 faces and top scores of 0.9435 / 0.9435. |
| SFace embedding | 17.39 ms | 7.09 ms | 20 warm passes on the same aligned subject. Cross-provider cosine rounded to 1.00000. |
| Light-ASD German | 86.40 ms | 36.26 ms | 17 valid one-face windows, excluding the first for timing |
| Light-ASD English | 80.87 ms | 36.37 ms | 23 valid one-face windows, excluding the first for timing |

These times cover the example’s input preparation and model call after a warm-up. AV timing includes audio feature extraction and crop sampling. Detection and file reads are separate. The largest absolute difference between AV providers was 0.000001 at the reported precision. In the CPU controls, replacing the aligned audio with silence changed scores by 0.7620 and 0.7092 on average for German and English. Replacing the aligned face sequence with constant pixels changed scores by 0.7389 and 0.7078. This demonstrates sensitivity to both inputs on these clips. No population-level recognition or speaker accuracy follows from this control.

## Whole engine at real time

The ten-second inputs ran through VAD, overlapping partial and final recognition, vision, synchronization, protected autosave, stop and a database reload. The application used Small Q5 in Balanced mode with automatic language detection, Radeon Vulkan speech, DirectML vision, detection requested at 12 Hz and active speaker scoring requested at 5 Hz. The source was 640 × 360 RGB at 25 FPS plus 16 kHz PCM. Audio-only throughput in the preceding table does not include these additional workers.

| Capture metric | German | English |
| --- | ---: | ---: |
| Preparation before clock | 6.560 s | 1.648 s |
| First partial | 1.427 s | 1.284 s |
| First saved line | 3.696 s | 3.446 s |
| Approximate time from engine start to first partial | 7.99 s | 2.93 s |
| Approximate time from engine start to first saved line | 10.26 s | 5.09 s |
| Median word lag, upper bound | 3.0 s | 2.1 s |
| P95 word lag, upper bound | 4.6 s | 3.5 s |
| Maximum word lag | 5.022 s | 3.618 s |
| Camera / detection calls per second | 25.01 / 12.12 | 24.99 / 11.50 |
| All Whisper calls / total decode time | 7 / 3.426 s | 9 / 6.179 s |
| Words with a visible track / total words | 16 / 20 | 31 / 38 |
| Peak queue / remaining at stop | 1 / 0 | 1 / 0 |
| Final worker drain | 0.087 s | 0.997 s |
| Process working-set peak | 338 MiB | 298 MiB |

Each replay launched a new process. Timings from engine start add the first observed Recording transition to the measured session latency. The polling interval was about 32 ms. These are estimates for this test setup. They exclude user interaction, model installation and any costs of opening physical capture devices. Session latency alone leaves out startup, which was substantial for the first German run.

Both runs delivered 625 audio blocks and 250 camera frames. There were no dropped audio blocks or lost final windows. The session reopened with the same rows that were committed. Both examples met the first-partial and first-final targets. The maximum word lag includes waiting for the rest of the window. The assigned fraction measures coverage. Correctness requires a separate comparison with the speaker at each timestamp.

### Switching modes and providers

These separate runs use the same ten-second inputs, initial warm-up and automatic language detection. Each cell gives German / English in seconds. Drain measures time after the last block of audio until workers exited. All 14 runs delivered all 625 audio blocks and 250 video frames. All speech queues drained and all segments matched the database after reopening.

| Speech · vision | Mode | First partial | First saved | P95 word lag | Drain |
| --- | --- | ---: | ---: | ---: | ---: |
| Small Vulkan · DirectML | Low latency | 1.17 / 1.05 | 2.85 / 2.79 | 3.50 / 3.90 | 0.08 / 2.12 |
| Small Vulkan · DirectML | Balanced | 1.43 / 1.28 | 3.70 / 3.45 | 4.60 / 3.50 | 0.09 / 1.00 |
| Small Vulkan · DirectML | Higher accuracy | 2.02 / 1.84 | 9.68 / 6.19 | 9.40 / 5.68 | 0.12 / 1.74 |
| Small Vulkan · CPU | Balanced | 1.51 / 1.44 | 3.70 / 3.66 | 5.00 / 3.90 | 0.01 / 1.63 |
| Tiny CPU · CPU | Balanced | 1.37 / 1.30 | 3.65 / 3.65 | 4.30 / 3.40 | 0.00 / 1.67 |
| Base CPU · CPU | Balanced | 1.55 / 1.46 | 4.50 / 4.49 | 5.10 / 6.10 | 0.00 / 6.01 |
| Small CPU · CPU | Balanced | 2.29 / 2.32 | 8.53 / 9.19 | 16.20 / 24.13 | 9.19 / 24.11 |

On CPU alone, start with **Tiny** for live use. The Small CPU English run used 32.89 seconds of Whisper compute for ten seconds of input. Such a rate can fill the queue during long speech. Do not rely on that configuration for continuous live transcription. Mean whole-system CPU use ranged from 33% to 81% for Small Vulkan with DirectML and from 88% to 93% for CPU-only runs. The percentages include other software on the machine. System load and thermal conditions varied. Each short replay ran once per setting.

None of the 14 runs reported an audio event, lost final speech window or replaced visual job. The lowest mean detection rate across these runs was 9.66 Hz. Drain is reported to hundredths of a second, so very short waits may round to zero.

### Longer speech and pauses

A separate one-minute German replay compared the first-line deadline being applied once per session with restarting it after every detected pause. On a repeat with no concurrent build, the p95 lag upper bound changed from 7.0 to 4.6 s. The median changed from 3.5 to 3.0 s. Both runs saved 120 words. The revised setting made 42 Whisper calls instead of 37. The system was under a different load on each run and the repeated audio limits how far these timings generalize. The revised policy is used in the tables above.

### Synthetic regression check

The additional audio-only SAPI prompts had 30 German and 32 English reference words. Synthetic voices are useful for detecting regressions. Use the human-speech results below when comparing accuracy. Each cell gives German / English.

| Small Vulkan | First partial (s) | First saved (s) | Word edits |
| --- | ---: | ---: | ---: |
| Low latency | 1.43 / 1.40 | 2.79 / 2.73 | 0 / 1 |
| Balanced | 1.34 / 2.09 | 3.35 / 3.61 | 0 / 0 |
| Higher accuracy | 2.44 / 2.31 | 5.79 / 4.28 | 0 / 1 |

### Live latency by model

In a separate sweep, each model processed the same ten-second German and English inputs through the whole engine, including the video and database workers. All used Balanced mode, automatic language selection, Radeon Vulkan, DirectML and the default 12 Hz detection request. The order was Tiny through Large v3 Turbo, German then English, one process per clip. Each cell gives German / English in seconds. The first partial and first saved line are timed from capture. Add preparation time for an estimate from startup.

| Q5 model | Preparation | First partial | First saved | P95 word lag | Drain |
| --- | ---: | ---: | ---: | ---: | ---: |
| Tiny | 1.91 / 1.84 | 1.34 / 1.23 | 3.21 / 3.16 | 3.90 / 2.90 | 0.16 / 0.27 |
| Base | 1.88 / 1.58 | 1.40 / 1.32 | 3.39 / 3.22 | 4.00 / 3.00 | 0.11 / 0.62 |
| Small | 3.51 / 2.30 | 1.69 / 1.44 | 4.03 / 3.80 | 5.30 / 4.40 | 0.14 / 2.03 |
| Medium | 4.79 / 3.27 | 1.90 / 1.76 | 5.23 / 5.21 | 7.90 / 7.10 | 1.29 / 8.57 |
| Large v3 Turbo | 4.02 / 4.02 | 2.11 / 2.11 | 7.05 / 7.13 | 8.00 / 11.80 | 1.35 / 10.74 |

All ten runs received full inputs, drained the queue, reopened the saved transcript and reported no audio events or lost speech windows. Whole-system CPU usage averaged 69.0% to 90.0% across the runs. Load, thermal conditions and disk caching varied. These short clips can reveal a slow configuration but cannot establish long-term performance.

For live use on this ThinkPad, **Small** kept first-line latency close to four seconds across both sweeps and made fewer errors than Tiny or Base on the [development sample](#model-choice-on-the-development-sample). **Medium** and **Large v3 Turbo** took over five and seven seconds respectively to save the first line. They also needed another 8.57 and 10.74 seconds after the ten-second English input ended. The timing of isolated ten-second decodes alone understates the cost of processing overlapping windows and live partials.

## Word accuracy

The [corpus scorer](corpus.rs) uses FLEURS German and US English read speech. The [test guide](../tests/README.md#speech-accuracy-controls) describes the source revision, credits, sampling formula and normalization. Each utterance starts a new VAD and stitcher. The evaluator measures final words before editing. It skips waiting for real time and partial calls. Automatic detection remains enabled for each inference. Edit counts are summed over the reference words in the selected split. These results have a different scope from conversational ASR or diarization benchmarks.

The development comparison used the same 32 systematically spaced rows of each language, 634 German words and 753 US English words. Development samples guided changes to the overlap and energy gate. Earlier balanced code had 186 German and 177 English edits. Keeping more overlap and allowing the next window to finish cut-off words reduced the totals to 71 and 147. Lowering the energy gate for a positive voice decision reduced them to 65 and 90. One quiet English recording accounted for 39 deletions before the gate change and one afterwards.

The original Low latency mode shortened the final encoder context. It had 383 German and 300 English edits on this development sample. The revised path preserves full context for final lines and uses a shorter update interval. That brought the totals down to 98 and 96 on the same recordings. The final change restarts the shorter first deadline after each pause in all modes. The table shows the effects of the combined changes.

| Small Q5 Vulkan, development sample | German edits / WER | US English edits / WER |
| --- | ---: | ---: |
| Low latency | 102 / 16.09% | 106 / 14.08% |
| Balanced | 66 / 10.41% | 90 / 11.95% |
| Higher accuracy | 58 / 9.15% | 94 / 12.48% |

The mode names describe decoder settings. Automatic language choice can vary between short windows. Higher accuracy uses a longer window and beam search, which can still produce more errors on individual inputs.

### Full held-out test split

After fixing the decoder and overlap settings, we evaluated all 1,509 recordings (4.93 hours) once with **Whisper Small Q5, Balanced, automatic language selection and Vulkan**. These recordings were separate from the development split. No rows were skipped. Every final word had a positive time interval.

| Language | Clips | Reference words | Substitutions | Deletions | Insertions | Edits | WER |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| German | 862 | 18,711 | 2,063 | 278 | 1,052 | 3,393 | **18.13%** |
| US English | 647 | 14,571 | 868 | 163 | 372 | 1,403 | **9.63%** |

The pooled rate was 14.41% (4,796 edits across 33,282 reference words). All recordings produced text. Of 5,029 decoder calls, 4,848 returned the expected language. Individual recordings can require several calls. The wall time inside the scorer was 129.8 minutes. This offline measurement excludes real-time pacing, live partials, camera inference and speaker assignment. FLEURS uses read speech. Meeting crosstalk, accents, names and German compounds can have different error rates.

### Model choice on the development sample

After the held-out evaluation, we compared the five models on the same 32 development clips per language. The first five rows use automatic language selection. Only the last row gives Whisper the known language for each recording. All ran on the Radeon through Vulkan. No final speech window used a reduced encoder context. The sample is small and was used during development. Treat differences as a guide to testing on your own material.

| Q5 model, Balanced | German edits / WER | US English edits / WER | Pooled WER | Decode / audio |
| --- | ---: | ---: | ---: | ---: |
| Tiny | 227 / 35.80% | 161 / 21.38% | 27.97% | 0.099× |
| Base | 158 / 24.92% | 118 / 15.67% | 19.90% | 0.162× |
| Small | 66 / 10.41% | 90 / 11.95% | 11.25% | 0.392× |
| Medium | 47 / 7.41% | 97 / 12.88% | 10.38% | 0.797× |
| Large v3 Turbo | 55 / 8.68% | 78 / 10.36% | 9.59% | 1.201× |
| Small, language specified | 63 / 9.94% | 91 / 12.08% | 11.10% | 0.228× |

The last column divides total decode time by the 690.2 seconds of audio in the two development subsets. A ratio above 1 means that final speech decoding alone took longer than the recordings. This workload includes overlapping windows, skips live partials and runs with no video. See the [whole-engine comparison](#live-latency-by-model) for the delay before text appeared while video was running.

Small reproduced the earlier Balanced counts of 66 German and 90 English edits in a clean checkout. Specifying the language saved substantial decoder time in this run and changed the combined error count by just two words, from 156 to 154. If everyone speaks one language, try choosing it in advance. Keep automatic selection for mixed-language meetings.

Medium had the fewest German edits. Large v3 Turbo had the fewest US English and pooled edits, yet its German result included 40 deletions compared with nine for Small. These differences come from one development sample. The only model scored on the full held-out split was Small with automatic language selection.

## Speaker checks

The [integration tests](../tests/scenes.rs) use known timings, two sources and a static third subject. In the first split-screen tests, English and German alternate at 5 s. A frozen tile represents the inactive person. The score excludes the first 1.35 s and the handover interval from 4.9 to 6.2 s. The timeline is checked using the midpoint of each decoded word and the visual track’s tile. The longer version uses all ten seconds of English speech, a second of silence and ten seconds of German. It omits the first 1.35 s and the transition from 9.9 to 12.2 s. A separate scene mixes the two voices. Multiple simultaneous highlights are allowed. A shared microphone does not yield separated source audio.

| Stable interval comparison | English side | German side | Wrong side | Unassigned or unobserved |
| --- | ---: | ---: | ---: | ---: |
| Five-second turns | 16 | 1 | 0 | 0 |
| Five-second turns with a third subject | 16 | 1 | 0 | 0 |
| Ten-second turns | 29 | 14 | 0 | 8 |

Counts represent recognized words. The score uses each persisted speaker’s visual track. A missing label or a track absent from the observations contributes to the last column. The mixed-voice scene had 32 simultaneous highlights across 229 stable monitor samples. Polls are correlated. Short handovers offer little evidence for the second voice.

Neither silent mouth movement nor generated white noise produced final text or speaker highlights. The dark scene left all 5 lines unknown. With a usable empty view, 5 out of 5 lines were off-camera. After the English signal was divided by 64, the engine saved 35 words and attached a visual track to 14.

The gallery workflow tested four-sample enrollment, another four samples, rename, a new preview, disabling, re-enabling, rejection of a different subject and deletion in a temporary local store. The saved name appeared on 4 of 9 transcript segments in the enrolled test. Reusing the same source cannot establish false acceptance or rejection rates in a population. Test identities, face crops and recordings are excluded from the repository.

### Two moving faces, one audible voice

The [extra controls](../tests/README.md#extra-competing-mouth-controls) replay the **same moving faces twice**, first with only the left audio and then only the right. Timing exclusions are the same as for the long handover. The two English excerpts in the third row show the same person at different moments. These controls stress the model with artificial dubbing. The final column counts a silent face shown as active, including when both faces were highlighted.

| Moving tiles, left / right source start | Assigned left | Assigned right | Wrong side | Unassigned or unobserved | Incorrect live highlights / polls |
| --- | ---: | ---: | ---: | ---: | ---: |
| English 9 s / German 9 s | 5 | 2 | 0 | 44 | 74 / 538 |
| English 20 s / German 4 s | 0 | 0 | 0 | 47 | 92 / 537 |
| English 36 s / English 75 s | 2 | 4 | 0 | 49 | 60 / 537 |
| English 125 s / German 9 s | 12 | 3 | 0 | 25 | 58 / 538 |

These are development controls. A trial rule that used timing to pick one of two active faces increased coverage on the first input but made false assignments on the others. The release uses that cue only to warn about uncertainty in the preview. It also requires a clearer lead for saved words. The original goal of five labels per side was unreliable on the dubbed cases. The test allows abstention and rejects wrong-side assignments. The ordinary long-turn test retains the five-word minimum per side. Counts can vary with scheduling, camera visibility and speech recognition. **Review speaker labels**, especially when two mouths are moving at once.

### Restart and a later appearance

In the [restart test](https://github.com/BrunnerLeo/voxtrack/blob/5f4920c790b7f5f2626f5493a80e3e8d1f4b0726/tests/scenes.rs), one process enrolled four samples from the early English extract. A second process opened a copy of the closed, protected test database. It saw the enrolled person in a different excerpt of the same video, alongside the other participant. After the first 1.35 s, the saved profile appeared in 612 of 612 visible observations of the returning person, and 0 of 527 observations of the other participant. In the scored turns, 21 of 24 words from the returning person and 0 of 16 from the other person received that profile. After clearing the profiles, a new preview found no match. The lighting and camera were similar across the two excerpts. Polls from the same track are correlated.

## Two-hour real-time replay

The [replay example](../crates/engine/examples/replay.rs) ran a ten-second German interview excerpt 720 times in a single recording session. It used the real-time clock, Whisper Small Q5 in Balanced mode with automatic language selection, Radeon Vulkan speech, DirectML detection and active speaker inference, encrypted local autosave and the normal worker shutdown. No live hardware, UI, WAV retention or enrolled profiles were involved. The previous interrupted attempt ended after 66 complete minutes and is excluded.

| Metric | Result |
| --- | ---: |
| Real-time capture / total wall time | 7200.010 s / 7202.764 s |
| First partial / first saved line | 1.536 s / 3.796 s |
| Median / p95 word lag, upper bounds | 3.6 s / 5.7 s |
| Maximum word lag / drain at stop | 8.321 s / 0.695 s |
| Audio blocks / video frames | 450,000 / 180,000 |
| Mean camera delivery / tracking | 25.00 / 9.83 Hz |
| AV windows / skipped video frames or jobs | 19,707 / 44 |
| Audio events / lost finals | 0 / 0 |
| Mean sampled queue / peak / final | 0.302 / 2 / 0 |
| Whisper calls / merged jobs | 4,100 / 0 |
| Total decode time / session duration | 3994.3 s / 0.555× |
| Committed segments / words / words with a track | 4,274 / 14,400 / 12,050 |
| Mean system CPU / estimated process use | 93.15% / 0.31 logical cores |
| Process working set at 1 min / last sample / peak | 297 / 305 / 308 MiB |

The 9.83 Hz mean detection rate missed the 10 Hz target. At the one-minute checkpoints, which recur at roughly the same point in the clip, the reported rate ranged from 7.75 to 11.67 Hz. The engine can temporarily lower its 12 Hz request to 8 Hz to protect transcription. Machine-wide processor load was high. The process CPU estimate divides cumulative process time at the last sample by the session duration. Other programs, the OS and drivers also contribute to the machine-wide percentage.

The final SQLite records matched the in-memory segments after reopening. The session was complete and the capture report contained no audio events, microphone outages, dropped finals or failed WAV writes. All word intervals had positive lengths and segments were ordered without overlap. Every scheduled audio block and video frame was delivered. Replacement of optional visual work is counted separately.

The harness sampled memory and queue depth about once a second. It reported 125 checkpoints from the first minute onward. At those checkpoints the working set ranged from 297 to 305 MiB. The fitted slope from ten minutes onward was 2.89 MiB/h. This includes the growing in-memory transcript. The measurement does not isolate a memory leak or include all graphics allocations. The repeated clip cannot establish reliability under device loss, sleep, real room acoustics or sustained multi-person inference.

## Adjusting the face detection frequency

The default 12 Hz request averaged 9.83 completed detections/s over two hours. That missed the 10 Hz target. Under sustained speech pressure the scheduler can reduce visual work to protect audio continuity. The trial below changes **Settings → Face detection frequency** without changing the model, detector, throttling policy or default.

For each fixture the [replay example](https://github.com/BrunnerLeo/voxtrack/blob/11067140252d62e2c071ec3bb5436e72f823d898/crates/engine/examples/replay.rs) ran four two-minute sessions in the order 12, 15, 15, 12 Hz. Each cell gives the first / second result at that setting. P95 measures the upper bound on word lag in seconds. CPU is whole-system utilization. All sessions used automatic language selection, Small Q5, Vulkan and DirectML.

| Input | Requested Hz | Tracking Hz | P95 (s) | Drain (s) | Visual skips | Peak queue | CPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| One person, Balanced | 12 | 9.94 / 10.49 | 5.5 / 5.5 | 0.15 / 0.14 | 1 / 0 | 2 / 2 | 88.1 / 85.9 |
| One person, Balanced | 15 | 11.20 / 12.61 | 5.6 / 5.4 | 0.13 / 0.16 | 0 / 0 | 2 / 1 | 87.6 / 88.4 |
| Two people, Low latency | 12 | 9.78 / 9.49 | 4.4 / 4.8 | 0.70 / 1.00 | 0 / 0 | 1 / 1 | 85.7 / 87.2 |
| Two people, Low latency | 15 | 11.11 / 11.04 | 4.3 / 4.6 | 0.90 / 1.41 | 0 / 0 | 1 / 1 | 84.7 / 86.8 |

All eight runs delivered the full inputs. No audio or final speech windows were lost. All queues were empty at shutdown. Replays ran sequentially under changing background load. Two repetitions per setting cannot isolate small effects.

The 15 Hz setting exceeded 10 completed detections/s in all four trials. The 12 Hz setting did so once. On two-person inputs the trials at 12 Hz placed 298 and 283 words on the correct side. At 15 Hz those counts were 295 and 291. No stable words were assigned to the wrong side in any of these four runs. More frequent detection did not guarantee more labels. For similar loads on this Radeon, try 15 Hz and check the queue and skips. The default stays at 12 Hz. See the [reproduction steps](../tests/README.md#face-detection-rate-comparison).

## Two people over 120 minutes

The separate [two-person load test](../tests/README.md#repeated-two-person-session) used the same application code with additional [measurement code](https://github.com/BrunnerLeo/voxtrack/tree/2b3c4dd2290f70f1950242f2f39866f56a7ab9f2). Each minute alternated 48 seconds of English speech on the left and ten seconds of German on the right with one-second pauses. The test held the listener’s tile still. It used Small Q5 in **Low latency** mode, automatic language selection, Radeon Vulkan, DirectML and a **15 Hz face detection request**. It used temporary track numbers, with no enrolled profiles, audio retention or live hardware.

| Stable turn | Words | Correct tile | Wrong tile | Crossed tiles | Unseen | Withheld | Minutes with a correct label |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| English on the left | 17,326 | 15,458 | 0 | 0 | 0 | 1,868 | 120 / 120 |
| German on the right | 3,401 | 2,732 | 0 | 0 | 0 | 669 | 120 / 120 |

The scorer excluded 1,399 words around the starts, switches and pauses. Of 20,727 words in stable intervals, 18,190 (87.76%) had the expected track and 2,537 (12.24%) had no assigned track. The English turn had 89.22% coverage and the German turn had 80.33%. The speaker was correctly labeled at least once on each side in all 120 minutes. Both tiles had a track in 214,927 of 214,928 recording polls. Neither of the two temporary IDs appeared on the opposite side.

These counts describe the saved words. They exclude missed words and say nothing about speaker coverage during the transition intervals. This controlled test repeats the same two turns. In the [competing-mouth controls](#two-moving-faces-one-audible-voice) with a moving listener, coverage could fall to zero.

| Two-hour session | Result |
| --- | ---: |
| Real-time capture / total wall time | 7200.012 s / 7203.624 s |
| Preparation / first partial / first saved line | 2.328 s / 1.314 s / 3.253 s |
| Median / p95 word lag, upper bounds | 2.9 s / 4.5 s |
| Maximum word lag / drain at stop | 6.037 s / 1.280 s |
| Audio blocks / video frames | 450,000 / 180,000 |
| Mean camera delivery / tracking | 25.00 / 10.92 Hz |
| AV windows / skipped video frames or jobs | 50,230 / 17 |
| Audio events / lost finals | 0 / 0 |
| Mean sampled queue / peak / final | 0.552 / 2 / 0 |
| Whisper calls / merged jobs | 4,980 / 0 |
| Total decode time / session duration | 5352.5 s / 0.743× |
| Committed segments / words / words with a track | 5,333 / 22,126 / 19,455 |
| Mean system CPU / estimated process use | 79.08% / 0.35 logical cores |
| Process working set at 1 min / last sample / peak | 302 / 324 / 326 MiB |

The 15 Hz request yielded 10.92 completed detection calls per second on average, above the 10 Hz target. The speech queue drained without losing any audio blocks or final windows. Reopening the database reproduced all 5,333 segments exactly. The working set ranged from 302 to 324 MiB across 125 checkpoints from the first minute onward. Its fitted slope from ten minutes onward was 9.29 MiB/h. This includes the growing transcript and other process allocations.

## Latency and memory over time

![Cumulative word lag at the 95th percentile and process working set during two hours of one-person and two-person replay](replay-trends.png)

The chart uses separate vertical scales for time and memory. In the two-person run the working set rose from 312 MiB at minute 100 to 324 MiB at minute 101, with no change in p95 delay between those checkpoints. The measurements do not identify which allocation caused the increase.

The [chart generator](plot.ps1) reads completed benchmark runs and exports aggregate records at approximately one-minute intervals. The horizontal axis uses the session clock. Each p95 includes words saved since the start. The working set shows resident process memory at the checkpoint. A brief spike can fall between samples. Checkpoints fall close to the same point in each repeat. Use the full-run means from roughly one-second samples for camera and detection throughput. The engine can lower detection from the requested 12 or 15 Hz to 8 Hz for 2.5 s when speech inference needs headroom. These runs differ in speech density, recognition settings, detection frequency and the number of people in view. Their difference cannot be attributed to any one of those factors.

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
$models = 'tiny','base','small','medium','large-v3-turbo'
$report = Join-Path $root 'run-01'
.\tests\fixtures.ps1 -Folder $env:VOXTRACK_FIXTURES -FFmpeg ffmpeg.exe -Meeting
$previous = $env:VOXTRACK_TEST_DETECTION_HZ
try {
    $env:VOXTRACK_TEST_DETECTION_HZ = '12'
    .\benchmarks\run.ps1 -Suite Timings -Vision gpu
    foreach ($mode in 'balanced','fast','accurate') {
        .\benchmarks\run.ps1 -Suite Replay -Mode $mode -Vision gpu
        .\benchmarks\run.ps1 -Suite Corpus -Mode $mode -Split dev -Limit 32
    }
    .\benchmarks\run.ps1 -Suite Replay -Vision cpu
    foreach ($model in 'tiny','base','small') {
        .\benchmarks\run.ps1 -Suite Replay -Backend cpu -Vision cpu -Model $model
    }
    .\benchmarks\run.ps1 -Suite Prompts
    .\benchmarks\run.ps1 -Suite Corpus -Split test -Limit 0
    foreach ($model in $models) {
        .\benchmarks\run.ps1 -Suite Corpus -Model $model -Split dev -Limit 32
    }
    .\benchmarks\run.ps1 -Suite Corpus -Model small -Split dev -Limit 32 -Language fixed
    foreach ($model in $models) {
        .\benchmarks\run.ps1 -Suite Replay -Model $model -Vision gpu
    }
    .\benchmarks\run.ps1 -Suite Endurance -Vision gpu -Repeats 720 -Output "$report\solo"
    $env:VOXTRACK_TEST_DETECTION_HZ = '15'
    .\benchmarks\run.ps1 -Suite Meeting -Vision gpu -Mode fast -Repeats 120 -Output "$report\pair"
} finally {
    $env:VOXTRACK_TEST_DETECTION_HZ = $previous
}
.\benchmarks\plot.ps1 -Endurance "$report\solo" -Meeting "$report\pair" -Output "$report\plots"
```

The [runner](run.ps1) builds the examples with the locked Rust dependencies, saves standard output and diagnostics separately and checks counts, providers and exit status. `-SkipBuild` reuses existing example executables. Use it only with a matching build. An interrupted run has no `finished` field in `run.json`. A partial checkpoint log is insufficient for endurance acceptance. `-Suite Vision` runs just the provider comparisons. `-Suite Replay` runs German then English. `-Mode` selects an ASR setting for replay and corpus runs. `-Split` applies to corpus scoring. See [the test guide](../tests/README.md#speech-accuracy-controls) for the calculation and corpus preparation. Hardware capture and UI automation are separate opt-in tests.
