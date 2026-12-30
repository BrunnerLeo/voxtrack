//! A wall-clock benchmark using the same workers as the desktop with explicit fixtures.
//! Input: VOXTRACK_MODELS and a stem for matching 16k mono WAV and 640×360 RGB24 @25 files.
use anyhow::{Context, Result, ensure};
use common::Backend;
use engine::{Cache, Engine, Phase, Replay, Settings};
use inference::catalog::Library;
use serde_json::json;
use session_store::Store;
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let mut args = std::env::args().skip(1);
    let stem = PathBuf::from(args.next().context("Input fixture stem")?);
    let model = args.next().unwrap_or_else(|| "small".into());
    let repeats = args.next().unwrap_or_else(|| "1".into()).parse()?;
    let run = Replay {
        stem,
        width: 640,
        height: 360,
        repeats,
    };
    run.validate(true)?;
    let dir = tempfile::tempdir()?;
    let mut cfg = Settings {
        storage: dir.path().to_owned(),
        model,
        ..Default::default()
    };
    for (flag, value) in [
        ("--speech", std::env::var("VOXTRACK_TEST_SPEECH")),
        ("--vision", std::env::var("VOXTRACK_TEST_VISION")),
    ] {
        if let Ok(v) = value {
            let target = match v.as_str() {
                "cpu" => Backend::Cpu,
                "gpu" => Backend::Accelerated,
                _ => Backend::Auto,
            };
            if flag == "--speech" {
                cfg.speech = target;
            } else {
                cfg.vision = target;
            }
        }
    }
    let lib = Library::new(std::env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
    std::fs::create_dir_all(cfg.library().root())?;
    for id in [&cfg.model[..], "yunet", "light-asd", "sface"] {
        let src = lib.verified(id)?;
        let dst = cfg.library().path(id)?;
        if std::fs::hard_link(&src, &dst).is_err() {
            std::fs::copy(src, dst)?;
        }
    }
    let now = Instant::now();
    let mut e = Engine::start(cfg.clone(), true, Some(run), Cache::default())?;
    let mut tick = 0;
    let mut live = None;
    let mut peaks = 0f32;
    let mut cpu = vec![];
    let mut fps = vec![];
    let mut tracking = vec![];
    let mut max_ram = 0u64;
    let mut final_latencies = Vec::new();
    let mut count = 0;
    let mut system = sysinfo::System::new()?;
    let pid = sysinfo::get_current_pid().unwrap();
    while !e.is_done() {
        let s = e.monitor();
        let m = &s.metrics;
        if s.phase == Phase::Recording {
            live.get_or_insert(now.elapsed().as_millis());
        }
        if s.elapsed >= tick + 1000 {
            tick = s.elapsed;
            system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
            let ram = system.process(pid).map_or(0, |p| p.memory()) / 1048576;
            max_ram = max_ram.max(ram);
            if tick >= 2000 {
                cpu.push(m.cpu);
                fps.push(m.camera_fps);
                tracking.push(m.tracking_fps);
            }
            if tick < 15000 || tick % 60000 < 1050 {
                println!(
                    "{}",
                    json!({"t":s.elapsed,"fps":m.camera_fps,"track_fps":m.tracking_fps,"cpu":m.cpu,"ram_mib":ram,"rtf":m.rtf,"depth":m.depth,"drops":m.dropped_video,"asr":m.engine,"detector":m.detector,"asd":m.speaker,"av_windows":m.asd_windows,"av_ms":m.speaker_ms,"level":s.level,"voice":s.voice,"p":s.faces.first().map(|f|f.probability)})
                );
            }
        }
        let rows = e.new_segments(count);
        if !rows.is_empty() {
            final_latencies.push(s.elapsed.saturating_sub(rows.last().unwrap().end));
            count += rows.len();
        }
        for face in &s.faces {
            peaks = peaks.max(face.probability);
        }
        while let Some(w) = e.problem() {
            eprintln!("{w}");
        }
        thread::sleep(Duration::from_millis(32));
    }
    e.join();
    let s = e.monitor();
    while let Some(w) = e.problem() {
        eprintln!("{w}");
    }
    ensure!(s.phase == Phase::Stopped, "{}", s.message);
    let session = s.session.context("Missing session")?;
    let persisted = Store::open(&cfg.storage)?.load(session)?;
    let rows = e.new_segments(0);
    ensure!(rows == persisted, "Autosave mismatch");
    let known = rows.iter().filter(|x| x.speaker.track.is_some()).count();
    let words: usize = rows.iter().map(|x| x.words.len()).sum();
    let visual_words: usize = rows
        .iter()
        .filter(|x| x.speaker.track.is_some())
        .map(|x| x.words.len())
        .sum();
    let avg = |s: &[f32]| s.iter().sum::<f32>() / s.len().max(1) as f32;
    let m = s.metrics;
    let report = json!({
        "wall_ms":now.elapsed().as_millis(),"startup_ms":live,"elapsed_ms":s.elapsed,"segments":rows.len(),"visual_segments":known,
        "words":words,"visual_words":visual_words,"first_partial_ms":m.first_partial_ms,"first_final_ms":m.first_final_ms,
        "max_speaker_probability":peaks,"mean_camera_fps":avg(&fps),"mean_tracking_fps":avg(&tracking),
        "mean_cpu_pct":avg(&cpu),"max_ram_mib":max_ram,"peak_depth":m.peak_depth,"audio_drops":m.dropped_audio,
        "video_skips":m.dropped_video,"window_drops":m.dropped_windows,"audio_frames":m.audio_frames,
        "max_audio_latency_ms":m.max_audio_ms,"av_windows":m.asd_windows,"inferences":m.inference_count,
        "decode_compute_ms":m.speech_compute_ms,"speech_backend":m.engine,"speech_adapter":m.speech_adapter,"vision_adapter":m.vision_adapter,"asd_backend":m.speaker,"detector_backend":m.detector,
        "final_lag_max_ms":final_latencies.iter().max()
    });
    println!("{report}");
    ensure!(
        words > 0 && m.asd_windows > 0 && m.dropped_windows == 0 && m.dropped_audio == 0,
        "Incomplete replay"
    );
    Ok(())
}
