//! Real model regression tests on explicit, licensed inputs. See tests/README.md.
//! No default capture, fixtures in Git, or persistent biometric gallery.
use anyhow::{Context, Result, ensure};
use common::{Backend, Language, ProfileId, Segment, TrackId};
use engine::{Cache, Engine, Monitor, Phase, Replay, Settings};
use face_tracking::Detector;
use inference::catalog::Library;
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use synchronization::SPEAKING;
use video_capture::Frame;

const WIDTH: usize = 640;
const HEIGHT: usize = 360;
const STRIDE: usize = WIDTH * HEIGHT * 3;

struct Lab {
    root: tempfile::TempDir,
    fixtures: PathBuf,
    cfg: Settings,
    cache: Cache,
}
impl Lab {
    fn new() -> Result<Self> {
        transcription::init_logging();
        let root = tempfile::tempdir()?;
        let fixtures =
            PathBuf::from(env::var_os("VOXTRACK_FIXTURES").context("Set VOXTRACK_FIXTURES")?);
        let source = Library::new(env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
        let cfg = Settings {
            storage: root.path().join("store"),
            ..Settings::default()
        };
        let library = cfg.library();
        fs::create_dir_all(library.root())?;
        for id in ["small", "yunet", "sface", "light-asd"] {
            let file = source.verified(id)?;
            let target = library.path(id)?;
            if fs::hard_link(&file, &target).is_err() {
                fs::copy(file, target)?;
            }
        }
        Ok(Self {
            root,
            fixtures,
            cfg,
            cache: Cache::default(),
        })
    }
    fn start(&self, stem: &Path, record: bool) -> Result<Engine> {
        let replay = Replay {
            stem: stem.into(),
            width: WIDTH,
            height: HEIGHT,
            repeats: 1,
        };
        replay.validate(true)?;
        Engine::start(self.cfg.clone(), record, Some(replay), self.cache.clone())
    }
    fn enroll(&self, append: Option<ProfileId>) -> Result<ProfileId> {
        let mut engine = self.start(&self.fixtures.join("en"), false)?;
        let mut requested = false;
        let begin = Instant::now();
        let id = loop {
            let s = engine.monitor();
            ensure!(
                !engine.is_done() && begin.elapsed() < Duration::from_secs(30),
                "Enrollment failed. {}",
                s.message
            );
            if let Some(e) = engine.problem() {
                anyhow::bail!("Enrollment worker error. {e}");
            }
            if !requested
                && s.elapsed > 450
                && let Some(f) = s.faces.iter().find(|f| !f.ambiguous)
            {
                ensure!(
                    engine
                        .enroll(f.track, f.since, append, "Test A", false)
                        .is_err()
                );
                // Licensed fixture only, entirely inside this test's TempDir.
                engine.enroll(f.track, f.since, append, "Test A", true)?;
                requested = true;
            }
            if let Some(id) = s.saved_profile {
                break id;
            }
            thread::sleep(Duration::from_millis(20));
        };
        engine.stop();
        engine.join();
        ensure!(engine.monitor().phase == Phase::Stopped);
        Ok(id)
    }
    fn preview_recognition(&self, lang: &str, expected: Option<ProfileId>) -> Result<()> {
        let mut e = self.start(&self.fixtures.join(lang), false)?;
        let begin = Instant::now();
        let mut sampled = 0;
        let mut hits = 0;
        loop {
            let s = e.monitor();
            if s.elapsed >= 3600 || e.is_done() {
                break;
            }
            ensure!(begin.elapsed() < Duration::from_secs(25), "Preview timeout");
            if let Some(error) = e.problem() {
                anyhow::bail!("{error}");
            }
            if s.elapsed > 1200 {
                for f in &s.faces {
                    sampled += 1;
                    if f.profile == expected {
                        hits += 1
                    }
                    if expected.is_none() {
                        ensure!(f.profile.is_none(), "False match on negative control");
                    }
                }
            }
            thread::sleep(Duration::from_millis(40));
        }
        e.stop();
        e.join();
        ensure!(
            sampled >= 10 && hits * 2 >= sampled,
            "Recognition control failed. {hits}/{sampled}"
        );
        println!(
            "Recognition control {lang} expected_known={} agreement={hits}/{sampled}",
            expected.is_some()
        );
        Ok(())
    }
    fn session(&self, stem: &Path, observe: impl FnMut(&Monitor)) -> Result<Vec<Segment>> {
        self.finish(self.start(stem, true)?, observe)
    }
    fn finish(&self, mut e: Engine, mut observe: impl FnMut(&Monitor)) -> Result<Vec<Segment>> {
        let begin = Instant::now();
        let mut last = None;
        while !e.is_done() {
            ensure!(
                begin.elapsed() < Duration::from_secs(70),
                "Scene did not shut down"
            );
            let s = e.monitor();
            if last != Some(s.elapsed) {
                observe(&s);
                last = Some(s.elapsed);
            }
            if let Some(w) = e.problem() {
                anyhow::bail!("Worker reported {w}");
            }
            thread::sleep(Duration::from_millis(24));
        }
        e.join();
        let s = e.monitor();
        ensure!(s.phase == Phase::Stopped, "Scene failed. {}", s.message);
        ensure!(s.metrics.dropped_audio == 0 && s.metrics.dropped_windows == 0);
        let store = session_store::Store::open(&self.cfg.storage)?;
        let id = s.session.context("Missing session ID")?;
        let rows = store.load(id)?;
        ensure!(e.new_segments(0) == rows, "Reloaded transcript mismatch");
        let labels = s.metrics.attribution;
        let words = |predicate: fn(&Segment) -> bool| {
            rows.iter()
                .filter(|row| predicate(row))
                .map(|r| r.words.len() as u64)
                .sum::<u64>()
        };
        ensure!(
            labels.total() == words(|_| true)
                && labels.manual == words(|r| r.speaker.corrected && r.speaker.track.is_none())
                && labels.contextual <= labels.visible
                && labels.visible == words(|r| r.speaker.track.is_some())
                && labels.off_camera
                    == words(|r| r.speaker.name == "Off-camera" && r.speaker.track.is_none())
                && labels.unknown()
                    == words(|r| r.speaker.name == "Unknown" && r.speaker.track.is_none()),
            "Attribution totals did not match the saved words"
        );
        println!(
            "Saved words visible={} contextual={} off_camera={} missing={} competing={} weak={}",
            labels.visible,
            labels.contextual,
            labels.off_camera,
            labels.missing,
            labels.competing,
            labels.weak
        );
        ensure!(
            store.history()?.iter().any(|entry| entry.id == id
                && entry.finished
                && entry.capture == Some(session_store::CaptureReport::default())),
            "Unexpected or missing capture report"
        );
        if self.cfg.keep_audio {
            let file = hound::WavReader::open(store.audio_path(id))?;
            ensure!(
                file.spec().sample_rate == 16000
                    && file.duration() >= 159744
                    && file.duration() <= 160256
            );
        }
        Ok(rows)
    }
}

#[test]
#[ignore = "licensed AV and all four selected models"]
fn consent_persistence_reopen_append_disable_reject_and_forget() -> Result<()> {
    let mut lab = Lab::new()?;
    let id = lab.enroll(None)?;
    ensure!(lab.enroll(Some(id))? == id);
    let mut profiles = identity_store::Store::open(&lab.cfg.storage)?;
    ensure!(profiles.list()?[0].samples.len() == 2 * face_recognition::MIN_SAMPLES);
    lab.preview_recognition("en", None)?;
    lab.cfg.recognize = true;
    lab.preview_recognition("en", Some(id))?;
    lab.preview_recognition("de", None)?;
    profiles.edit(id, "Test A", false)?;
    lab.preview_recognition("en", None)?;
    profiles.edit(id, "Renamed", true)?;
    lab.cfg.keep_audio = true;
    lab.cfg.language = Language::English;
    let rows = lab.session(&lab.fixtures.join("en"), |_| {})?;
    let count = rows
        .iter()
        .filter(|r| r.speaker.profile == Some(id) && r.speaker.name == "Renamed")
        .count();
    println!(
        "Persisted name applied to {count}/{} transcript segments",
        rows.len()
    );
    ensure!(count > 0, "No matched speaker reached the transcript");
    profiles.remove(id)?;
    ensure!(profiles.list()?.is_empty());
    lab.preview_recognition("en", None)
}

/// Keep consent and gallery changes on the real worker path. The file is a
/// temporary copy of a licensed later excerpt, never a camera capture.
#[test]
#[ignore = "licensed later excerpt and local vision models"]
fn live_name_survives_dim_bursts_but_clears_on_opt_out() -> Result<()> {
    use face_recognition::MatchState;
    let mut lab = Lab::new()?;
    lab.cfg.threshold = face_recognition::DEFAULT_THRESHOLD;
    lab.cfg.detection_hz = 12;
    let id = lab.enroll(None)?;
    let gallery = identity_store::Store::open(&lab.cfg.storage)?.list()?;
    ensure!(gallery.len() == 1 && gallery[0].id == id);
    let stem = dim_clip(&lab, Lighting::Bursts)?;
    lab.cfg.recognize = true;
    let mut e = lab.start(&stem, false)?;
    let began = Instant::now();
    let mut step = 0;
    let mut last = None;
    let (mut exposed, mut dark, mut opted_out, mut returned) = (0, 0, 0, 0);
    loop {
        let s = e.monitor();
        ensure!(
            began.elapsed() < Duration::from_secs(30),
            "Preview timed out"
        );
        if let Some(error) = e.problem() {
            anyhow::bail!("{error}");
        }
        if e.is_done() || s.elapsed >= 9650 {
            break;
        }
        if let [f] = s.faces.as_slice()
            && last != Some(f.at)
        {
            last = Some(f.at);
            ensure!(f.profile.is_none() || f.profile == Some(id));
            if step == 0 && Lighting::Bursts.dim(f.at) {
                dark += 1;
                exposed += usize::from(f.profile == Some(id));
            }
            if step == 1 || step == 2 {
                ensure!(
                    f.profile.is_none() && f.match_state == MatchState::Idle,
                    "A disabled name returned"
                );
                opted_out += 1;
            }
            if step == 3 && f.profile == Some(id) {
                returned += 1;
            }
            if step == 0 && f.at >= 4900 && f.profile == Some(id) {
                e.update_profiles(gallery.clone(), false);
                ensure!(
                    e.monitor().faces.iter().all(|face| face.profile.is_none()),
                    "Stale suggestion immediately after opt-out"
                );
                step = 1;
            } else if step == 1 && f.at >= 5600 {
                let mut disabled = gallery.clone();
                disabled[0].enabled = false;
                e.update_profiles(disabled, true);
                step = 2;
            } else if step == 2 && f.at >= 6620 {
                e.update_profiles(gallery.clone(), true);
                step = 3;
            }
        }
        thread::sleep(Duration::from_millis(12));
    }
    e.stop();
    e.join();
    let s = e.monitor();
    ensure!(s.phase == Phase::Stopped);
    let m = s.metrics;
    println!(
        "Dim preview matched={exposed}/{dark} opted_out={opted_out} returned={returned} checks={} quick={} light={} provider={}",
        m.face_checks, m.fast_face_checks, m.exposure_matches, m.encoder
    );
    ensure!(
        dark >= 8 && exposed * 2 > dark && m.exposure_matches > 0 && m.fast_face_checks > 0,
        "No continuity through the dim intervals"
    );
    ensure!(
        step == 3 && opted_out >= 8 && returned >= 8,
        "Opt-out or subsequent reacquisition failed"
    );
    if let Some(value) = env::var_os("VOXTRACK_TEST_RETURN_REPEATS") {
        let repeats: u32 = value.to_str().context("Specify a repeat count")?.parse()?;
        saved_return::measure(&lab, &stem, id, repeats, Lighting::Bursts)?;
    }
    let after = identity_store::Store::open(&lab.cfg.storage)?.list()?;
    ensure!(
        after.len() == 1 && after[0].samples.len() == gallery[0].samples.len(),
        "Preview modified the enrollment"
    );
    Ok(())
}

#[derive(Clone, Copy)]
enum Lighting {
    Bursts,
    Steady,
}
impl Lighting {
    fn dim(self, at: u64) -> bool {
        at >= 1800 && (matches!(self, Self::Steady) || (at - 1800) % 2000 < 760)
    }
}

fn dim_clip(lab: &Lab, lighting: Lighting) -> Result<PathBuf> {
    let source = lab.fixtures.join("en-return");
    let stem = lab.root.path().join("dim-preview");
    fs::copy(source.with_extension("wav"), stem.with_extension("wav"))?;
    let mut input = BufReader::new(File::open(source.with_extension("rgb"))?);
    let mut output = BufWriter::new(File::create(stem.with_extension("rgb"))?);
    let mut rgb = vec![0; STRIDE];
    for i in 0..250 {
        input.read_exact(&mut rgb)?;
        if lighting.dim(i * 40) {
            for value in &mut rgb {
                *value = (*value as f32 * 0.22).round() as u8;
            }
        }
        output.write_all(&rgb)?;
    }
    output.flush()?;
    drop(output);
    Ok(stem)
}

#[test]
#[ignore = "licensed later excerpt and local models"]
fn saved_profile_during_sustained_dim_light() -> Result<()> {
    let mut lab = Lab::new()?;
    lab.cfg.threshold = face_recognition::DEFAULT_THRESHOLD;
    lab.cfg.detection_hz = 12;
    let id = lab.enroll(None)?;
    lab.cfg.recognize = true;
    let stem = dim_clip(&lab, Lighting::Steady)?;
    let repeats = match env::var_os("VOXTRACK_TEST_STEADY_REPEATS") {
        Some(n) => n.to_str().context("Specify a repeat count")?.parse()?,
        None => 1,
    };
    saved_return::measure(&lab, &stem, id, repeats, Lighting::Steady)?;
    let gallery = identity_store::Store::open(&lab.cfg.storage)?.list()?;
    ensure!(gallery.len() == 1 && gallery[0].id == id);
    ensure!(gallery[0].samples.len() == face_recognition::MIN_SAMPLES);
    Ok(())
}

mod saved_return;

/// A second process gets only the closed, protected test database. It cannot
/// see the parent's in-memory embeddings or cached model sessions.
#[test]
#[ignore = "licensed later excerpt, a second subject and the selected local models"]
fn saved_profile_in_another_process_and_later_video() -> Result<()> {
    const SOURCE: &str = "VOXTRACK_TEST_REOPEN_COPY";
    const MARKER: &str = "Restart control complete";
    let mut lab = Lab::new()?;
    let Some(source) = env::var_os(SOURCE) else {
        lab.enroll(None)?;
        let result = std::process::Command::new(env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "saved_profile_in_another_process_and_later_video",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(SOURCE, lab.cfg.storage.join("participants.sqlite"))
            .output()?;
        let stdout = String::from_utf8_lossy(&result.stdout);
        let summary = stdout.lines().find(|line| line.contains(MARKER));
        ensure!(
            result.status.success() && summary.is_some(),
            "Restart probe failed. {}",
            String::from_utf8_lossy(&result.stderr)
        );
        if let Some(line) = summary {
            println!("{line}");
        }
        return Ok(());
    };

    // Work exclusively on a copy in this process's own temporary directory.
    // In particular, never open the input path as a writable SQLite database.
    fs::copy(source, lab.cfg.storage.join("participants.sqlite"))?;
    let gallery = identity_store::Store::open(&lab.cfg.storage)?;
    let profiles = gallery.list()?;
    ensure!(
        profiles.len() == 1 && profiles[0].samples.len() == face_recognition::MIN_SAMPLES,
        "Expected a single, four-sample test enrollment"
    );
    let id = profiles[0].id;
    let clip = assemble_with_left(&lab, Scene::FullTurns, "en-return")?;
    lab.cfg.recognize = true;
    let mut visible = [0usize; 2];
    let mut named = [0usize; 2];
    let mut mismatch = false;
    let rows = lab.session(&clip, |s| {
        if s.elapsed < 1_350 {
            return;
        }
        for f in &s.faces {
            let side = usize::from(f.rect.center()[0] >= 320.);
            visible[side] += 1;
            if let Some(profile) = f.profile {
                named[side] += 1;
                mismatch |= profile != id;
            }
        }
    })?;
    ensure!(
        visible.iter().all(|n| *n >= 10) && named[0] * 2 >= visible[0],
        "Expected recognition on at least half the visible left-side observations"
    );
    ensure!(
        !mismatch && named[1] == 0,
        "Profile applied to an unrelated face"
    );

    let mut words = [0usize; 2];
    let mut attributed = [0usize; 2];
    for row in &rows {
        ensure!(row.speaker.profile.is_none_or(|p| p == id));
        for w in &row.words {
            if let Some(side) = Scene::FullTurns.stable_side(w.start + (w.end - w.start) / 2) {
                words[side] += 1;
                attributed[side] += usize::from(row.speaker.profile == Some(id));
            }
        }
    }
    ensure!(
        words.iter().all(|n| *n > 0) && attributed[0] > 0 && attributed[1] == 0,
        "Expected the saved identity only during its own turn"
    );
    gallery.clear()?;
    ensure!(gallery.list()?.is_empty());
    lab.preview_recognition("en-return", None)?;
    println!(
        "{MARKER} named_polls={named:?} visible_polls={visible:?} named_words={attributed:?} words={words:?}"
    );
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    Alternating,
    FullTurns,
    MovingDistractor,
    Overlap,
    Three,
    Dark,
    OffCamera,
    Silent,
    Noise,
    Quiet,
    QuietNoise,
}
fn audio(path: &Path) -> Result<Vec<i16>> {
    let mut wav = hound::WavReader::open(path)?;
    Ok(wav.samples::<i16>().collect::<Result<Vec<_>, _>>()?)
}
fn first_center(detector: &mut Detector, frame: Frame) -> Result<usize> {
    let d = detector.detect(&frame, 0.70)?;
    Ok(d.first().context("No face in first frame")?.rect.center()[0].round() as usize)
}
fn tile(
    output: &mut [u8],
    source: &[u8],
    source_width: usize,
    center: usize,
    index: usize,
    n: usize,
) {
    let target_x = index * WIDTH / n;
    let width = (index + 1) * WIDTH / n - target_x;
    let left = center.saturating_sub(width / 2).min(source_width - width);
    for y in 0..HEIGHT {
        let from = (source_width * y + left) * 3;
        let to = (WIDTH * y + target_x) * 3;
        output[to..to + width * 3].copy_from_slice(&source[from..from + width * 3]);
    }
}
/// Generate composites only in the temporary test directory. Keep source timing.
fn assemble(lab: &Lab, scene: Scene) -> Result<PathBuf> {
    assemble_with_left(lab, scene, "en")
}
fn assemble_with_left(lab: &Lab, scene: Scene, source: &str) -> Result<PathBuf> {
    let dir = &lab.fixtures;
    let stem = lab.root.path().join(format!("{scene:?}"));
    let en = audio(&dir.join(format!("{source}.wav")))?;
    let de = audio(&dir.join("de.wav"))?;
    let mut wav = hound::WavWriter::create(
        stem.with_extension("wav"),
        hound::WavSpec {
            sample_rate: 16000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    let n = if matches!(scene, Scene::FullTurns | Scene::MovingDistractor) {
        525
    } else if matches!(scene, Scene::Silent | Scene::Noise | Scene::QuietNoise) {
        100
    } else {
        250
    };
    let mut rng = 3181u32;
    for i in 0..n * 640 {
        let sample = match scene {
            Scene::FullTurns | Scene::MovingDistractor if i >= 176000 => de[i - 176000],
            Scene::FullTurns | Scene::MovingDistractor if i >= 160000 => 0,
            Scene::Alternating | Scene::Three if i >= 80000 => de[i],
            Scene::Overlap => ((i32::from(en[i]) + i32::from(de[i])) / 2) as i16,
            Scene::Silent => 0,
            Scene::Quiet => en[i] / 64,
            Scene::Noise | Scene::QuietNoise => {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                (rng >> 16) as i16 / if scene == Scene::Noise { 24 } else { 1536 }
            }
            _ => en[i],
        };
        wav.write_sample(sample)?;
    }
    wav.finalize()?;
    let mut a = BufReader::new(File::open(dir.join(format!("{source}.rgb")))?);
    let mut b = BufReader::new(File::open(dir.join("de.rgb"))?);
    let mut out = BufWriter::new(File::create(stem.with_extension("rgb"))?);
    let mut left = vec![0; STRIDE];
    let mut right = vec![0; STRIDE];
    let mut tile_frame = vec![110; STRIDE];
    let mut centers = [0; 3];
    let third = image::open(dir.join("astronaut.png"))?.into_rgb8();
    let mut still = Vec::new();
    for t in 0..n {
        match scene {
            Scene::FullTurns => {
                // Freeze the inactive tile. Leave one second between turns.
                if t < 250 {
                    a.read_exact(&mut left)?;
                }
                if t == 0 || t > 275 {
                    b.read_exact(&mut right)?;
                }
            }
            Scene::MovingDistractor => {
                // Both turns show exactly the same moving faces. Only the
                // soundtrack changes. Freeze both for the one-second pause.
                if t == 275 {
                    a.rewind()?;
                    b.rewind()?;
                }
                if !(250..275).contains(&t) {
                    a.read_exact(&mut left)?;
                    b.read_exact(&mut right)?;
                }
            }
            _ => {
                a.read_exact(&mut left)?;
                b.read_exact(&mut right)?;
            }
        }
        if t == 0
            && matches!(
                scene,
                Scene::Alternating
                    | Scene::FullTurns
                    | Scene::Three
                    | Scene::Overlap
                    | Scene::MovingDistractor
            )
        {
            let ort = inference::environment()?;
            let mut det =
                Detector::load(&ort, &lab.cfg.library().verified("yunet")?, Backend::Cpu)?;
            centers[0] = first_center(&mut det, Frame::from_rgb(0, WIDTH, HEIGHT, left.clone())?)?;
            centers[1] = first_center(&mut det, Frame::from_rgb(0, WIDTH, HEIGHT, right.clone())?)?;
            centers[2] = first_center(
                &mut det,
                Frame::from_rgb(0, 512, 512, third.as_raw().clone())?,
            )?;
            still.clone_from(&right);
        }
        match scene {
            Scene::Alternating
            | Scene::FullTurns
            | Scene::Three
            | Scene::Overlap
            | Scene::MovingDistractor => {
                let columns = if scene == Scene::Three { 3 } else { 2 };
                if t == 125 {
                    still.clone_from(&left);
                }
                let both = matches!(
                    scene,
                    Scene::Overlap | Scene::FullTurns | Scene::MovingDistractor
                );
                tile(
                    &mut tile_frame,
                    if t < 125 || both { &left } else { &still },
                    WIDTH,
                    centers[0],
                    0,
                    columns,
                );
                tile(
                    &mut tile_frame,
                    if t >= 125 || both { &right } else { &still },
                    WIDTH,
                    centers[1],
                    1,
                    columns,
                );
                if columns == 3 {
                    tile(&mut tile_frame, third.as_raw(), 512, centers[2], 2, columns);
                }
            }
            Scene::Dark => {
                for (dst, src) in tile_frame.iter_mut().zip(&left) {
                    *dst = *src / 16;
                }
            }
            Scene::OffCamera => {}
            Scene::Silent | Scene::Noise | Scene::Quiet | Scene::QuietNoise => {
                tile_frame.copy_from_slice(&left)
            }
        }
        out.write_all(&tile_frame)?;
    }
    out.flush()?;
    Ok(stem)
}
#[derive(Default)]
struct Seen {
    observations: usize,
    all: usize,
    active: [usize; 3],
    wrong: usize,
    simultaneous: usize,
    samples: [Vec<f32>; 3],
    tracks: HashMap<TrackId, [usize; 3]>,
}
impl Scene {
    fn stable_side(self, at: u64) -> Option<usize> {
        let transition = if matches!(self, Self::FullTurns | Self::MovingDistractor) {
            9900..12200
        } else {
            4900..6200
        };
        (at >= 1350 && !transition.contains(&at)).then_some(usize::from(at >= transition.end))
    }
}
impl Seen {
    /// Check the persisted word labels as well as the live highlights. The
    /// tiles have fixed positions, so a track spanning two tiles is unsafe.
    fn word_assignments(
        &self,
        scene: Scene,
        rows: &[Segment],
    ) -> Result<([usize; 2], usize, usize)> {
        let mut matched = [0; 2];
        let mut wrong = 0;
        let mut withheld = 0;
        for row in rows {
            ensure!(
                row.speaker.profile.is_none(),
                "Unenrolled track assigned a stored profile"
            );
            for w in &row.words {
                let t = w.start + (w.end - w.start) / 2;
                let Some(expected) = scene.stable_side(t) else {
                    continue;
                };
                let Some(counts) = row.speaker.track.and_then(|id| self.tracks.get(&id)) else {
                    withheld += 1;
                    continue;
                };
                if counts[expected] > 0 && counts.iter().sum::<usize>() == counts[expected] {
                    matched[expected] += 1;
                } else {
                    wrong += 1;
                }
            }
        }
        Ok((matched, wrong, withheld))
    }
    fn add(&mut self, s: &Monitor, scene: Scene, n: usize) {
        let Some(expected) = scene.stable_side(s.elapsed) else {
            return;
        };
        self.observations += 1;
        if s.faces.len() >= n {
            self.all += 1;
        }
        let mut speaking = 0;
        for f in &s.faces {
            let col = ((f.rect.center()[0] * n as f32 / WIDTH as f32) as usize).min(n - 1);
            self.tracks.entry(f.track).or_default()[col] += 1;
            if f.scored_at.is_some() {
                self.samples[col].push(f.probability);
            }
            if !f.uncertain && f.probability >= SPEAKING {
                self.active[col] += 1;
                speaking += 1;
                if scene != Scene::Overlap && col != expected {
                    self.wrong += 1;
                }
            }
        }
        if speaking >= 2 {
            self.simultaneous += 1;
        }
    }
}
/// Keep name continuity separate from the decision to assign audible words.
/// Enrollment and the two or three visible tiles all use licensed fixtures.
#[test]
#[ignore = "licensed composites, opt-in recognition and the selected local models"]
fn saved_name_and_short_turns_with_a_shared_gpu() -> Result<()> {
    let mut lab = Lab::new()?;
    lab.cfg.vision = match env::var("VOXTRACK_TEST_FACE_BACKEND").as_deref() {
        Err(_) | Ok("auto") => Backend::Auto,
        Ok("cpu") => Backend::Cpu,
        Ok("directml") => Backend::Accelerated,
        _ => anyhow::bail!("Select auto, cpu or directml for VOXTRACK_TEST_FACE_BACKEND"),
    };
    lab.cfg.detection_hz = 12;
    lab.cfg.speaker_hz = 10;
    let id = lab.enroll(None)?;
    lab.cfg.recognize = true;
    for (scene, columns) in [(Scene::Alternating, 2), (Scene::Three, 3)] {
        let stem = assemble(&lab, scene)?;
        let mut seen = Seen::default();
        let mut last = None;
        let mut named = 0;
        let mut visible = 0;
        let mut false_names = 0;
        let mut metrics = engine::Metrics::default();
        let rows = lab.session(&stem, |s| {
            seen.add(s, scene, columns);
            if s.metrics.camera_frames >= metrics.camera_frames {
                metrics.clone_from(&s.metrics);
            }
            if !(1350..10_000).contains(&s.elapsed) {
                return;
            }
            for f in &s.faces {
                let left = f.rect.center()[0] * (columns as f32) < WIDTH as f32;
                if f.profile.is_some() && (!left || f.profile != Some(id)) {
                    false_names += 1;
                }
                if left && last != Some(f.at) {
                    visible += 1;
                    named += usize::from(f.profile == Some(id));
                    last = Some(f.at);
                }
            }
        })?;
        let mut correct = [0; 2];
        let mut labeled = 0;
        let mut wrong = 0;
        let mut withheld = 0;
        for row in &rows {
            for word in &row.words {
                let at = word.start + (word.end - word.start) / 2;
                let Some(side) = scene.stable_side(at) else {
                    continue;
                };
                if let Some(profile) = row.speaker.profile {
                    ensure!(
                        profile == id && side == 0,
                        "A saved name crossed to the other speaker"
                    );
                    labeled += 1;
                }
                let Some(track) = row.speaker.track.and_then(|t| seen.tracks.get(&t)) else {
                    withheld += 1;
                    continue;
                };
                if track[side] > 0 && track[side] == track.iter().sum::<usize>() {
                    correct[side] += 1;
                } else {
                    wrong += 1;
                }
            }
        }
        println!(
            "{scene:?} detector={} encoder={} speaker={} available={named}/{visible} other={false_names} saved={correct:?} named_words={labeled} wrong_words={wrong} withheld={withheld} active={:?} skipped={}",
            metrics.detector, metrics.encoder, metrics.speaker, seen.active, metrics.dropped_video
        );
        if lab.cfg.vision == Backend::Auto
            && metrics.engine == "Vulkan"
            && metrics
                .speech_adapter
                .as_deref()
                .is_some_and(common::is_radeon_860m)
        {
            ensure!(
                metrics.detector == "CPU" && metrics.encoder == "CPU",
                "Wrong face backends on the shared device"
            );
        }
        ensure!(
            visible >= 20 && named * 2 > visible && false_names == 0,
            "Lost or incorrect saved name"
        );
        ensure!(
            labeled > 0 && wrong == 0 && correct.iter().all(|n| *n > 0),
            "Check the saved speaker change"
        );
        ensure!(
            seen.active[0] > 0 && seen.active[1] > 0 && seen.active[2] == 0,
            "Check the live speaker change"
        );
    }
    Ok(())
}

#[test]
#[ignore = "licensed composites, real detection, AV and ASR"]
fn two_alternating_three_visible_and_simultaneous() -> Result<()> {
    let lab = Lab::new()?;
    for scene in [Scene::Alternating, Scene::Three, Scene::Overlap] {
        let stem = assemble(&lab, scene)?;
        let n = if scene == Scene::Three { 3 } else { 2 };
        let mut seen = Seen::default();
        let rows = lab.session(&stem, |s| seen.add(s, scene, n))?;
        let attributed = rows.iter().filter(|r| r.speaker.track.is_some()).count();
        let max: Vec<_> = seen
            .samples
            .iter()
            .map(|x| x.iter().copied().fold(0., f32::max))
            .collect();
        println!(
            "{scene:?} all_faces={}/{} speaking_polls={:?} wrong_side={} simultaneous={} peak={max:?} attributed={attributed}/{}",
            seen.all,
            seen.observations,
            seen.active,
            seen.wrong,
            seen.simultaneous,
            rows.len()
        );
        ensure!(
            seen.all > 10 && seen.all * 2 >= seen.observations && !rows.is_empty(),
            "Missing detections or speech"
        );
        ensure!(
            seen.active[0] > 0 && seen.active[1] > 0,
            "Could not activate both faces"
        );
        ensure!(seen.active[2] == 0, "Static distractor falsely highlighted");
        if scene != Scene::Overlap {
            ensure!(
                seen.wrong * 10 < seen.active.iter().sum::<usize>(),
                "Too many wrong-side highlights"
            );
            ensure!(attributed > 0, "No visible speaker attribution");
            let (matched, wrong, withheld) = seen.word_assignments(scene, &rows)?;
            println!(
                "{scene:?} stable_words_per_side={matched:?} wrong_side_words={wrong} unassigned_or_unseen={withheld}"
            );
            ensure!(
                matched.iter().all(|n| *n > 0),
                "Expected final word attribution on each side"
            );
            ensure!(
                wrong == 0,
                "A final word was assigned to the wrong visual track"
            );
        } else {
            ensure!(seen.simultaneous > 0, "No overlapping speakers detected");
            ensure!(attributed < rows.len(), "Expected ambiguous speech");
        }
    }
    Ok(())
}
#[test]
fn recording_label_rejects_empty_or_reserved_names() {
    for input in [
        "",
        "  ",
        " Unknown ",
        "OFF-camera",
        "Line\nbreak",
        &"x".repeat(81),
    ] {
        assert!(Engine::recording_label(input).is_err());
    }
    assert!(Engine::recording_label("  Speaker A  ").is_ok_and(|s| s == "Speaker A"));
}

#[test]
#[ignore = "licensed audio and an isolated session store"]
fn one_speaker_is_scoped_to_one_audio_only_recording() -> Result<()> {
    let mut lab = Lab::new()?;
    lab.cfg.use_camera = false;
    let stem = lab.fixtures.join("en");
    let replay = Replay {
        stem: stem.clone(),
        width: WIDTH,
        height: HEIGHT,
        repeats: 1,
    };
    let label = "Narrator";
    let engine = Engine::record_as(lab.cfg.clone(), Some(replay), lab.cache.clone(), label)?;
    ensure!(engine.single_speaker() == Some(label));
    let rows = lab.finish(engine, |_| {})?;
    ensure!(
        !rows.is_empty()
            && rows.iter().all(|r| r.speaker.corrected
                && r.speaker.name == label
                && r.speaker.profile.is_none()
                && r.speaker.track.is_none()),
        "Failed to save the one-speaker label"
    );
    ensure!(
        identity_store::Store::open(&lab.cfg.storage)?
            .list()?
            .is_empty()
    );
    let auto = lab.start(&stem, true)?;
    ensure!(auto.single_speaker().is_none());
    let rows = lab.finish(auto, |_| {})?;
    ensure!(
        !rows.is_empty()
            && rows
                .iter()
                .all(|r| !r.speaker.corrected && r.speaker.name == "Unknown"),
        "Manual label leaked into a later recording"
    );
    Ok(())
}

#[test]
#[ignore = "licensed speech, a frozen enrolled listener and an isolated gallery"]
fn a_recognized_listener_does_not_inherit_an_off_camera_voice() -> Result<()> {
    let mut lab = Lab::new()?;
    let profile = lab.enroll(None)?;
    lab.cfg.recognize = true;
    lab.cfg.language = Language::German;
    // Freeze a known subject. Only the unrelated German soundtrack is audible.
    let stem = lab.root.path().join("listener");
    let mut frame = vec![0; STRIDE];
    File::open(lab.fixtures.join("en.rgb"))?.read_exact(&mut frame)?;
    let mut out = BufWriter::new(File::create(stem.with_extension("rgb"))?);
    for _ in 0..250 {
        out.write_all(&frame)?;
    }
    out.flush()?;
    drop(out);
    for divisor in [1, 64] {
        let mut reader = hound::WavReader::open(lab.fixtures.join("de.wav"))?;
        let mut wav = hound::WavWriter::create(stem.with_extension("wav"), reader.spec())?;
        for sample in reader.samples::<i16>() {
            wav.write_sample(sample? / divisor)?;
        }
        wav.finalize()?;
        let mut adjusted = 0;
        let mut recognized = 0;
        let rows = lab.session(&stem, |s| {
            adjusted = s.metrics.leveled_asd_windows;
            recognized += usize::from(s.faces.iter().any(|f| f.profile == Some(profile)));
        })?;
        ensure!(
            recognized >= 10 && !rows.is_empty(),
            "Missing face match or speech in listener control"
        );
        ensure!(
            rows.iter()
                .all(|r| r.speaker.track.is_none() && r.speaker.profile.is_none()),
            "Recognized listener incorrectly received speech"
        );
        if divisor > 1 {
            ensure!(
                adjusted > 0,
                "Quiet listener did not exercise the level adjustment"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "licensed controls for audio and lighting"]
fn off_camera_dark_silent_mouth_and_background_noise() -> Result<()> {
    let mut lab = Lab::new()?;
    lab.cfg.language = Language::English;
    for scene in [Scene::OffCamera, Scene::Dark, Scene::Silent, Scene::Noise] {
        let stem = assemble(&lab, scene)?;
        let mut active = 0;
        let mut seen = 0;
        let rows = lab.session(&stem, |s| {
            if !s.faces.is_empty() {
                seen += 1;
            }
            if s.faces
                .iter()
                .any(|f| !f.uncertain && f.probability >= SPEAKING)
            {
                active += 1;
            }
        })?;
        let off = rows
            .iter()
            .filter(|s| s.speaker.name == "Off-camera")
            .count();
        println!(
            "{scene:?} rows={} off_camera={off} visible_polls={seen} active_polls={active}",
            rows.len()
        );
        match scene {
            Scene::OffCamera => ensure!(off > 0 && rows.iter().all(|s| s.speaker.track.is_none())),
            Scene::Dark => {
                ensure!(!rows.is_empty() && rows.iter().all(|s| s.speaker.name == "Unknown"))
            }
            Scene::Silent | Scene::Noise => ensure!(seen > 10 && rows.is_empty() && active == 0),
            _ => unreachable!(),
        }
    }
    Ok(())
}

#[test]
#[ignore = "quiet licensed speech and generated quiet noise"]
fn quiet_voice_preserves_attribution_and_rejects_quiet_noise() -> Result<()> {
    let mut lab = Lab::new()?;
    for scene in [Scene::Quiet, Scene::QuietNoise] {
        lab.cfg.keep_audio = scene == Scene::Quiet;
        let stem = assemble(&lab, scene)?;
        let mut active = 0;
        let mut adjusted = 0;
        let rows = lab.session(&stem, |s| {
            adjusted = s.metrics.leveled_asd_windows;
            active += usize::from(
                s.faces
                    .iter()
                    .any(|f| !f.uncertain && f.probability >= SPEAKING),
            );
        })?;
        let words: usize = rows.iter().map(|r| r.words.len()).sum();
        let visual: usize = rows
            .iter()
            .filter(|r| r.speaker.track.is_some())
            .map(|r| r.words.len())
            .sum();
        println!("{scene:?} words={words} visible_speaker_words={visual} active_polls={active}");
        if scene == Scene::Quiet {
            ensure!(
                words >= 12 && visual * 4 >= words * 3 && active > 0 && adjusted > 0,
                "Quiet speech or speaker assignment lost"
            );
            let store = session_store::Store::open(&lab.cfg.storage)?;
            let id = store
                .history()?
                .first()
                .context("Missing quiet recording")?
                .id;
            ensure!(
                audio(&store.audio_path(id))? == audio(&stem.with_extension("wav"))?,
                "Speaker adjustment changed a saved audio sample"
            );
        } else {
            ensure!(
                words == 0 && active == 0,
                "Low-level white noise became speech"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "licensed replay and temporary SQLite fault injection"]
fn failed_autosave_is_interrupted_and_preserves_earlier_lines() -> Result<()> {
    let mut lab = Lab::new()?;
    lab.cfg.use_camera = false;
    let store = session_store::Store::open(&lab.cfg.storage)?;
    // Reject a later speech batch. This database was created for this test
    // only and the trigger is dropped before retrying an independent session.
    let db = identity_store::open_database(&lab.cfg.storage.join("sessions.sqlite"))?;
    db.execute_batch(
        "CREATE TRIGGER fail_second_line BEFORE INSERT ON segments
        WHEN NEW.seq >= 1 BEGIN SELECT RAISE(ABORT, 'intentional write failure'); END;",
    )?;
    let stem = lab.fixtures.join("en");
    let mut engine = lab.start(&stem, true)?;
    engine.join();
    let result = engine.monitor();
    ensure!(result.phase == Phase::Failed && result.message.contains("Autosave failed"));
    let id = result.session.context("Missing interrupted session")?;
    let history = store.history()?;
    ensure!(
        history.len() == 1
            && history[0].id == id
            && !history[0].finished
            && history[0].capture.is_none()
    );
    ensure!(history[0].count == 1 && !history[0].recorded);
    let earlier = store.load(id)?;
    ensure!(earlier.len() == 1 && earlier == engine.new_segments(0));
    db.execute_batch("DROP TRIGGER fail_second_line")?;
    let rows = lab.session(&stem, |_| {})?;
    ensure!(rows.len() > 1 && store.history()?[0].finished);
    ensure!(store.load(id)? == earlier);
    Ok(())
}

#[test]
#[ignore = "licensed full-length English and German turns"]
fn full_english_and_german_turns_keep_visual_labels_on_the_correct_side() -> Result<()> {
    let lab = Lab::new()?;
    let scene = Scene::FullTurns;
    let stem = assemble(&lab, scene)?;
    let mut seen = Seen::default();
    let rows = lab.session(&stem, |s| seen.add(s, scene, 2))?;
    let (matched, wrong, withheld) = seen.word_assignments(scene, &rows)?;
    println!(
        "FullTurns stable_words_per_side={matched:?} wrong_side_words={wrong} unassigned_or_unseen={withheld} active={:?} wrong_side_polls={}",
        seen.active, seen.wrong
    );
    ensure!(
        matched.iter().all(|n| *n >= 5),
        "Too few final labels on one side of the handover"
    );
    ensure!(wrong == 0, "A final label crossed the speaker handover");
    ensure!(
        seen.active[0] > 0
            && seen.active[1] > 0
            && seen.wrong * 10 < seen.active.iter().sum::<usize>(),
        "Wrong-side or missing highlights"
    );
    Ok(())
}

#[test]
#[ignore = "licensed two-face replay with simultaneous silent articulation"]
fn only_the_soundtrack_changes_while_both_faces_are_moving() -> Result<()> {
    let lab = Lab::new()?;
    let scene = Scene::MovingDistractor;
    let stem = assemble(&lab, scene)?;
    let mut seen = Seen::default();
    let rows = lab.session(&stem, |s| seen.add(s, scene, 2))?;
    let (matched, wrong, withheld) = seen.word_assignments(scene, &rows)?;
    println!(
        "MovingDistractor stable_words_per_side={matched:?} wrong_side_words={wrong} unassigned_or_unseen={withheld} two_faces={}/{} active={:?} wrong_side_polls={} simultaneous={}",
        seen.all, seen.observations, seen.active, seen.wrong, seen.simultaneous
    );
    ensure!(
        seen.all > 10 && seen.all * 2 >= seen.observations && !rows.is_empty(),
        "Missing video or transcript"
    );
    // This is an ambiguity control. Forcing a minimum number of guesses
    // rewarded false positives on other dubs. The frozen-tile controls
    // independently require positive coverage on both sides.
    ensure!(
        matched.iter().sum::<usize>() + withheld + wrong >= 12,
        "Insufficient speech for the control"
    );
    ensure!(wrong == 0, "An unrelated moving face received a word");
    ensure!(
        seen.wrong * 4 < seen.observations,
        "Too many unrelated highlights"
    );
    ensure!(
        seen.wrong.saturating_sub(seen.simultaneous) * 20 < seen.observations,
        "The silent face appeared to be the only speaker too often"
    );
    Ok(())
}
