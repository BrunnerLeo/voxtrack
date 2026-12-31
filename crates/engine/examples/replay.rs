//! A wall-clock benchmark using the same workers as the desktop with explicit fixtures.
//! Input: VOXTRACK_MODELS and a stem for matching 16k mono WAV and 640×360 RGB24 @25 files.
#![recursion_limit = "256"]
#[path = "../../../benchmarks/turns.rs"]
mod turns;
use anyhow::{Context, Result, ensure};
use common::{Backend, Quality};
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
    let mode = args.next().unwrap_or_else(|| "balanced".into());
    let quality = match mode.as_str() {
        "fast" => Quality::Fast,
        "balanced" => Quality::Balanced,
        "accurate" => Quality::Accurate,
        _ => anyhow::bail!("Choose fast, balanced or accurate"),
    };
    let scenario = args.next();
    let solo = scenario.as_deref() == Some("solo");
    let mut meeting = match scenario.as_deref() {
        Some("meeting") => {
            ensure!(
                hound::WavReader::open(stem.with_extension("wav"))?.duration() == 960_000,
                "Meeting fixture must last exactly one minute"
            );
            Some(turns::Meeting::default())
        }
        Some("solo") | None => None,
        _ => anyhow::bail!("Expected solo or meeting after the quality setting"),
    };
    ensure!(args.next().is_none(), "Unexpected replay argument");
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
        quality,
        ..Default::default()
    };
    // Compare the same control exposed in Settings without editing the
    // application's configuration or changing the default for other runs.
    if let Some(hz) = std::env::var_os("VOXTRACK_TEST_DETECTION_HZ") {
        cfg.detection_hz = hz
            .to_str()
            .context("Invalid test detection rate")?
            .parse()
            .context("Set VOXTRACK_TEST_DETECTION_HZ to an integer")?;
    }
    if let Some(hz) = std::env::var_os("VOXTRACK_TEST_SPEAKER_HZ") {
        cfg.speaker_hz = hz
            .to_str()
            .context("Invalid test speaker rate")?
            .parse()
            .context("Set VOXTRACK_TEST_SPEAKER_HZ to an integer")?;
    }
    if let Some(lang) = std::env::var_os("VOXTRACK_TEST_LANGUAGE") {
        cfg.language = match lang.to_str() {
            Some("de") => common::Language::German,
            Some("en") => common::Language::English,
            Some("auto") => common::Language::Auto,
            _ => anyhow::bail!("Choose auto, de or en for VOXTRACK_TEST_LANGUAGE"),
        };
    }
    cfg.validate()?;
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
    // A fixed test label exercises the desktop's one-recording path. The
    // benchmark never accepts a real participant name or opens capture devices.
    const LABEL: &str = "Narrator";
    let mut e = if solo {
        Engine::record_as(cfg.clone(), Some(run), Cache::default(), LABEL)?
    } else {
        Engine::start(cfg.clone(), true, Some(run), Cache::default())?
    };
    let mut tick = 0;
    let mut live = None;
    let mut peaks = 0f32;
    let mut cpu = vec![];
    let mut fps = vec![];
    let mut tracking = vec![];
    let mut max_ram = 0u64;
    let mut cpu_ms = 0;
    let mut rss_end = 0;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut depth_sum = 0usize;
    let mut depth_samples = 0usize;
    let mut system = sysinfo::System::new()?;
    let pid = sysinfo::get_current_pid().unwrap();
    while !e.is_done() {
        let s = e.monitor();
        let m = &s.metrics;
        if let Some(meeting) = &mut meeting {
            meeting.observe(&s);
        }
        if s.phase == Phase::Recording {
            live.get_or_insert(now.elapsed().as_millis());
        }
        if s.elapsed >= tick + 1000 {
            tick = s.elapsed;
            system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
            let process = system.process(pid).context("Replay process metrics")?;
            cpu_ms = process.accumulated_cpu_time();
            let ram = process.memory() / 1048576;
            rss_end = ram;
            depth_sum += m.depth;
            depth_samples += 1;
            max_ram = max_ram.max(ram);
            if tick >= 2000 {
                cpu.push(m.cpu);
                fps.push(m.camera_fps);
                tracking.push(m.tracking_fps);
            }
            if tick < 15000 || tick % 60000 < 1050 {
                println!(
                    "{}",
                    json!({"t":s.elapsed,"fps":m.camera_fps,"track_fps":m.tracking_fps,"cpu":m.cpu,"ram_mib":ram,"cpu_ms":cpu_ms,"rtf":m.rtf,"depth":m.depth,
                    "peak_depth":m.peak_depth,"audio_drops":m.dropped_audio,"window_drops":m.dropped_windows,
                    "words":m.committed_words,"p95_ms":m.word_lag_p95_ms,"drops":m.dropped_video,"asr":m.engine,"detector":m.detector,"asd":m.speaker,"av_windows":m.asd_windows,"av_ms":m.speaker_ms,"level":s.level,"voice":s.voice,"p":s.faces.first().map(|f|f.probability)})
                );
            }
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
    let wall_ms = now.elapsed().as_millis();
    let s = e.monitor();
    while let Some(w) = e.problem() {
        eprintln!("{w}");
    }
    ensure!(s.phase == Phase::Stopped, "{}", s.message);
    let session = s.session.context("Missing session")?;
    let store = Store::open(&cfg.storage)?;
    let persisted = store.load(session)?;
    ensure!(
        store.history()?.first().is_some_and(|s| s.id == session
            && s.finished
            && s.capture == Some(session_store::CaptureReport::default())),
        "Incomplete capture report"
    );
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
    if solo {
        ensure!(
            m.camera_frames > 0
                && m.asd_windows == 0
                && m.attribution.manual == words as u64
                && rows.iter().all(|row| {
                    let speaker = &row.speaker;
                    speaker.corrected
                        && speaker.name == LABEL
                        && speaker.track.is_none()
                        && speaker.profile.is_none()
                        && speaker.unassigned_reason.is_none()
                }),
            "The saved one-speaker recording did not match the test label or video mode"
        );
    } else {
        ensure!(
            m.asd_windows > 0 && m.attribution.manual == 0,
            "Missing automatic speaker checks or unexpected manual labels"
        );
    }
    ensure!(
        m.committed_words == words as u64
            && m.attribution.total() == m.committed_words
            && m.attribution.visible == visual_words as u64
            && m.leveled_asd_windows <= m.asd_windows,
        "Timing population mismatch"
    );
    ensure!(
        rows.windows(2).all(|pair| pair[0].end <= pair[1].start),
        "Overlapping segments"
    );
    ensure!(
        rows.iter().flat_map(|s| &s.words).all(|w| w.end > w.start),
        "Empty word interval"
    );
    let mut report = json!({
        "wall_ms": wall_ms,
        "startup_ms": live,
        "drain_ms": m.drain_ms,
        "elapsed_ms": s.elapsed,
        "segments": rows.len(),
        "visual_segments": known,
        "words": words,
        "visual_words": visual_words,
        "manual_words": m.attribution.manual,
        "contextual_words": m.attribution.contextual,
        "unknown_words": m.attribution.unknown(),
        "weak_words": m.attribution.weak,
        "missing_evidence_words": m.attribution.missing,
        "competing_words": m.attribution.competing,
        "off_camera_words": m.attribution.off_camera,
        "first_partial_ms": m.first_partial_ms,
        "first_final_ms": m.first_final_ms,
        "max_speaker_probability": peaks,
        "mean_camera_fps": avg(&fps),
        "mean_tracking_fps": avg(&tracking),
        "requested_detection_hz": cfg.detection_hz,
        "mean_cpu_pct": avg(&cpu),
        "max_ram_mib": max_ram,
        "peak_depth": m.peak_depth,
        "audio_drops": m.dropped_audio,
        "video_skips": m.dropped_video,
        "window_drops": m.dropped_windows,
        "audio_frames": m.audio_frames,
        "max_audio_latency_ms": m.max_audio_ms,
        "av_windows": m.asd_windows,
        "leveled_av_windows": m.leveled_asd_windows,
        "inferences": m.inference_count,
        "decode_compute_ms": m.speech_compute_ms,
        "speech_backend": m.engine,
        "speech_adapter": m.speech_adapter,
        "vision_adapter": m.vision_adapter,
        "asd_backend": m.speaker,
        "detector_backend": m.detector,
        "word_lag_p50_ms": m.word_lag_p50_ms,
        "word_lag_p95_ms": m.word_lag_p95_ms,
        "word_lag_max_ms": m.word_lag_max_ms,
        "camera_frames": m.camera_frames,
        "last_ram_mib": rss_end,
        "process_cpu_ms_at_last_sample": cpu_ms,
        "logical_threads": threads,
        "mean_queue_sample": depth_sum as f64 / depth_samples.max(1) as f64,
        "final_depth": m.depth,
        "merged_windows": m.merged_windows,
        "requested_speaker_hz": cfg.speaker_hz,
        "language": cfg.language,
        "model": cfg.model,
        "mode": mode,
        "repeats": repeats
    });
    if let Some(meeting) = meeting {
        report["turns"] = serde_json::to_value(meeting.score(&rows, repeats)?)?;
    }
    println!("{report}");
    ensure!(
        words > 0 && m.dropped_windows == 0 && m.dropped_audio == 0 && m.depth == 0,
        "Incomplete replay"
    );
    Ok(())
}
