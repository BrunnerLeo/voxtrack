use engine::{Cache, Engine, Phase, Replay, Settings};
use std::time::{Duration, Instant};
#[test]
fn missing_model_does_not_open_capture_or_create_session() {
    let d = tempfile::tempdir().unwrap();
    let cfg = Settings {
        storage: d.path().into(),
        ..Default::default()
    };
    let replay = Replay {
        stem: d.path().join("missing"),
        width: 640,
        height: 360,
        repeats: 1,
    };
    let mut e = Engine::start(cfg, true, Some(replay), Cache::default()).unwrap();
    let start = Instant::now();
    e.join();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(e.is_done());
    assert_eq!(e.monitor().phase, Phase::Failed);
    assert!(e.monitor().session.is_none());
    assert!(e.preview().is_none());
}
#[test]
fn explicit_stop_joins_preview_without_hardware() {
    let d = tempfile::tempdir().unwrap();
    let stem = d.path().join("test");
    let mut wav = hound::WavWriter::create(
        stem.with_extension("wav"),
        hound::WavSpec {
            sample_rate: 16000,
            bits_per_sample: 16,
            channels: 1,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..16000 {
        wav.write_sample(0i16).unwrap();
    }
    wav.finalize().unwrap();
    std::fs::write(stem.with_extension("rgb"), vec![128; 25 * 4 * 4 * 3]).unwrap();
    let cfg = Settings {
        storage: d.path().into(),
        ..Default::default()
    };
    let replay = Replay {
        stem,
        width: 4,
        height: 4,
        repeats: 5,
    };
    let mut e = Engine::start(cfg, false, Some(replay), Cache::default()).unwrap();
    let start = Instant::now();
    while e.preview().is_none() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(e.preview().is_some());
    e.stop();
    e.join();
    assert!(e.is_done());
    assert!(e.preview().is_none());
    assert_eq!(e.monitor().phase, Phase::Stopped);
}
