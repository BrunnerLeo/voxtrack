//! Optional, wall-clock follow-up to the licensed dim preview test.
//! Keep the enrollment and session inside that test's isolated folder.
use super::{HEIGHT, Lab, WIDTH};
use anyhow::{Context, Result, ensure};
use common::{Language, ProfileId, Quality};
use engine::{Engine, Phase, Replay};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) fn measure(
    lab: &Lab,
    stem: &Path,
    id: ProfileId,
    repeats: u32,
    lighting: super::Lighting,
) -> Result<()> {
    ensure!(
        (1..=720).contains(&repeats),
        "Choose 1 to 720 ten-second passes"
    );
    let run = Replay {
        stem: stem.to_owned(),
        width: WIDTH,
        height: HEIGHT,
        repeats,
    };
    run.validate(true)?;
    ensure!(
        hound::WavReader::open(stem.with_extension("wav"))?.duration() == 160_000,
        "Expected the ten-second return clip"
    );
    let mut cfg = lab.cfg.clone();
    cfg.quality = Quality::Accurate;
    cfg.language = Language::English;
    cfg.speaker_hz = 10;
    ensure!(cfg.recognize && cfg.use_camera && !cfg.keep_audio);
    let time_limit = Duration::from_secs(u64::from(repeats) * 10 + 180);
    let begin = Instant::now();
    let mut e = Engine::start(cfg.clone(), true, Some(run), lab.cache.clone())?;
    let (mut visible, mut named, mut dark, mut dark_named, mut losses) = (0u64, 0, 0, 0, 0);
    let mut previous = None;
    let mut tick = 60_000;
    while !e.is_done() {
        ensure!(
            begin.elapsed() < time_limit,
            "Replay overran its time limit"
        );
        if let Some(problem) = e.problem() {
            anyhow::bail!("Replay failed. {problem}");
        }
        let s = e.monitor();
        let m = &s.metrics;
        ensure!(m.dropped_windows == 0 && m.dropped_audio == 0, "Audio loss");
        if let [f] = s.faces.as_slice()
            && !f.ambiguous
        {
            let key = (f.track, f.since);
            let matched = f.profile == Some(id);
            ensure!(matched || f.profile.is_none());
            if let Some((track, at, true)) = previous
                && track == key
                && f.at > at
                && !matched
            {
                losses += 1;
                if losses == 1 {
                    println!(
                        "first_loss ms={} state={:?} checks={} limited={} light={} paired={} skips={}",
                        f.at,
                        f.match_state,
                        m.face_checks,
                        m.limited_face_checks,
                        m.exposure_matches,
                        m.paired_light_matches,
                        m.dropped_video
                    );
                }
            }
            if previous.is_none_or(|(track, at, _)| track != key || at != f.at) {
                visible += 1;
                named += u64::from(matched);
                let local = f.at % 10_000;
                if lighting.dim(local) {
                    dark += 1;
                    dark_named += u64::from(matched);
                }
            }
            previous = Some((key, f.at, matched));
        } else {
            // A missing or ambiguous box is not a same-track label loss.
            previous = None;
        }
        if s.elapsed >= tick {
            tick += 60_000;
            println!(
                "return ms={} named={named}/{visible} dim={dark_named}/{dark} losses={losses} checks={} light={} words={} skips={} queue={} cpu={:.1} tracking={:.1}",
                s.elapsed,
                m.face_checks,
                m.exposure_matches,
                m.committed_words,
                m.dropped_video,
                m.depth,
                m.cpu,
                m.tracking_fps
            );
        }
        thread::sleep(Duration::from_millis(12));
    }
    e.join();
    if let Some(problem) = e.problem() {
        anyhow::bail!("Replay failed. {problem}");
    }
    let s = e.monitor();
    ensure!(s.phase == Phase::Stopped);
    let m = &s.metrics;
    let store = session_store::Store::open(&cfg.storage)?;
    let session = s.session.context("Missing replay session")?;
    let rows = store.load(session)?;
    ensure!(rows == e.new_segments(0), "Autosave mismatch");
    ensure!(store.history()?.first().is_some_and(|h| h.id == session
        && h.finished
        && h.capture == Some(session_store::CaptureReport::default())));
    let mut words = 0;
    let mut assigned = 0;
    for row in &rows {
        ensure!(!row.speaker.corrected);
        words += row.words.len() as u64;
        if let Some(profile) = row.speaker.profile {
            ensure!(profile == id && row.speaker.track.is_some());
            assigned += row.words.len() as u64;
        }
    }
    println!(
        "return_final ms={} wall_ms={} repeats={repeats} named={named}/{visible} dim={dark_named}/{dark} losses={losses} assigned={assigned}/{words} visual={} unknown={} off={} checks={} quick={} light={} video={} audio={} skips={} audio_drops={} window_drops={} peak={} depth={} drain_ms={} model={} speech={} detector={} encoder={} speaker={} limited={} paired={}",
        s.elapsed,
        begin.elapsed().as_millis(),
        m.attribution.visible,
        m.attribution.unknown(),
        m.attribution.off_camera,
        m.face_checks,
        m.fast_face_checks,
        m.exposure_matches,
        m.camera_frames,
        m.audio_frames,
        m.dropped_video,
        m.dropped_audio,
        m.dropped_windows,
        m.peak_depth,
        m.depth,
        m.drain_ms,
        cfg.model,
        m.engine,
        m.detector,
        m.encoder,
        m.speaker,
        m.limited_face_checks,
        m.paired_light_matches
    );
    ensure!(m.paired_light_matches <= m.exposure_matches && m.limited_face_checks <= m.face_checks);
    ensure!(m.dropped_audio == 0 && m.dropped_windows == 0 && m.depth == 0);
    ensure!(
        m.audio_frames == 625 * u64::from(repeats) && m.camera_frames == 250 * u64::from(repeats)
    );
    ensure!(
        words == m.committed_words
            && words == m.attribution.total()
            && assigned <= m.attribution.visible
    );
    ensure!(
        named * 2 > visible && dark_named * 2 > dark && assigned > 0,
        "Check name coverage"
    );
    Ok(())
}
