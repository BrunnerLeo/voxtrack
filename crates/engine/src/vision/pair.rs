//! Live co-activity needs repeated support for both visible mouths.
//! Timing can request an uncertainty warning. It never picks a winner.
use super::{Ms, TrackId};
use active_speaker::Synchrony;
use std::collections::VecDeque;
use synchronization::{MARGIN, SPEAKING, UNCERTAIN};

type Key = [(TrackId, Ms); 2];

/// Evidence that can suppress a highlight. Neither field can promote a face.
#[derive(Clone, Copy, Default)]
pub(super) struct Support {
    pub(super) both: bool,
    pub(super) switching: bool,
}

const HISTORY: Ms = 850;

#[derive(Default)]
pub(super) struct Pair {
    tracks: Option<Key>,
    samples: VecDeque<(Ms, [Synchrony; 2])>,
    leader: Option<(usize, Ms)>,
    pending: bool,
    dual: bool,
}

impl Pair {
    pub fn reset(&mut self) {
        self.samples.clear();
        self.tracks = None;
        self.leader = None;
        self.pending = false;
        self.dual = false;
    }

    pub(super) fn observe(
        &mut self,
        at: Ms,
        key: Key,
        samples: [Synchrony; 2],
        scores: [f32; 2],
        context: [f32; 2],
    ) -> Support {
        // Update timing first so the same continuity checks protect both histories.
        let aligned = self.both_supported(at, key, samples);
        let dual = scores.iter().all(|p| *p >= SPEAKING);
        let previous_dual = std::mem::replace(&mut self.dual, dual);
        let both = aligned && dual && previous_dual;

        // Silence or two high scores end the previous solo lead, even if
        // synchrony cannot establish overlap. A low-confidence frame does not.
        if dual
            || scores.iter().all(|p| *p < UNCERTAIN)
            || self.leader.is_some_and(|(_, seen)| at - seen > HISTORY)
        {
            self.leader = None;
        }

        let [a, b] = scores;
        let mut switching = false;
        if a.max(b) >= SPEAKING && (a - b).abs() >= MARGIN {
            let winner = usize::from(b > a);
            let other = 1 - winner;
            // Immediately after both scored high, a short dip can make a
            // still-plausible rival disappear. Check 400 ms before going solo.
            let close = previous_dual
                && scores[other] >= UNCERTAIN
                && context[other] >= UNCERTAIN
                && context[winner] - context[other] < MARGIN;
            // With two tracks a second consecutive lead for the other track
            // confirms a switch. Never keep highlighting the earlier speaker.
            switching = close || (!self.pending && self.leader.is_some_and(|(id, _)| id != winner));
            if !switching {
                self.leader = Some((winner, at));
            }
        }
        self.pending = switching;
        Support { both, switching }
    }

    /// Tracks are ordered by visual ID. Reacquisition changes the second
    /// part of each key, even if a geometric tracker reuses the number.
    fn both_supported(&mut self, at: Ms, key: Key, samples: [Synchrony; 2]) -> bool {
        if self.tracks != Some(key)
            || self
                .samples
                .back()
                .is_some_and(|(t, _)| at <= *t || at - *t > 450)
        {
            self.reset();
        }
        self.tracks = Some(key);
        self.samples.retain(|(t, _)| at - *t <= HISTORY);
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
    fn a_brief_reversal_cannot_switch_the_highlight() {
        let mut pair = Pair::default();
        let mut check = |at, scores| pair.observe(at, KEY, [MATCH; 2], scores, scores).switching;
        for (i, (scores, expected)) in [
            ([0.96, 0.21], false),
            ([0.56, 0.61], false),
            ([0.22, 0.92], true),
            ([0.91, 0.21], false),
            ([0.11, 0.91], true),
            ([0.44, 0.69], false),
            ([0.21, 0.94], true),
            ([0.08, 0.91], false),
            ([0.93, 0.15], true),
            ([0.93, 0.15], false),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(check(i as Ms * 100, scores), expected);
        }
    }

    #[test]
    fn new_turns_and_new_tracks_do_not_inherit_the_previous_leader() {
        let a = [0.91, 0.17];
        let b = [0.12, 0.94];
        let mut pair = Pair::default();
        let mut check =
            |at, key, scores| pair.observe(at, key, [MATCH; 2], scores, scores).switching;
        assert!(!check(0, KEY, a));
        assert!(!check(200, KEY, [0.15, 0.18]));
        assert!(!check(400, KEY, b));
        assert!(!check(600, KEY, [0.55; 2]));
        assert!(!check(1000, KEY, [0.55; 2]));
        assert!(!check(1300, KEY, a));
        assert!(!check(1800, KEY, b));
        assert!(!check(2000, [(1, 0), (2, 1950)], a));
        assert!(!check(1990, [(1, 0), (2, 1950)], b));
        assert!(!check(2100, [(1, 0), (2, 1950)], [0.92; 2]));
        assert!(!check(2300, [(1, 0), (2, 1950)], a));
    }

    #[test]
    fn coactivity_needs_consecutive_high_windows_and_timing_support() {
        let mut pair = Pair::default();
        let a = [0.89, 0.1];
        let both = [0.91; 2];
        for (i, scores) in [a, a, both, both, a, both, both].into_iter().enumerate() {
            let decision = pair.observe(i as Ms * 200, KEY, [MATCH; 2], scores, scores);
            assert_eq!(decision.both, matches!(i, 3 | 6));
            assert!(!decision.switching);
        }
        pair.reset();
        for i in 0..10 {
            assert!(!pair.observe(i * 200, KEY, [MATCH, OTHER], both, both).both);
        }
    }

    #[test]
    fn leaving_coactivity_checks_the_longer_margin_in_both_directions() {
        for reverse in [false, true] {
            let mut pair = Pair::default();
            let flip = |[a, b]: [f32; 2]| if reverse { [b, a] } else { [a, b] };
            let mut check = |at, scores, context| {
                pair.observe(at, KEY, [MATCH; 2], flip(scores), flip(context))
                    .switching
            };
            let dual = [0.93, 0.88];
            let solo = [0.81, 0.44];
            let close = [0.86, 0.65];
            assert!(!check(0, dual, dual));
            assert!(check(200, solo, close));
            assert!(!check(400, solo, close));
            assert!(!check(600, dual, dual));
            assert!(!check(800, solo, [0.88, 0.46]));
            assert!(!check(1000, dual, dual));
            assert!(!check(1200, [0.88, 0.21], close));
        }
    }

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
