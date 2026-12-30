# VoxTrack progress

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
