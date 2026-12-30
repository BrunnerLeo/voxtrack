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

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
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

#[derive(Clone, Serialize, Deserialize)]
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

/// Average the two nearest enrolled samples. Require both a threshold and separation.
pub fn identify(probe: &Embedding, profiles: &[Profile], threshold: f32) -> Option<Hit> {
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
    best.filter(|h| h.confidence >= threshold.clamp(0.38, 0.95) && h.confidence - second >= MARGIN)
}

#[derive(Default)]
pub struct Consensus {
    pending: Option<Hit>,
    confirmed: Option<Hit>,
    last: Ms,
}
impl Consensus {
    pub fn observe(&mut self, at: Ms, hit: Option<Hit>) -> Option<Hit> {
        self.confirmed = hit.filter(|h| {
            self.pending.is_some_and(|p| p.id == h.id) && at.saturating_sub(self.last) <= 1500
        });
        self.pending = hit;
        self.last = at;
        self.confirmed
    }
    pub fn current(&self, at: Ms) -> Option<Hit> {
        self.confirmed
            .filter(|_| at.saturating_sub(self.last) <= 1200)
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
        ensure!(
            face.score >= 0.76 && face.rect.w >= 42. && face.rect.h >= 42.,
            "Move closer to the camera"
        );
        let [a, b, tx, ty] = transform(&face.landmarks)?;
        let (mut mean, mut square) = (0., 0.);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let u = tx + a * x as f32 - b * y as f32;
                let v = ty + b * x as f32 + a * y as f32;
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
        if !(24.0..236.0).contains(&mean) || square / N as f32 - mean * mean <= 100. {
            self.aligned.as_mut_slice().zeroize();
            anyhow::bail!("Face needs better lighting or contrast");
        }
        let data = &self.aligned[..];
        let result = self.model.run(|session| {
            let x = TensorRef::from_array_view(([1usize, 3, SIDE, SIDE], data))?;
            let out = session.run(ort::inputs![x])?;
            Embedding::from_values(out[0].try_extract_tensor::<f32>()?.1.to_vec())
        });
        self.aligned.as_mut_slice().zeroize();
        result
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
    #[test]
    fn fits_rotation_and_translation() {
        let mapped = CANONICAL.map(|[x, y]| [2. * x - y + 10., x + 2. * y + 5.]);
        let t = transform(&mapped).unwrap();
        for (x, y) in t.iter().zip([2., 1., 10., 5.]) {
            assert!((*x - y).abs() < 0.001);
        }
    }
}
