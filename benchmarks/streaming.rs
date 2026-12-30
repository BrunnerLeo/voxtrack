//! Measure the whole capture-to-autosave speech path on original SAPI prompts.
//! Each invocation uses isolated storage and explicit waveform inputs only.
#[path = "wer.rs"]
mod wer;
use anyhow::{Context, Result, ensure};
use common::{Backend, Language, Quality};
use engine::{Cache, Engine, Phase, Replay, Settings};
use inference::catalog::Library;
use std::{
    env, fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn main() -> Result<()> {
    transcription::init_logging();
    let mut args = env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "small".to_owned());
    let backend = match args.next().as_deref() {
        Some("cpu") => Backend::Cpu,
        Some("vulkan") => Backend::Accelerated,
        _ => Backend::Auto,
    };
    let root = tempfile::tempdir()?;
    let mut cfg = Settings {
        storage: root.path().into(),
        model: name.clone(),
        speech: backend,
        use_camera: false,
        ..Default::default()
    };
    let src = Library::new(env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
    let prompts =
        PathBuf::from(env::var_os("VOXTRACK_REFERENCE_DIR").context("Set VOXTRACK_REFERENCE_DIR")?);
    let file = src.verified(&name)?;
    fs::create_dir_all(cfg.library().root())?;
    let dst = cfg.library().path(&name)?;
    if fs::hard_link(&file, &dst).is_err() {
        fs::copy(file, dst)?;
    }
    let cache = Cache::default();
    let mode = args.next().unwrap_or_else(|| "all".to_owned());
    for (tag, quality) in [
        ("balanced", Quality::Balanced),
        ("fast", Quality::Fast),
        ("accurate", Quality::Accurate),
    ] {
        if tag != mode && mode != "all" {
            continue;
        }
        cfg.quality = quality;
        for lang in ["de", "en"] {
            cfg.language = if env::var_os("VOXTRACK_REFERENCE_FIXED").is_some() {
                if lang == "de" {
                    Language::German
                } else {
                    Language::English
                }
            } else {
                Language::Auto
            };
            let stem = prompts.join(format!("reference-{lang}"));
            let reference = fs::read_to_string(stem.with_extension("txt"))?;
            let input = Replay {
                stem,
                width: 0,
                height: 0,
                repeats: 1,
            };
            let mut engine = Engine::start(cfg.clone(), true, Some(input), cache.clone())?;
            let start = Instant::now();
            let mut load = None;
            while !engine.is_done() {
                ensure!(
                    start.elapsed() < Duration::from_secs(180),
                    "Unexpectedly slow test"
                );
                if let Some(error) = engine.problem() {
                    anyhow::bail!("Worker error. {error}");
                }
                if load.is_none() && engine.monitor().phase == Phase::Recording {
                    load = Some(start.elapsed().as_millis());
                }
                thread::sleep(Duration::from_millis(10));
            }
            engine.join();
            let s = engine.monitor();
            ensure!(s.phase == Phase::Stopped, "{}", s.message);
            let m = s.metrics;
            let rows = engine.new_segments(0);
            let hypothesis = rows
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            ensure!(m.dropped_audio == 0 && m.dropped_windows == 0 && !rows.is_empty());
            ensure!(
                rows.windows(2).all(|p| p[0].end <= p[1].start),
                "Timeline overlap"
            );
            let score = wer::score(&reference, &hypothesis);
            println!(
                "{}",
                serde_json::json!({"model":name,"input":lang,"language":s.language,
                "mode":tag,"adapter":m.speech_adapter,"backend":m.engine,"fixed_language":cfg.language!=Language::Auto,
                "startup_ms":load,"first_partial_ms":m.first_partial_ms,"first_final_ms":m.first_final_ms,
                "audio_ms":s.elapsed,"compute_ms":m.speech_compute_ms,"inferences":m.inference_count,
                "peak_queue":m.peak_depth,"wer":score})
            );
        }
    }
    Ok(())
}
