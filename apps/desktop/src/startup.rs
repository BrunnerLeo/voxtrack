//! Startup paths for a packaged Windows build and non-capturing runtime checks.
use anyhow::{Context, Result, ensure};
use common::Backend;
use inference::{
    Model,
    catalog::Library,
    ort::{self, value::TensorRef},
};
use std::{
    env,
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
};

pub fn cpu_safe() -> bool {
    env::args_os().skip(1).any(|s| s == "--cpu-safe")
}

/// The primary Windows executable is a complete CPU build. A loader error on a
/// statically imported vulkan-1.dll would otherwise precede Rust's main().
/// Only the exact Vulkan companion selected at package time can be launched.
#[cfg(all(windows, not(feature = "vulkan"), not(feature = "qa")))]
pub fn companion() -> Option<i32> {
    use sha2::{Digest, Sha256};
    use std::{io::Read, path::PathBuf, process::Command};
    let expected = option_env!("VOXTRACK_VULKAN_SHA256")?;
    if cpu_safe() || expected.len() != 64 {
        return None;
    }
    let windows = PathBuf::from(env::var_os("SystemRoot")?);
    if !windows.join("System32/vulkan-1.dll").is_file() {
        return None;
    }
    let path = env::current_exe()
        .ok()?
        .with_file_name("VoxTrack-Vulkan.exe");
    let mut input = File::open(&path).ok()?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 128 * 1024];
    loop {
        let n = input.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        hash.update(&chunk[..n]);
    }
    if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected) {
        return None;
    }
    let status = Command::new(path)
        .args(env::args_os().skip(1))
        .status()
        .ok()?;
    let code = status.code().unwrap_or(1);
    // Missing DLL or entry point. Retry only loader failures, never restart an
    // interrupted recording after an arbitrary runtime fault.
    if matches!(code as u32, 0xc0000135 | 0xc0000139) {
        None
    } else {
        Some(code)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Check {
    output: PathBuf,
    pipeline: Option<(PathBuf, PathBuf)>,
}

fn options(args: impl Iterator<Item = OsString>) -> Result<Option<Check>> {
    let mut args = args.filter(|a| a != "--cpu-safe").peekable();
    if args.peek().is_none_or(|a| a != "--self-check") {
        ensure!(
            !args.any(|a| a == "--verify-pipeline" || a == "--self-check"),
            "Start with --self-check OUTPUT"
        );
        return Ok(None);
    }
    args.next();
    let output: PathBuf = args.next().context("Choose a new diagnostics file")?.into();
    ensure!(
        output != Path::new("--verify-pipeline"),
        "Missing output filename"
    );
    let pipeline = match args.next() {
        Some(flag) if flag == "--verify-pipeline" => Some((
            args.next().context("Missing verified model folder")?.into(),
            args.next().context("Missing replay stem")?.into(),
        )),
        None => None,
        _ => anyhow::bail!("Unexpected self-check argument"),
    };
    ensure!(args.next().is_none(), "Unexpected trailing arguments");
    Ok(Some(Check { output, pipeline }))
}

pub fn self_check() -> Option<i32> {
    let opts = match options(env::args_os().skip(1)) {
        Ok(value) => value?,
        Err(e) => {
            eprintln!("Invalid self-check arguments. {e:#}");
            return Some(2);
        }
    };
    let result = check(&opts);
    if let Err(e) = result {
        eprintln!("Runtime check failed. {e:#}");
        Some(1)
    } else {
        Some(0)
    }
}

fn check(options: &Check) -> Result<()> {
    let output = &options.output;
    ensure!(!output.try_exists()?, "Choose a new diagnostics file");
    // Do not open application storage, enumerate capture devices, or download files.
    let dir = tempfile::tempdir()?;
    let lib = Library::new(dir.path());
    let path = lib.install("light-asd", None, |_, _| true)?;
    let env = inference::environment()?;
    let mut model = Model::load(
        &env,
        &path,
        if cpu_safe() {
            Backend::Cpu
        } else {
            Backend::Auto
        },
    )?;
    let audio = [0f32; 1300];
    let pixels = vec![127f32; 25 * 112 * 112];
    let count = model.run(|session| {
        let a = TensorRef::from_array_view(([1usize, 100, 13], &audio[..]))?;
        let v = TensorRef::from_array_view(([1usize, 25, 112, 112], &pixels[..]))?;
        let out = session.run(ort::inputs![a, v])?;
        let scores = out[0].try_extract_tensor::<f32>()?.1;
        ensure!(
            scores.len() == 25 && scores.iter().all(|n| (0.0..=1.0).contains(n)),
            "Unexpected Light-ASD result"
        );
        Ok(scores.len())
    })?;
    let devices = if cpu_safe() {
        vec![]
    } else {
        transcription::devices()
    };
    let mut data = serde_json::json!({
        "version":env!("CARGO_PKG_VERSION"),"platform":env::consts::OS,"arch":env::consts::ARCH,
        "cpu_safe":cpu_safe(),"vulkan_build":cfg!(feature="vulkan"),"vulkan_devices":devices,
        "onnx_backend":model.label(),"light_asd_scores":count,
        "preferred_vulkan_device":common::preferred_adapter(&devices).map(|id| &devices[id]),
        "onnx_adapter":model.adapter()
    });
    drop(model);
    dir.close().context("Clean up test model")?;
    if let Some((kit, stem)) = &options.pipeline {
        data["pipeline"] = verify_pipeline(kit, stem)?;
    }
    let file = File::create_new(output).context("Choose a new diagnostics file")?;
    serde_json::to_writer_pretty(file, &data)?;
    Ok(())
}

/// Optional release validation on licensed ten-second files, using the exact
/// binaries from the installer. No device discovery or live input fallback.
fn verify_pipeline(kit: &Path, stem: &Path) -> Result<serde_json::Value> {
    use engine::{Cache, Engine, Phase, Replay, Settings};
    ensure!(
        kit.is_dir(),
        "Specify the folder containing the Small model kit"
    );
    let replay = Replay {
        stem: stem.to_owned(),
        width: 640,
        height: 360,
        repeats: 1,
    };
    replay.validate(true)?;
    let bytes = std::fs::metadata(stem.with_extension("rgb"))?.len();
    ensure!(bytes == 640 * 360 * 3 * 250, "Use a ten-second RGB fixture");
    let storage = tempfile::tempdir()?;
    let backend = if cpu_safe() {
        Backend::Cpu
    } else {
        Backend::Auto
    };
    let cfg = Settings {
        storage: storage.path().to_owned(),
        model: "small".into(),
        speech: backend,
        vision: backend,
        use_camera: true,
        keep_audio: false,
        recognize: false,
        ..Settings::default()
    };
    let lib = cfg.library();
    for key in ["small", "yunet", "light-asd", "sface"] {
        lib.install(key, Some(kit), |_, _| true)?;
    }
    transcription::init_logging();
    let mut run = Engine::start(cfg, true, Some(replay), Cache::default())?;
    run.join();
    let s = run.monitor();
    ensure!(s.phase == Phase::Stopped, "Pipeline failed. {}", s.message);
    if let Some(warning) = run.problem() {
        anyhow::bail!("Pipeline reported an issue. {warning}");
    }
    let id = s.session.context("Missing validation session")?;
    let store = session_store::Store::open(storage.path())?;
    let rows = store.load(id)?;
    ensure!(
        !rows.is_empty() && rows == run.new_segments(0),
        "Autosave validation failed"
    );
    ensure!(
        store.history()?.iter().any(|entry| entry.id == id
            && entry.finished
            && !entry.recorded
            && entry.capture == Some(session_store::CaptureReport::default())),
        "Session did not finalize"
    );
    ensure!(
        !store.audio_path(id).try_exists()?,
        "Unexpected test recording"
    );
    let m = &s.metrics;
    let visual_words: usize = rows
        .iter()
        .filter(|r| r.speaker.track.is_some())
        .map(|r| r.words.len())
        .sum();
    ensure!(
        m.audio_frames == 625 && m.camera_frames > 0 && m.asd_windows > 0 && visual_words > 0,
        "No synchronized speech on the supplied fixture"
    );
    ensure!(
        m.dropped_windows == 0 && m.depth == 0 && m.dropped_audio == 0,
        "Incomplete speech pipeline"
    );
    ensure!(m.encoder != "Off" && !m.encoder.is_empty(), "Missing SFace");
    let result = serde_json::json!({
        "speech_backend":m.engine,"speech_adapter":m.speech_adapter,"vision_adapter":m.vision_adapter,
        "detection_backend":m.detector,"active_speaker_backend":m.speaker,"recognition_backend":m.encoder,
        "first_partial_ms":m.first_partial_ms,"first_final_ms":m.first_final_ms,
        "camera_frames":m.camera_frames,"audio_frames":m.audio_frames,"av_windows":m.asd_windows,
        "words":m.committed_words,"attributed_words":visual_words,"saved_segments":rows.len(),
        "video_skips":m.dropped_video,"audio_drops":m.dropped_audio,"window_drops":m.dropped_windows,
    });
    drop(store);
    drop(run);
    storage.close().context("Clean up replay folder")?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &[&str]) -> Result<Option<Check>> {
        options(args.iter().map(OsString::from))
    }
    #[test]
    fn production_check_only_accepts_explicit_input_pairs() {
        assert!(parse(&["--cpu-safe"]).unwrap().is_none());
        assert_eq!(
            parse(&["--self-check", "out.json", "--cpu-safe"])
                .unwrap()
                .unwrap()
                .pipeline,
            None
        );
        assert_eq!(
            parse(&[
                "--cpu-safe",
                "--self-check",
                "out.json",
                "--verify-pipeline",
                "kit dir",
                "sample"
            ])
            .unwrap()
            .unwrap()
            .pipeline,
            Some(("kit dir".into(), "sample".into()))
        );
        assert!(parse(&["--verify-pipeline", "kit", "clip"]).is_err());
        assert!(parse(&["--self-check", "x", "--verify-pipeline", "kit"]).is_err());
        assert!(
            parse(&[
                "--self-check",
                "x",
                "--verify-pipeline",
                "kit",
                "clip",
                "extra"
            ])
            .is_err()
        );
        assert!(parse(&["--self-check"]).is_err());
    }
}
