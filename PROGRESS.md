# VoxTrack progress

## Foundation

- Initialized a local Cargo workspace with shared monotonic timestamps, speech words and segments. Selected API-compatible dependencies and verified model sources and published licenses.
- Toolchain observed on target Windows 11 hardware: stable Rust 1.101 MSVC, VS 2022, Ryzen AI 7 PRO 350, Radeon 860M, Vulkan 1.4.
- Planned work includes capture, inference, alignment, secure profiles, session editing, desktop, evaluation and distribution. No end-to-end or speed claims yet.
- Keep generated artifacts outside iCloud during development. Store personal application data in the local user data directory by default.
