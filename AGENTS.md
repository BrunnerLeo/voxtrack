# VoxTrack

Use Rust stable and Cargo from the workspace root. Read PROGRESS.md before changing the pipeline. Run cargo fmt, cargo clippy and cargo test. Keep models, audio, photos, databases, keys and build outputs out of Git except for explicitly licensed, documented assets.

Do not access a camera or microphone in tests without explicit consent. Preserve offline operation and explicit model installation. Never log transcripts, names or embeddings. A missing model must produce an actionable error or a visibly degraded mode. Never synthesize successful predictions.

Commit working milestones locally. Never push without explicit user permission. Do not access other repositories or private network devices without permission. Use a user-named branch or the existing default branch for authorized pushes.
