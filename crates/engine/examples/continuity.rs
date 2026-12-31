//! Face-name continuity on two licensed, non-overlapping views and a
//! different person. No camera, microphone, stored gallery or saved images.
//! Run as documented in tests/README.md. Only aggregate counts leave the lab.
use anyhow::{Context, Result, ensure};
use common::{Backend, Ms, ProfileId};
use face_recognition::{
    Adjustment, Consensus, DEFAULT_THRESHOLD, Encoder, MIN_SAMPLES, MatchState, Profile,
    consistent, identify,
};
use face_tracking::{Detection, Detector, Tracker};
use inference::catalog::Library;
use std::{
    env,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
};
use video_capture::Frame;

const W: usize = 640;
const H: usize = 360;
const BYTES: usize = W * H * 3;
const FRAMES: u64 = 250;

// Reference policy in 0.1.6. Keep its confirmation, timeout and cadence
// independent of the current production scheduler and compensation logic.
#[derive(Default)]
struct Reference {
    last: Option<Ms>,
    pending: Option<ProfileId>,
    confirmed: bool,
}
impl Reference {
    fn sample(
        &mut self,
        encoder: &mut Encoder,
        frame: &Frame,
        face: &Detection,
        gallery: &[Profile],
    ) -> bool {
        let at = frame.at;
        if self.last.is_none_or(|t| at - t >= 450) {
            let hit = encoder
                .embed(frame, face)
                .ok()
                .and_then(|v| identify(&v, gallery, DEFAULT_THRESHOLD))
                .map(|h| h.id);
            self.confirmed =
                hit.is_some() && self.pending == hit && self.last.is_some_and(|t| at - t <= 1500);
            self.pending = hit;
            self.last = Some(at);
        }
        self.confirmed && self.last.is_some_and(|t| at - t <= 1200)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scene {
    Original,
    Dim,
    Horizontal,
    OffsetDim,
    Vertical,
}
impl Scene {
    fn active(self, at: Ms) -> bool {
        let offset = if matches!(self, Self::OffsetDim | Self::Vertical) {
            1210
        } else {
            1800
        };
        self != Self::Original && at >= offset && (at - offset) % 2000 < 760
    }
    fn apply(self, rgb: &mut [u8]) {
        match self {
            Self::Original => (),
            Self::Dim | Self::OffsetDim => {
                let gain = if self == Self::Dim { 0.22 } else { 0.26 };
                for v in rgb {
                    *v = (*v as f32 * gain).round() as u8;
                }
            }
            Self::Horizontal | Self::Vertical => {
                let src = rgb.to_vec();
                let (length, stride, radius) = if self == Self::Horizontal {
                    (W, 3, 9)
                } else {
                    (H, W * 3, 7)
                };
                for (i, p) in rgb.iter_mut().enumerate() {
                    let at = i / stride % length;
                    let first = at.saturating_sub(radius);
                    let last = (at + radius).min(length - 1);
                    let base = i - at * stride;
                    let sum: usize = (first..=last)
                        .map(|k| src[base + k * stride] as usize)
                        .sum();
                    *p = (sum / (last - first + 1)) as u8;
                }
            }
        }
    }
}

#[derive(Default)]
struct Score {
    named: usize,
    losses: usize,
    last: bool,
    first: Option<Ms>,
}
impl Score {
    fn count(&mut self, at: Ms, visible: bool) {
        self.named += usize::from(visible);
        self.losses += usize::from(self.last && !visible);
        if visible {
            self.first.get_or_insert(at);
        }
        self.last = visible;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Light {
    Steady,
    Noise,
    Cold,
    Dark,
}

struct Lab {
    dir: PathBuf,
    detector: Detector,
    encoder: Encoder,
}
fn read(file: &mut File, i: u64, at: Ms, scene: Scene) -> Result<Frame> {
    let mut rgb = vec![0; BYTES];
    file.seek(SeekFrom::Start(i * BYTES as u64))?;
    file.read_exact(&mut rgb)?;
    scene.apply(&mut rgb);
    Frame::from_rgb(at, W, H, rgb)
}
impl Lab {
    fn open() -> Result<Self> {
        let dir = PathBuf::from(env::var_os("VOXTRACK_FIXTURES").context("Set VOXTRACK_FIXTURES")?);
        let lib = Library::new(env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
        let provider = match env::var("VOXTRACK_TEST_VISION").as_deref() {
            Err(_) | Ok("cpu") => Backend::Cpu,
            Ok("auto") => Backend::Auto,
            _ => anyhow::bail!("Choose cpu or auto for VOXTRACK_TEST_VISION"),
        };
        let ort = inference::environment()?;
        let detector = Detector::load(&ort, &lib.verified("yunet")?, provider)?;
        let encoder = Encoder::load(&ort, &lib.verified("sface")?, provider)?;
        Ok(Self {
            dir,
            detector,
            encoder,
        })
    }
    fn enroll(&mut self, source: &str, id: ProfileId) -> Result<Profile> {
        let mut file = File::open(self.dir.join(source))?;
        let mut samples = Vec::new();
        let mut start = 450;
        let mut next = 0;
        for i in 0..FRAMES / 2 {
            let at = i * 40;
            if at < next {
                continue;
            }
            next += 83;
            if at < start {
                continue;
            }
            let frame = read(&mut file, i, at, Scene::Original)?;
            let faces = self.detector.detect(&frame, 0.75)?;
            if let [face] = faces.as_slice()
                && let Ok(v) = self.encoder.embed(&frame, face)
                && consistent(&samples, &v)
            {
                samples.push(v);
                start = at + 350;
            }
            if samples.len() == MIN_SAMPLES {
                break;
            }
        }
        ensure!(
            samples.len() == MIN_SAMPLES,
            "Incomplete reference enrollment"
        );
        Ok(Profile {
            id,
            name: String::from("Test"),
            enabled: true,
            samples,
        })
    }
    fn compare(&mut self, gallery: &[Profile], known: bool, scene: Scene) -> Result<()> {
        let mut file = File::open(
            self.dir
                .join(if known { "en-return.rgb" } else { "de.rgb" }),
        )?;
        let mut tracker = Tracker::default();
        let mut reference = Reference::default();
        let mut live = Consensus::default();
        let (mut before, mut after) = (Score::default(), Score::default());
        let (mut visible, mut checks, mut light, mut motion) = (0, 0, 0, 0);
        let mut key = None;
        let mut next = 0;
        for i in 0..FRAMES {
            let at = i * 40;
            if at < next {
                continue;
            }
            next += 83;
            let frame = read(
                &mut file,
                i,
                at,
                if scene.active(at) {
                    scene
                } else {
                    Scene::Original
                },
            )?;
            let faces = self.detector.detect(&frame, 0.75)?;
            let tracks = tracker.update(at, &faces);
            let Some(t) = tracks
                .iter()
                .filter(|t| !t.ambiguous)
                .max_by(|a, b| a.face.rect.w.total_cmp(&b.face.rect.w))
            else {
                continue;
            };
            if key != Some((t.id, t.since)) {
                reference = Reference::default();
                live = Consensus::default();
                key = Some((t.id, t.since));
            }
            visible += 1;
            before.count(
                at,
                reference.sample(&mut self.encoder, &frame, &t.face, gallery),
            );
            if live.due(at) {
                let result = live.check(
                    &mut self.encoder,
                    &frame,
                    &t.face,
                    gallery,
                    DEFAULT_THRESHOLD,
                    tracks.len() == 1,
                );
                ensure!(result.state != MatchState::Unavailable, "Face model error");
                checks += 1;
                if result.state == MatchState::Matched {
                    light += usize::from(matches!(
                        result.adjustment,
                        Adjustment::Exposure | Adjustment::VerifiedExposure
                    ));
                    motion += usize::from(result.adjustment == Adjustment::Motion);
                }
            }
            after.count(at, live.current(at).is_some());
        }
        println!(
            "known={known} scene={scene:?} visible={visible} old={} new={} losses={}/{} first_ms={:?}/{:?} checks={checks} light={light} motion={motion}",
            before.named, after.named, before.losses, after.losses, before.first, after.first
        );
        ensure!(visible >= 60 && checks >= 10, "Insufficient detections");
        if known {
            ensure!(after.named * 2 > visible, "Most visible views went unnamed");
            if matches!(scene, Scene::Dim | Scene::Horizontal) {
                ensure!(after.named > before.named, "No improvement on challenge");
            }
        } else {
            ensure!(after.named == 0, "A different person was named");
        }
        Ok(())
    }
    // Start in ordinary light to establish the name, then leave the same
    // person in the dim scene. Also try this after starting in dim light.
    // Run the same measurement with an unenrolled person in the picture.
    fn steady(&mut self, gallery: &[Profile], clip: &str, known: bool, test: Light) -> Result<()> {
        let mut file = File::open(self.dir.join(format!("{clip}.rgb")))?;
        let mut tracker = Tracker::default();
        let mut live = Consensus::default();
        let mut key = None;
        let mut next = 0;
        let mut noise = 51u32;
        let (mut visible, mut named, mut changes, mut checks) = (0, 0, 0, 0);
        let mut before = false;
        for i in 0..FRAMES {
            let at = i * 40;
            if at < next {
                continue;
            }
            next += 83;
            let mut rgb = vec![0; BYTES];
            file.seek(SeekFrom::Start(i * BYTES as u64))?;
            file.read_exact(&mut rgb)?;
            if at >= 1800 || test == Light::Cold {
                for pixel in rgb.as_chunks_mut::<3>().0 {
                    let offset = if test == Light::Noise {
                        // Deterministic luminance jitter, shared by R, G and B.
                        noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                        (noise >> 29) as f32 - 3.5
                    } else {
                        0.
                    };
                    let gain = if test == Light::Dark { 0.14 } else { 0.22 };
                    for x in pixel {
                        *x = (*x as f32 * gain + offset).round().clamp(0., 255.) as u8;
                    }
                }
            }
            let frame = Frame::from_rgb(at, W, H, rgb)?;
            let faces = self.detector.detect(&frame, 0.75)?;
            let tracks = tracker.update(at, &faces);
            let [track] = tracks.as_slice() else {
                continue;
            };
            if track.ambiguous {
                continue;
            }
            if key != Some((track.id, track.since)) {
                key = Some((track.id, track.since));
                live = Consensus::default();
                before = false;
            }
            if live.due(at) {
                let report = live.check(
                    &mut self.encoder,
                    &frame,
                    &track.face,
                    gallery,
                    DEFAULT_THRESHOLD,
                    true,
                );
                checks += 1;
                ensure!(report.state != MatchState::Unavailable, "Face model error");
            }
            let current = live.current(at);
            ensure!(
                current.is_none_or(|hit| known && hit.id == gallery[0].id),
                "An unenrolled person was named"
            );
            if at >= 1800 {
                visible += 1;
                named += usize::from(current.is_some());
                changes += usize::from(before && current.is_none());
            }
            before = current.is_some();
        }
        println!(
            "steady clip={clip} scene={test:?} named={named}/{visible} losses={changes} checks={checks}"
        );
        ensure!(visible >= 40 && checks >= 8, "Insufficient detections");
        if known && matches!(test, Light::Steady | Light::Noise) {
            ensure!(
                named * 10 >= visible * 9,
                "Name lost in sustained dim light"
            );
        }
        Ok(())
    }

    // Even after several successful dim rechecks an unknown face, a
    // disabled profile or a duplicate claim must clear the name at once.
    fn sustained_controls(&mut self, gallery: &[Profile]) -> Result<()> {
        let mut current = File::open(self.dir.join("en-return.rgb"))?;
        let mut other = File::open(self.dir.join("de.rgb"))?;
        let mut disabled = gallery[0].clone();
        disabled.enabled = false;
        let mut duplicate = gallery[0].clone();
        duplicate.id = 2;
        let contested = [gallery[0].clone(), duplicate];
        let withdrawn = [disabled];
        let mut passed = 0;
        for (replacement, profiles) in [
            (true, gallery),
            (false, &withdrawn[..]),
            (false, &contested[..]),
        ] {
            let mut live = Consensus::default();
            let mut paired = 0;
            for i in [0, 3, 15, 27, 39, 51, 63, 75] {
                let at = i * 40;
                let scene = if i < 15 { Scene::Original } else { Scene::Dim };
                let frame = read(&mut current, i, at, scene)?;
                let faces = self.detector.detect(&frame, 0.75)?;
                ensure!(faces.len() == 1 && live.due(at), "Missing control face");
                let check = live.check(
                    &mut self.encoder,
                    &frame,
                    &faces[0],
                    gallery,
                    DEFAULT_THRESHOLD,
                    true,
                );
                if check.state == MatchState::Matched
                    && check.adjustment == Adjustment::VerifiedExposure
                {
                    paired += 1;
                }
            }
            ensure!(
                paired >= 2 && live.current(3480).is_some(),
                "Need a confirmed dim reference"
            );
            let input = if replacement {
                &mut other
            } else {
                &mut current
            };
            for i in (0..FRAMES).step_by(3) {
                let frame = read(input, i, 3480, Scene::Dim)?;
                let faces = self.detector.detect(&frame, 0.75)?;
                let [face] = faces.as_slice() else {
                    continue;
                };
                if face.score < 0.76 || face.rect.w < 42. || face.rect.h < 42. {
                    continue;
                }
                let check = live.check(
                    &mut self.encoder,
                    &frame,
                    face,
                    profiles,
                    DEFAULT_THRESHOLD,
                    true,
                );
                ensure!(
                    check.state != MatchState::Unavailable && live.current(3480).is_none(),
                    "Retained name after reassessment"
                );
                passed += 1;
                break;
            }
        }
        ensure!(passed == 3, "Missing dim probes");
        println!("prolonged_rejection_scenarios={passed} names_retained=0");
        Ok(())
    }

    // Two actual enrollments. A hard cut at a scheduled comparison
    // must lose the old name even if the tracker supplies the same ID.
    // The second half of each clip has no overlap with enrollment.
    fn swap(&mut self, first: &Profile) -> Result<()> {
        let gallery = [first.clone(), self.enroll("de.rgb", 2)?];
        let mut live = Consensus::default();
        let mut next = 0;
        let mut checks = 0;
        let mut named = 0;
        for (src, id) in [("en-return.rgb", 1), ("de.rgb", 2), ("en-return.rgb", 1)] {
            let mut file = File::open(self.dir.join(src))?;
            let mut count = 0;
            let mut correct = 0;
            let start = next;
            for i in FRAMES / 2..FRAMES {
                let at = start + (i - FRAMES / 2) * 40;
                if !live.due(at) {
                    continue;
                }
                let frame = read(&mut file, i, at, Scene::Original)?;
                let faces = self.detector.detect(&frame, 0.75)?;
                let [face] = faces.as_slice() else { continue };
                if count == 0 && checks > 0 {
                    ensure!(
                        live.current(at).is_some(),
                        "Previous name expired before the cut"
                    );
                }
                let check = live.check(
                    &mut self.encoder,
                    &frame,
                    face,
                    &gallery,
                    DEFAULT_THRESHOLD,
                    true,
                );
                ensure!(check.state != MatchState::Unavailable, "Face model error");
                if let Some(hit) = live.current(at) {
                    ensure!(
                        count > 0 && hit.id == id,
                        "A name crossed the cut or changed on one detection"
                    );
                    correct += 1;
                }
                next = at + 480;
                count += 1;
                if correct == 3 {
                    break;
                }
            }
            ensure!(
                correct == 3 && live.current(next).is_some(),
                "Need a stable name before each cut"
            );
            checks += count;
            named += correct;
        }
        println!("two_profile_cuts=2 fresh_checks={checks} correct_confirmations={named} wrong=0");
        Ok(())
    }
    // Bypass track reset deliberately. The first due comparison sees a
    // different person, a revoked profile or an indistinguishable runner-up.
    fn controls(&mut self, gallery: &[Profile]) -> Result<()> {
        let mut returning = File::open(self.dir.join("en-return.rgb"))?;
        let mut other = File::open(self.dir.join("de.rgb"))?;
        let mut disabled = gallery[0].clone();
        disabled.enabled = false;
        let mut duplicate = gallery[0].clone();
        duplicate.id = 2;
        let contested = [gallery[0].clone(), duplicate];
        let withdrawn = [disabled];
        let mut tested = 0;
        for (replacement, scene, profiles) in [
            (true, Scene::Original, gallery),
            (true, Scene::Dim, gallery),
            (true, Scene::Horizontal, gallery),
            (false, Scene::Original, &withdrawn[..]),
            (false, Scene::Dim, &withdrawn[..]),
            (false, Scene::Original, &contested[..]),
            (false, Scene::Dim, &contested[..]),
        ] {
            let mut live = Consensus::default();
            for i in [0, 3] {
                let frame = read(&mut returning, i, i * 40, Scene::Original)?;
                let faces = self.detector.detect(&frame, 0.75)?;
                ensure!(faces.len() == 1, "Control needs one returning face");
                live.check(
                    &mut self.encoder,
                    &frame,
                    &faces[0],
                    gallery,
                    DEFAULT_THRESHOLD,
                    true,
                );
            }
            ensure!(
                live.current(120).is_some(),
                "Control lacked a confirmed name"
            );
            let input = if replacement {
                &mut other
            } else {
                &mut returning
            };
            let mut seen = 0;
            for i in (0..FRAMES).step_by(3) {
                let at = 600 + seen * 480;
                let frame = read(input, i, at, scene)?;
                let faces = self.detector.detect(&frame, 0.75)?;
                let [face] = faces.as_slice() else { continue };
                if face.score < 0.76 || face.rect.w < 42. || face.rect.h < 42. {
                    continue;
                }
                ensure!(live.due(at));
                let check = live.check(
                    &mut self.encoder,
                    &frame,
                    face,
                    profiles,
                    DEFAULT_THRESHOLD,
                    true,
                );
                ensure!(
                    check.state != MatchState::Unavailable && live.current(at).is_none(),
                    "Name persisted on a rejected comparison"
                );
                seen += 1;
                if seen == 3 {
                    break;
                }
            }
            ensure!(seen == 3, "Missing negative comparisons");
            tested += 1;
        }
        println!(
            "rejection_scenarios={tested} probes={} names_retained=0",
            tested * 3
        );
        Ok(())
    }
}
fn main() -> Result<()> {
    let mut lab = Lab::open()?;
    let gallery = [lab.enroll("en.rgb", 1)?];
    lab.swap(&gallery[0])?;
    lab.controls(&gallery)?;
    lab.sustained_controls(&gallery)?;
    for known in [true, false] {
        for scene in [
            Scene::Original,
            Scene::Dim,
            Scene::Horizontal,
            Scene::OffsetDim,
            Scene::Vertical,
        ] {
            lab.compare(&gallery, known, scene)?;
        }
    }
    let extended = env::var_os("VOXTRACK_TEST_EXTRA_LIGHT").is_some();
    for clip in ["en-return", "de", "en20", "en36", "en75"] {
        if !extended && !matches!(clip, "en-return" | "de") {
            continue;
        }
        for test in [Light::Steady, Light::Noise, Light::Cold, Light::Dark] {
            lab.steady(&gallery, clip, clip != "de", test)?;
        }
    }
    println!(
        "detector={} encoder={}",
        lab.detector.label(),
        lab.encoder.label()
    );
    Ok(())
}
