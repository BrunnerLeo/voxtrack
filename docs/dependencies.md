# Dependency and model selection

The crates.io index, Cargo manifests and upstream model files were checked on 2026-12-30. Cargo.lock fixes the transitive versions. These are engineering notes about published terms. Review model provenance and local consent requirements before deployment.

| Component | Selection and reason | Upstream terms |
| --- | --- | --- |
| Rust UI | [eframe](https://docs.rs/eframe/0.38.1/eframe/) 0.38.1, native Glow renderer | Apache-2.0 or MIT |
| Audio | [CPAL](https://docs.rs/cpal/0.18.2/cpal/) 0.18.2, [Rubato](https://docs.rs/rubato/5.2.0/rubato/) 5.2 and [Earshot](https://docs.rs/earshot/2.1.0/earshot/) 2.1 for 16 kHz VAD | Apache-2.0, Rubato and Earshot also offer MIT |
| Speech | [whisper-rs](https://docs.rs/whisper-rs/0.16.0/whisper_rs/) 0.16, [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and multilingual [Whisper](https://github.com/openai/whisper#license) weights from the [maintainer's GGML repository](https://huggingface.co/ggerganov/whisper.cpp/tree/5359861c739e955e79d9a303bcbc70fb988958b1) | Unlicense for bindings, MIT for engine and models |
| ONNX | [ort](https://docs.rs/ort/2.0.0-rc.15/ort/) with API 24 explicitly selected to match [DirectML package 1.24.4](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime.DirectML/1.24.4) | MIT or Apache-2.0 bindings, MIT runtime, [DirectML redistributable terms](https://www.nuget.org/packages/Microsoft.AI.DirectML/1.15.4) |
| Face detection | [YuNet 2023mar](https://github.com/opencv/opencv_zoo/tree/48b10fa505aeb51fbd127fc60a5c660040e823b7/models/face_detection_yunet), static spatial input with five landmarks | MIT as published in the model folder |
| Face recognition | [SFace 2021dec](https://github.com/opencv/opencv_zoo/tree/48b10fa505aeb51fbd127fc60a5c660040e823b7/models/face_recognition_sface), aligned 112 px input | Apache-2.0 as published in the model folder. [Upstream training data question](https://github.com/opencv/opencv_zoo/issues/318) remains separate from the software license. |
| Speaker | [Light-ASD](https://github.com/Junhua-Liao/Light-ASD/tree/ed38c232de5efe0261dbd68627c0ade7cdfe14eb), AVA checkpoint, two-input classifier | MIT, Liao Junhua (2023) |

[DirectML](https://onnxruntime.ai/docs/execution-providers/DirectML-ExecutionProvider.html) uses DXGI adapter ordering and requires sequential execution with memory patterns disabled. The Vulkan adapter is selected independently. No NPU support is assumed. The optional exporter uses a separate build environment. The installed app runs native code only.
