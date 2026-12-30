//! YuNet detection and motion-aware association in source pixel coordinates.
mod yunet;
use common::{Ms, TrackId};
pub use yunet::Detector;

#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub fn center(self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }
    pub fn iou(self, b: Self) -> f32 {
        let w = ((self.x + self.w).min(b.x + b.w) - self.x.max(b.x)).max(0.);
        let h = ((self.y + self.h).min(b.y + b.h) - self.y.max(b.y)).max(0.);
        let area = w * h;
        area / (self.w * self.h + b.w * b.h - area).max(0.001)
    }
    pub fn blend(self, b: Self, t: f32) -> Self {
        let f = |x: f32, y: f32| x + t * (y - x);
        Self {
            x: f(self.x, b.x),
            y: f(self.y, b.y),
            w: f(self.w, b.w),
            h: f(self.h, b.h),
        }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Detection {
    pub rect: Rect,
    pub landmarks: [[f32; 2]; 5],
    pub score: f32,
}
#[derive(Debug, Clone)]
pub struct Track {
    pub id: TrackId,
    pub face: Detection,
    pub at: Ms,
    pub since: Ms,
    pub ambiguous: bool,
    pub reacquired: bool,
    velocity: [f32; 2],
}
impl Track {
    pub fn predict(&self, at: Ms) -> Rect {
        let mut r = self.face.rect;
        let dt = at.saturating_sub(self.at).min(180) as f32;
        r.x += self.velocity[0] * dt;
        r.y += self.velocity[1] * dt;
        r
    }
    fn affinity(&self, d: &Detection, at: Ms) -> f32 {
        let r = self.predict(at);
        let b = d.rect;
        let ratio = (r.w * r.h).min(b.w * b.h) / (r.w * r.h).max(b.w * b.h).max(1.);
        let (p, q) = (r.center(), b.center());
        let delta = (p[0] - q[0]).hypot(p[1] - q[1]) / r.w.max(r.h).max(1.);
        if ratio < 0.35 || delta > 0.95 {
            return 0.;
        }
        let age = at.saturating_sub(self.at) as f32;
        0.62 * r.iou(b) + 0.27 * (1. - delta) + 0.11 * ratio - 0.1 * (age / 1400.).min(1.)
    }
}

#[derive(Default)]
pub struct Tracker {
    next: TrackId,
    last_update: Option<Ms>,
    tracks: Vec<Track>,
}
impl Tracker {
    pub fn update(&mut self, at: Ms, detections: &[Detection]) -> Vec<Track> {
        let previous = self.last_update.replace(at);
        self.tracks.retain(|t| at.saturating_sub(t.at) <= 1400);
        let overlaps = |j: usize| {
            detections
                .iter()
                .enumerate()
                .any(|(k, f)| k != j && f.rect.iou(detections[j].rect) > 0.26)
        };
        let mut candidates = Vec::new();
        for (i, t) in self.tracks.iter().enumerate() {
            for (j, d) in detections.iter().enumerate() {
                let score = t.affinity(d, at);
                if score > 0.21 {
                    candidates.push((score, i, j));
                }
            }
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut used = vec![false; self.tracks.len()];
        let mut assigned = vec![false; detections.len()];
        let mut visible = Vec::new();
        for &(cost, i, j) in &candidates {
            if used[i] || assigned[j] {
                continue;
            }
            let competing = candidates.iter().any(|&(s, ii, jj)| {
                ((ii == i && jj != j) || (jj == j && ii != i)) && (s - cost).abs() < 0.12
            });
            used[i] = true;
            assigned[j] = true;
            let t = &mut self.tracks[i];
            let det = &detections[j];
            let elapsed = at.saturating_sub(t.at);
            let old = t.face.rect.center();
            let new = det.rect.center();
            t.ambiguous = competing || overlaps(j);
            // Preserve a geometric ID across short gaps, but restart identity and
            // enrollment after even one missed detection or an ambiguous crossing.
            t.reacquired = elapsed > 280 || previous != Some(t.at);
            if t.reacquired || t.ambiguous {
                t.velocity = [0.; 2];
                t.since = at;
            } else {
                for axis in 0..2 {
                    let speed = (new[axis] - old[axis]) / elapsed.max(1) as f32;
                    t.velocity[axis] = 0.5 * t.velocity[axis] + 0.5 * speed;
                }
            }
            let prior = t.face.rect;
            t.face = det.clone();
            if !t.reacquired && !t.ambiguous {
                t.face.rect = prior.blend(det.rect, 0.72);
            }
            t.at = at;
            visible.push(t.clone());
        }
        for (i, d) in detections.iter().enumerate() {
            if assigned[i] {
                continue;
            }
            self.next += 1;
            let track = Track {
                id: self.next,
                face: d.clone(),
                since: at,
                at,
                velocity: [0.; 2],
                ambiguous: overlaps(i),
                reacquired: false,
            };
            visible.push(track.clone());
            self.tracks.push(track);
        }
        visible.sort_by_key(|t| t.id);
        visible
    }
    /// Crops for intermediate 25 Hz AV samples may be predicted for at most 180 ms.
    pub fn projected(visible: &[Track], at: Ms) -> Vec<Track> {
        visible
            .iter()
            .filter(|t| at.saturating_sub(t.at) <= 180)
            .cloned()
            .map(|mut t| {
                t.face.rect = t.predict(at);
                t.reacquired = false;
                t
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn det(x: f32) -> Detection {
        Detection {
            rect: Rect {
                x,
                y: 10.,
                w: 60.,
                h: 70.,
            },
            score: 0.95,
            ..Default::default()
        }
    }
    #[test]
    fn ids_survive_reordering_and_short_occlusion() {
        let mut t = Tracker::default();
        t.update(0, &[det(20.), det(220.)]);
        let both = t.update(100, &[det(215.), det(26.)]);
        assert_eq!(both[0].id, 1);
        assert!(both[0].face.rect.x < 40.);
        assert_eq!(t.update(220, &[det(220.)])[0].id, 2);
        let returned = t.update(750, &[det(31.), det(225.)]);
        assert!(returned[0].reacquired);
        assert_eq!(returned[0].id, 1);
        assert!(t.update(800, &[]).is_empty());
        assert_eq!(t.update(2800, &[det(30.)])[0].id, 3);
    }
    #[test]
    fn new_overlaps_and_brief_misses_require_new_identity_evidence() {
        let mut t = Tracker::default();
        assert!(
            t.update(0, &[det(20.), det(30.)])
                .iter()
                .all(|t| t.ambiguous)
        );
        let mut t = Tracker::default();
        let initial = t.update(0, &[det(20.)])[0].clone();
        assert!(t.update(80, &[]).is_empty());
        let next = t.update(160, &[det(21.)])[0].clone();
        assert_eq!(next.id, initial.id);
        assert!(next.reacquired && next.since == 160);
        assert!(!t.update(240, &[det(21.)])[0].reacquired);
    }
    #[test]
    fn crossing_raises_ambiguity_and_prediction_expires() {
        let mut t = Tracker::default();
        t.update(0, &[det(20.), det(90.)]);
        let overlap = t.update(100, &[det(40.), det(65.)]);
        assert!(overlap.iter().all(|t| t.ambiguous));
        assert!(Tracker::projected(&overlap, 350).is_empty());
    }
}
