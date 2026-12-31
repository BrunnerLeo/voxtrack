//! Local SFace embeddings. Only enrollment samples leave short-lived worker memory.
use anyhow::{Result, ensure};
use common::{Backend, Ms, ProfileId};
use face_tracking::Detection;
use inference::{
    Model,
    ort::{self, environment::Environment, value::TensorRef},
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use video_capture::Frame;
use zeroize::{Zeroize, ZeroizeOnDrop};

const SIDE: usize = 112;
const N: usize = SIDE * SIDE;
pub const DIM: usize = 128;
pub const MIN_SAMPLES: usize = 4;
pub const MAX_SAMPLES: usize = 24;
pub const DEFAULT_THRESHOLD: f32 = 0.52;
const MARGIN: f32 = 0.07;
const CANONICAL: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

#[derive(Clone, PartialEq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Embedding(Vec<f32>);
impl Embedding {
    pub fn from_values(v: Vec<f32>) -> Result<Self> {
        let mut embedding = Self(v);
        let norm = embedding.0.iter().map(|x| x * x).sum::<f32>().sqrt();
        ensure!(
            embedding.0.len() == DIM && norm.is_finite() && norm > 1e-6,
            "Invalid face embedding"
        );
        for x in &mut embedding.0 {
            *x /= norm;
        }
        Ok(embedding)
    }
    pub fn valid(&self) -> bool {
        self.0.len() == DIM && (self.cosine(self) - 1.).abs() < 1e-3
    }
    pub fn cosine(&self, b: &Self) -> f32 {
        self.0.iter().zip(b.0.iter()).map(|(x, y)| x * y).sum()
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    pub enabled: bool,
    pub samples: Vec<Embedding>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub id: ProfileId,
    pub confidence: f32,
}

impl Hit {
    /// The unmodified crop must still lead for this participant. A weak
    /// lead may use the short recovery window but cannot renew it.
    fn dim_check(self, prior: ProfileId, threshold: f32) -> Option<Adjustment> {
        (self.id == prior).then_some(if self.confidence >= threshold.max(DEFAULT_THRESHOLD) {
            Adjustment::VerifiedExposure
        } else {
            Adjustment::Exposure
        })
    }
}

/// Average the two nearest enrolled samples. Require both a threshold and separation.
pub fn identify(probe: &Embedding, profiles: &[Profile], threshold: f32) -> Option<Hit> {
    separated(probe, profiles).filter(|h| h.confidence >= threshold.clamp(0.38, 0.95))
}

// An unambiguous lead alone is not a recognition. Only identify and the
// direct threshold check below can admit a new participant.
fn separated(probe: &Embedding, profiles: &[Profile]) -> Option<Hit> {
    let mut best = None;
    let mut second = -1.;
    for p in profiles
        .iter()
        .filter(|p| p.enabled && p.samples.len() >= MIN_SAMPLES)
    {
        let mut top = [-1f32; 2];
        for sample in &p.samples {
            let s = sample.cosine(probe);
            if s > top[0] {
                top[1] = top[0];
                top[0] = s;
            } else if s > top[1] {
                top[1] = s;
            }
        }
        let score = (top[0] + top[1]) * 0.5;
        let old = best.map_or(-1., |h: Hit| h.confidence);
        if score > old {
            second = old;
            best = Some(Hit {
                id: p.id,
                confidence: score,
            });
        } else if score > second {
            second = score;
        }
    }
    best.filter(|h| h.confidence - second >= MARGIN)
}

// An initial hit needs a second, independent detection. After a lost
// match, look again quickly for a short time. A miss clears the name now.
const CHECK_MS: Ms = 450;
const RECHECK_MS: Ms = 120;
const RECOVERY_MS: Ms = 850;
const EXPIRE_MS: Ms = 1200;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum MatchState {
    #[default]
    Idle,
    Checking,
    Matched,
    NoMatch,
    TooSmall,
    Lighting,
    Unavailable,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Adjustment {
    #[default]
    None,
    Exposure,
    /// Both raw and brightness-corrected views independently passed.
    VerifiedExposure,
    Motion,
}

/// At most two encoder calls per detector tick, including when a single
/// face needs help with exposure during an expensive speech decode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CheckBudget {
    Single,
    Light,
    Full,
}

impl CheckBudget {
    pub fn for_scene(faces: usize, pressure: bool) -> Self {
        match (faces, pressure) {
            (1, false) => Self::Full,
            (1, true) => Self::Light,
            _ => Self::Single,
        }
    }
}

impl From<bool> for CheckBudget {
    fn from(spare: bool) -> Self {
        if spare { Self::Full } else { Self::Single }
    }
}

#[derive(Clone, Copy, Default)]
pub struct FaceCheck {
    pub state: MatchState,
    pub adjustment: Adjustment,
}

#[derive(Default)]
pub struct Consensus {
    pending: Option<Hit>,
    confirmed: Option<Hit>,
    last: Option<Ms>,
    last_direct: Option<Ms>,
    next: Ms,
    retry_until: Ms,
}

impl Consensus {
    pub fn due(&self, at: Ms) -> bool {
        at >= self.next
    }

    pub fn fast_check(&self, at: Ms) -> bool {
        self.due(at)
            && self
                .last
                .is_some_and(|last| at.saturating_sub(last) < CHECK_MS)
    }

    pub fn observe(&mut self, at: Ms, hit: Option<Hit>) -> Option<Hit> {
        self.observe_check(at, hit, Adjustment::None)
    }

    fn observe_check(&mut self, at: Ms, hit: Option<Hit>, adjustment: Adjustment) -> Option<Hit> {
        if self.last.is_some_and(|last| at <= last) {
            *self = Self::default();
            return None;
        }
        let previous = self.current(at);
        let direct = matches!(adjustment, Adjustment::None | Adjustment::VerifiedExposure);
        // An adjusted frame can only support a recent direct confirmation.
        // Never bootstrap recognition or move a name using processed pixels.
        let hit = hit
            .filter(|h| adjustment == Adjustment::None || previous.is_some_and(|p| p.id == h.id));
        if self.confirmed.is_some() && previous.is_none() {
            self.pending = None;
        }
        self.confirmed = hit.filter(|h| {
            self.pending.is_some_and(|p| p.id == h.id)
                && self
                    .last
                    .is_some_and(|last| (RECHECK_MS..=EXPIRE_MS).contains(&(at - last)))
        });
        if self.confirmed.is_some() {
            if direct {
                self.last_direct = Some(at);
            }
            self.retry_until = 0;
        } else {
            self.last_direct = None;
            if previous.is_some() {
                self.retry_until = at.saturating_add(RECOVERY_MS);
            }
        }
        self.pending = hit;
        self.last = Some(at);
        let rapid = (self.confirmed.is_none() && (hit.is_some() || at < self.retry_until))
            || (!direct && self.confirmed.is_some());
        self.next = at.saturating_add(if rapid { RECHECK_MS } else { CHECK_MS });
        self.confirmed
    }

    pub fn current(&self, at: Ms) -> Option<Hit> {
        self.confirmed.filter(|_| {
            self.last.is_some_and(|last| last <= at)
                && self
                    .last_direct
                    .is_some_and(|t| t <= at && at - t <= EXPIRE_MS)
        })
    }

    /// Check only a real detection of this track. A single additional
    /// inference is allowed for lighting or, with spare capacity, motion.
    pub fn check(
        &mut self,
        encoder: &mut Encoder,
        frame: &Frame,
        face: &Detection,
        profiles: &[Profile],
        threshold: f32,
        budget: impl Into<CheckBudget>,
    ) -> FaceCheck {
        let budget = budget.into();
        let trusted = self.current(frame.at);
        let mut report = FaceCheck::default();
        let probe = encoder.check_aligned(
            frame,
            face,
            profiles,
            threshold,
            (trusted, budget),
            &mut report,
        );
        encoder.aligned.as_mut_slice().zeroize();
        let hit = match probe {
            Ok(hit) => hit,
            Err(_) => {
                report.state = MatchState::Unavailable;
                None
            }
        };
        self.finish_check(frame.at, hit, report, budget)
    }

    fn finish_check(
        &mut self,
        at: Ms,
        hit: Option<Hit>,
        mut report: FaceCheck,
        budget: CheckBudget,
    ) -> FaceCheck {
        let matched = self.observe_check(at, hit, report.adjustment);
        if matched.is_some() {
            report.state = MatchState::Matched;
            // Under load, use two checks on the same detection at the
            // normal interval instead of a burst of single adjusted checks.
            // A weak raw result still cannot extend the direct deadline.
            if budget == CheckBudget::Light && report.adjustment == Adjustment::Exposure {
                self.next = at.saturating_add(CHECK_MS);
            }
        } else if self.pending.is_some() {
            report.state = MatchState::Checking;
        } else if report.state == MatchState::Idle {
            report.state = MatchState::NoMatch;
        }
        report
    }
}

/// Similarity fit in the inverse direction, from canonical pixels into the camera image.
fn transform(dst: &[[f32; 2]; 5]) -> Result<[f32; 4]> {
    let center = |p: &[[f32; 2]; 5]| {
        [
            p.iter().map(|x| x[0]).sum::<f32>() / 5.,
            p.iter().map(|x| x[1]).sum::<f32>() / 5.,
        ]
    };
    let c = center(&CANONICAL);
    let d = center(dst);
    let (mut a, mut b, mut norm) = (0., 0., 0.);
    for (p, q) in CANONICAL.iter().zip(dst) {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        let (u, v) = (q[0] - d[0], q[1] - d[1]);
        a += x * u + y * v;
        b += x * v - y * u;
        norm += x * x + y * y;
    }
    a /= norm;
    b /= norm;
    ensure!(
        a.is_finite() && b.is_finite() && a.hypot(b) > 0.20,
        "Face is too small to align"
    );
    Ok([a, b, d[0] - a * c[0] + b * c[1], d[1] - b * c[0] - a * c[1]])
}

#[derive(Clone, Copy)]
struct Exposure {
    mean: f32,
    variance: f32,
    inside: usize,
}

impl Exposure {
    fn usable(self) -> bool {
        (24.0..236.0).contains(&self.mean) && self.variance > 100.
    }

    fn gain(self) -> Option<f32> {
        // Only a dim, intact crop with real contrast. Black borders, flat
        // images and bright reflections must not become identity evidence.
        if self.usable()
            || !(15.0..65.0).contains(&self.mean)
            || self.variance < 25.
            || self.inside * 20 < N * 19
        {
            return None;
        }
        Some((74. / self.mean).min(3.))
    }
}

fn brighten(pixels: &mut [f32], gain: f32) -> bool {
    let (mut sum, mut square, mut clipped) = (0., 0., 0usize);
    for v in pixels.iter_mut() {
        *v = (*v * gain).min(255.);
    }
    for i in 0..N {
        let y = pixels[i] * 0.299 + pixels[i + N] * 0.587 + pixels[i + 2 * N] * 0.114;
        sum += y;
        square += y * y;
        clipped += usize::from(y >= 254.);
    }
    let mean = sum / N as f32;
    clipped * 10 <= N
        && Exposure {
            mean,
            variance: square / N as f32 - mean * mean,
            inside: N,
        }
        .usable()
}

/// Sharpen along the weaker gradient only, leaving the perpendicular
/// direction alone. The temporary row/column is cleared after the check.
fn sharpen_motion(pixels: &mut [f32]) -> bool {
    let (mut gx, mut gy) = (0., 0.);
    for y in 8..SIDE - 8 {
        for x in 8..SIDE - 8 {
            let at = N + y * SIDE + x;
            gx += (pixels[at + 1] - pixels[at - 1]).abs();
            gy += (pixels[at + SIDE] - pixels[at - SIDE]).abs();
        }
    }
    if gx.min(gy) >= gx.max(gy) * 0.90 {
        return false;
    }
    let (step, stride) = if gx < gy { (1, SIDE) } else { (SIDE, 1) };
    let mut line = zeroize::Zeroizing::new([0f32; SIDE]);
    for plane in pixels.as_chunks_mut::<N>().0 {
        for row in 3..SIDE - 3 {
            for j in 0..SIDE {
                line[j] = plane[row * stride + j * step];
            }
            for j in 3..SIDE - 3 {
                plane[row * stride + j * step] =
                    (line[j] * 2. - (line[j - 3] + line[j + 3]) * 0.5).clamp(0., 255.);
            }
        }
    }
    true
}

pub struct Encoder {
    model: Model,
    aligned: Vec<f32>,
}
impl Drop for Encoder {
    fn drop(&mut self) {
        self.aligned.zeroize()
    }
}
impl Encoder {
    pub fn load(env: &Environment, path: &Path, provider: Backend) -> Result<Self> {
        Ok(Self {
            model: Model::load(env, path, provider)?,
            aligned: vec![0.; 3 * N],
        })
    }
    pub fn label(&self) -> &'static str {
        self.model.label()
    }
    pub fn embed(&mut self, frame: &Frame, face: &Detection) -> Result<Embedding> {
        // Enrollment always requires the original, unadjusted crop.
        let result = (|| {
            let view = self.align(frame, face)?;
            ensure!(view.usable(), "Face needs better lighting or contrast");
            self.forward()
        })();
        self.aligned.as_mut_slice().zeroize();
        result
    }

    fn check_aligned(
        &mut self,
        frame: &Frame,
        face: &Detection,
        profiles: &[Profile],
        threshold: f32,
        (trusted, budget): (Option<Hit>, CheckBudget),
        report: &mut FaceCheck,
    ) -> Result<Option<Hit>> {
        let Ok(view) = self.align(frame, face) else {
            report.state = MatchState::TooSmall;
            return Ok(None);
        };
        let threshold = threshold.clamp(0.38, 0.95);
        if !threshold.is_finite() {
            return Ok(None);
        }
        if !view.usable() {
            report.state = MatchState::Lighting;
            let (Some(prior), Some(gain)) = (trusted, view.gain()) else {
                return Ok(None);
            };
            // Only a new match on unmodified pixels can refresh the direct
            // observation. The brightened crop still has to pass below.
            let adjustment = if budget != CheckBudget::Single {
                let Some(raw) = separated(&self.forward()?, profiles) else {
                    return Ok(None);
                };
                let Some(mode) = raw.dim_check(prior.id, threshold) else {
                    return Ok(None);
                };
                mode
            } else {
                Adjustment::Exposure
            };
            if !brighten(&mut self.aligned, gain) {
                return Ok(None);
            }
            report.adjustment = adjustment;
        } else {
            let normal = separated(&self.forward()?, profiles);
            if normal.is_some_and(|hit| hit.confidence >= threshold) {
                return Ok(normal);
            }
            // Never try a different view for two competing profiles, a new
            // face, a large mismatch or a different leading participant.
            let (Some(prior), Some(leader)) = (trusted, normal) else {
                return Ok(None);
            };
            if budget != CheckBudget::Full
                || leader.id != prior.id
                || leader.confidence < (threshold - 0.08).max(0.38)
                || view.inside * 20 < N * 19
                || !sharpen_motion(&mut self.aligned)
            {
                return Ok(None);
            }
            report.adjustment = Adjustment::Motion;
        }
        let fresh = identify(&self.forward()?, profiles, threshold.max(DEFAULT_THRESHOLD));
        Ok(fresh.filter(|f| trusted.is_some_and(|p| f.id == p.id)))
    }

    fn align(&mut self, frame: &Frame, face: &Detection) -> Result<Exposure> {
        ensure!(
            face.score >= 0.76 && face.rect.w >= 42. && face.rect.h >= 42.,
            "Move closer to the camera"
        );
        let [a, b, tx, ty] = transform(&face.landmarks)?;
        let (mut mean, mut square) = (0., 0.);
        let mut inside = 0;
        for y in 0..SIDE {
            for x in 0..SIDE {
                let u = tx + a * x as f32 - b * y as f32;
                let v = ty + b * x as f32 + a * y as f32;
                inside += usize::from(
                    u >= 0. && v >= 0. && u < frame.width as f32 && v < frame.height as f32,
                );
                let sample = frame.sample(u, v, 0.);
                let gray = sample[0] * 0.299 + sample[1] * 0.587 + sample[2] * 0.114;
                mean += gray;
                square += gray * gray;
                for (i, c) in sample.into_iter().enumerate() {
                    self.aligned[i * N + y * SIDE + x] = c;
                }
            }
        }
        mean /= N as f32;
        Ok(Exposure {
            mean,
            variance: square / N as f32 - mean * mean,
            inside,
        })
    }

    fn forward(&mut self) -> Result<Embedding> {
        let data = &self.aligned[..];
        self.model.run(|session| {
            let x = TensorRef::from_array_view(([1usize, 3, SIDE, SIDE], data))?;
            let out = session.run(ort::inputs![x])?;
            Embedding::from_values(out[0].try_extract_tensor::<f32>()?.1.to_vec())
        })
    }
}

pub fn consistent(samples: &[Embedding], sample: &Embedding) -> bool {
    samples.is_empty()
        || samples.iter().filter(|s| s.cosine(sample) >= 0.45).count() * 2 > samples.len()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn unit(i: usize) -> Embedding {
        let mut v = vec![0.; DIM];
        v[i] = 1.;
        Embedding::from_values(v).unwrap()
    }
    fn profile(id: i64, i: usize) -> Profile {
        Profile {
            id,
            name: "Test".into(),
            enabled: true,
            samples: vec![unit(i); 4],
        }
    }
    #[test]
    fn rejects_missing_bad_and_ambiguous_faces() {
        assert_eq!(identify(&unit(0), &[profile(1, 1)], 0.52), None);
        assert_eq!(
            identify(&unit(0), &[profile(1, 0), profile(2, 0)], 0.52),
            None
        );
        let mut p = profile(1, 0);
        assert_eq!(
            identify(&unit(0), std::slice::from_ref(&p), 0.52)
                .unwrap()
                .id,
            1
        );
        p.enabled = false;
        assert!(identify(&unit(0), &[p], 0.52).is_none());
        assert!(Embedding::from_values(vec![0.; DIM]).is_err());
        assert!(!consistent(&[unit(0)], &unit(1)));
    }
    #[test]
    fn stable_match_required_and_expires() {
        let mut c = Consensus::default();
        let h = Some(Hit {
            id: 1,
            confidence: 0.75,
        });
        assert!(c.observe(100, h).is_none());
        assert_eq!(c.observe(510, h), h);
        assert_eq!(c.current(1800), None);
        assert!(c.observe(2000, None).is_none());
    }
    fn hit(id: ProfileId) -> Option<Hit> {
        Some(Hit {
            id,
            confidence: 0.79,
        })
    }

    #[test]
    fn fast_confirmation_still_needs_two_fresh_matches() {
        let mut c = Consensus::default();
        assert!(c.due(0));
        assert_eq!(c.observe(0, hit(1)), None);
        assert!(!c.due(119));
        assert!(c.fast_check(120));
        assert_eq!(c.observe(120, hit(1)), hit(1));
        assert!(!c.due(569));
        assert!(c.due(570) && !c.fast_check(570));
        assert_eq!(c.observe(570, None), None);
        assert!(c.current(571).is_none());
        assert!(c.fast_check(690));
        assert_eq!(c.observe(690, hit(1)), None);
        assert_eq!(c.observe(810, hit(1)), hit(1));
        assert_eq!(c.observe(1260, hit(2)), None);
        assert!(c.current(1261).is_none());
        assert_eq!(c.observe(1380, hit(2)), hit(2));
        // Repeated or out-of-order observations cannot confirm a name.
        assert_eq!(c.observe(1380, hit(2)), None);
        assert_eq!(c.observe(1300, hit(2)), None);
        assert_eq!(c.observe(1310, hit(2)), None);
        assert_eq!(c.observe(2700, hit(2)), None);
    }

    #[test]
    fn retry_burst_ends_when_the_face_stays_unmatched() {
        let mut c = Consensus::default();
        c.observe(0, hit(1));
        c.observe(120, hit(1));
        for at in (570..=1530).step_by(120) {
            assert!(c.due(at));
            assert_eq!(c.observe(at, None), None);
        }
        assert!(!c.due(1650));
        assert!(c.due(1980));
        assert!(!c.fast_check(1980));
    }

    #[test]
    fn processed_checks_cannot_start_transfer_or_extend_a_name_indefinitely() {
        for kind in [Adjustment::Exposure, Adjustment::Motion] {
            let mut c = Consensus::default();
            assert!(c.observe_check(0, hit(1), kind).is_none());
            assert!(c.observe_check(150, hit(1), kind).is_none());
            assert!(c.observe(300, hit(1)).is_none());
            assert_eq!(c.observe(450, hit(1)), hit(1));
            assert_eq!(c.observe_check(900, hit(1), kind), hit(1));
            assert_eq!(c.observe_check(1050, hit(1), kind), hit(1));
            assert_eq!(c.observe_check(1550, hit(1), kind), hit(1));
            assert_eq!(c.current(1651), None);
            assert_eq!(c.observe_check(1700, hit(1), kind), None);
            assert!(c.observe(1850, hit(1)).is_none());
            assert_eq!(c.observe(2000, hit(1)), hit(1));
            assert!(c.observe_check(2500, hit(2), kind).is_none());
            assert!(c.observe(2650, hit(2)).is_none());
            assert_eq!(c.observe(2800, hit(2)), hit(2));
            assert!(c.observe_check(3250, None, kind).is_none());
        }
    }

    #[test]
    fn dim_recheck_preserves_the_threshold_and_rejects_a_different_leader() {
        let raw = Hit {
            id: 1,
            confidence: 0.63,
        };
        assert_eq!(raw.dim_check(1, 0.63), Some(Adjustment::VerifiedExposure));
        assert_eq!(raw.dim_check(1, 0.64), Some(Adjustment::Exposure));
        assert_eq!(raw.dim_check(2, 0.52), None);
        let weak = Hit {
            confidence: 0.51,
            ..raw
        };
        assert_eq!(weak.dim_check(1, 0.4), Some(Adjustment::Exposure));
        let p = profile(1, 0);
        let q = profile(2, 0);
        assert!(separated(&unit(0), &[p, q]).is_none());
    }

    #[test]
    fn dim_recheck_needs_a_prior_name_and_cannot_pass_it_to_another_face() {
        let mut c = Consensus::default();
        let kind = Adjustment::VerifiedExposure;
        assert!(c.observe_check(0, hit(1), kind).is_none());
        assert!(c.observe_check(150, hit(1), kind).is_none());
        assert!(c.observe(300, hit(1)).is_none());
        assert_eq!(c.observe(450, hit(1)), hit(1));
        for at in (900..=4500).step_by(450) {
            assert!(c.due(at));
            assert_eq!(c.observe_check(at, hit(1), kind), hit(1));
            assert!(!c.due(at + RECHECK_MS));
        }
        assert_eq!(c.observe_check(4950, hit(2), kind), None);
        assert!(c.current(4950).is_none());
        assert!(c.observe(5100, hit(2)).is_none());
        assert_eq!(c.observe(5250, hit(2)), hit(2));
        // A failed second pass withdraws the name even with recent evidence.
        assert_eq!(c.observe_check(5700, None, kind), None);
        assert!(c.current(5700).is_none());
        assert!(c.observe(6000, hit(2)).is_none());
        assert_eq!(c.observe(6150, hit(2)), hit(2));
        assert!(c.observe_check(7351, hit(2), kind).is_none());
    }

    #[test]
    fn an_adjusted_result_alone_cannot_extend_a_two_pass_confirmation() {
        let mut c = Consensus::default();
        assert!(c.observe(0, hit(1)).is_none());
        assert_eq!(c.observe(120, hit(1)), hit(1));
        assert_eq!(
            c.observe_check(600, hit(1), Adjustment::VerifiedExposure),
            hit(1)
        );
        assert_eq!(c.observe_check(1050, hit(1), Adjustment::Exposure), hit(1));
        assert!(c.due(1170));
        assert_eq!(c.observe_check(1770, hit(1), Adjustment::Exposure), hit(1));
        assert!(c.current(1801).is_none());
    }

    #[test]
    fn one_face_can_renew_in_dim_light_during_deferred_transcription_work() {
        assert_eq!(CheckBudget::for_scene(0, true), CheckBudget::Single);
        assert_eq!(CheckBudget::for_scene(1, false), CheckBudget::Full);
        assert_eq!(CheckBudget::for_scene(1, true), CheckBudget::Light);
        for n in 2..6 {
            for pressure in [true, false] {
                assert_eq!(CheckBudget::for_scene(n, pressure), CheckBudget::Single);
            }
        }
        let mut c = Consensus::default();
        c.observe(0, hit(1));
        c.observe(120, hit(1));
        let check = |c: &mut Consensus, at, adjustment| {
            assert!(c.due(at));
            let report = FaceCheck {
                adjustment,
                ..FaceCheck::default()
            };
            c.finish_check(at, hit(1), report, CheckBudget::Light).state
        };
        // One 2.5 s deferral exceeds the 1.2 s maximum age of direct evidence.
        for at in (620..=3120).step_by(500) {
            assert_eq!(
                check(&mut c, at, Adjustment::VerifiedExposure),
                MatchState::Matched
            );
            assert!(!c.due(at + CHECK_MS - 1));
        }
        for at in [3620, 4120] {
            assert_eq!(check(&mut c, at, Adjustment::Exposure), MatchState::Matched);
            assert!(!c.due(at + CHECK_MS - 1));
        }
        assert!(c.current(4321).is_none());
    }

    #[test]
    fn only_a_dim_full_crop_with_contrast_can_be_adjusted() {
        let view = Exposure {
            mean: 20.,
            variance: 36.,
            inside: N,
        };
        assert_eq!(view.gain(), Some(3.));
        assert!(Exposure { mean: 8., ..view }.gain().is_none());
        assert!(
            Exposure {
                variance: 4.,
                ..view
            }
            .gain()
            .is_none()
        );
        assert!(
            Exposure {
                inside: N / 2,
                ..view
            }
            .gain()
            .is_none()
        );
        assert!(Exposure { mean: 150., ..view }.gain().is_none());
        assert!(
            Exposure {
                mean: 40.,
                variance: 144.,
                ..view
            }
            .gain()
            .is_none()
        );
        let mut pixels = vec![22.; N * 3];
        assert!(!brighten(&mut pixels, 3.));
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = if i % 2 == 0 { 14. } else { 26. };
        }
        assert!(brighten(&mut pixels, 3.));
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = if i % 2 == 0 { 12. } else { 100. };
        }
        assert!(!brighten(&mut pixels, 3.));
    }

    #[test]
    fn motion_check_skips_flat_or_isotropic_crops_and_bounds_both_axes() {
        let mut pixels = vec![55.; N * 3];
        assert!(!sharpen_motion(&mut pixels));
        for vertical in [true, false] {
            for (i, p) in pixels.iter_mut().enumerate() {
                let x = i % SIDE;
                let y = (i / SIDE) % SIDE;
                let (u, v) = if vertical { (x, y) } else { (y, x) };
                *p = if u % 7 < 3 { 158. } else { 32. } + if v % 12 < 5 { 40. } else { 0. };
            }
            let saved = pixels.clone();
            assert!(sharpen_motion(&mut pixels));
            assert!(pixels.iter().all(|v| (0.0..=255.0).contains(v)));
            assert_ne!(saved, pixels);
        }
    }

    #[test]
    fn fits_rotation_and_translation() {
        let mapped = CANONICAL.map(|[x, y]| [2. * x - y + 10., x + 2. * y + 5.]);
        let t = transform(&mapped).unwrap();
        for (x, y) in t.iter().zip([2., 1., 10., 5.]) {
            assert!((*x - y).abs() < 0.001);
        }
    }
}
