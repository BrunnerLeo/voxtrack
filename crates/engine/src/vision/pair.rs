//! Live co-activity needs repeated support for both visible mouths.
//! Timing can request an uncertainty warning. It never picks a winner.
use super::{Ms, TrackId};
use active_speaker::Synchrony;
use std::collections::VecDeque;

type Key = [(TrackId, Ms); 2];

#[derive(Default)]
pub(super) struct Pair {
    tracks: Option<Key>,
    samples: VecDeque<(Ms, [Synchrony; 2])>,
}

impl Pair {
    pub fn reset(&mut self) {
        self.samples.clear();
        self.tracks = None;
    }

    /// Tracks are ordered by visual ID. Reacquisition changes the second
    /// part of each key, even if a geometric tracker reuses the number.
    pub fn both_supported(&mut self, at: Ms, key: Key, samples: [Synchrony; 2]) -> bool {
        if self.tracks != Some(key)
            || self
                .samples
                .back()
                .is_some_and(|(t, _)| at <= *t || at - *t > 450)
        {
            self.reset();
        }
        self.tracks = Some(key);
        self.samples.retain(|(t, _)| at - *t <= 850);
        self.samples.push_back((at, samples));
        if self.samples.len() < 3 || at - self.samples[0].0 < 400 {
            return false;
        }
        let count = self.samples.len() as f32;
        let mut means = [Synchrony::default(); 2];
        for (_, values) in &self.samples {
            for (acc, v) in means.iter_mut().zip(values) {
                acc.correlation += v.correlation / count;
                acc.residual += v.residual / count;
            }
        }
        // Both must have positive synchrony, also after allowing for the
        // similarity of adjacent frames regardless of their alignment.
        means
            .iter()
            .all(|v| v.correlation >= 0.25 && v.residual >= 0.04)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: Key = [(1, 0), (2, 0)];
    const MATCH: Synchrony = Synchrony {
        correlation: 0.47,
        residual: 0.18,
    };
    const OTHER: Synchrony = Synchrony {
        correlation: 0.40,
        residual: -0.01,
    };

    #[test]
    fn requires_same_pair_duration_and_agreement() {
        let mut pair = Pair::default();
        let data = [MATCH; 2];
        assert!(!pair.both_supported(0, KEY, data));
        assert!(!pair.both_supported(100, KEY, data));
        assert!(!pair.both_supported(200, KEY, data));
        assert!(pair.both_supported(400, KEY, data));
        let new = [(1, 0), (2, 650)];
        assert!(!pair.both_supported(700, new, data));
        assert!(!pair.both_supported(900, new, data));
        assert!(pair.both_supported(1100, new, data));
        assert!(!pair.both_supported(1600, new, data));
        assert!(!pair.both_supported(1800, new, data));
        assert!(pair.both_supported(2000, new, data));
        pair.reset();
        assert!(!pair.both_supported(2200, new, data));
    }

    #[test]
    fn unrelated_motion_rejects_double_highlights_in_either_order() {
        for data in [[OTHER; 2], [MATCH, OTHER], [OTHER, MATCH]] {
            let mut pair = Pair::default();
            for i in 0..24 {
                assert!(!pair.both_supported(200 * i, KEY, data));
            }
        }
    }
}
