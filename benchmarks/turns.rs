//! Optional scoring for the minute-long, two-tile fixture in tests/fixtures.ps1.
//! Only counters leave this module, never transcript content or track IDs.
use anyhow::{Result, ensure};
use common::{Ms, Segment, TrackId};
use engine::{Monitor, Phase};
use serde::Serialize;
use std::collections::HashMap;

const PERIOD: Ms = 60_000;
// Match the transition guard bands in tests/scenes.rs.
fn stable(t: Ms) -> Option<usize> {
    match t % PERIOD {
        1_350..47_900 => Some(0),
        50_200..58_900 => Some(1),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Meeting {
    last_poll: Option<Ms>,
    // Bit 0 for the left tile, bit 1 for the right. A track observed on
    // both sides is unsafe to score as correct on either side.
    tracks: HashMap<TrackId, u8>,
    observations: usize,
    both_visible: usize,
}

#[derive(Debug, Default, Serialize)]
pub(super) struct Score {
    polls: usize,
    both_visible: usize,
    distinct_tracks: usize,
    crossed_tracks: usize,
    correct: [usize; 2],
    wrong_side: [usize; 2],
    crossed: [usize; 2],
    unseen: [usize; 2],
    withheld: [usize; 2],
    excluded: usize,
    minutes_with_words: [usize; 2],
    minutes_with_correct: [usize; 2],
}

impl Meeting {
    pub(super) fn observe(&mut self, s: &Monitor) {
        if s.phase != Phase::Recording || self.last_poll == Some(s.elapsed) {
            return;
        }
        self.last_poll = Some(s.elapsed);
        self.observations += 1;
        let mut visible = 0;
        for face in &s.faces {
            let bit = if face.rect.center()[0] < 320. { 1 } else { 2 };
            visible |= bit;
            *self.tracks.entry(face.track).or_default() |= bit;
        }
        self.both_visible += usize::from(visible == 3);
    }

    pub(super) fn score(&self, rows: &[Segment], repeats: u32) -> Result<Score> {
        let mut score = Score {
            polls: self.observations,
            both_visible: self.both_visible,
            distinct_tracks: self.tracks.len(),
            crossed_tracks: self.tracks.values().filter(|&&m| m == 3).count(),
            ..Default::default()
        };
        let mut seen = vec![[false; 2]; repeats as usize];
        let mut assigned = seen.clone();
        for row in rows {
            ensure!(row.speaker.profile.is_none(), "Unenrolled profile assigned");
            for word in &row.words {
                let t = word.start + (word.end - word.start) / 2;
                let minute = (t / PERIOD) as usize;
                ensure!(minute < seen.len(), "Word outside meeting");
                let Some(side) = stable(t) else {
                    score.excluded += 1;
                    continue;
                };
                seen[minute][side] = true;
                match row.speaker.track.map(|id| self.tracks.get(&id).copied()) {
                    None => score.withheld[side] += 1,
                    Some(None) => score.unseen[side] += 1,
                    Some(Some(3)) => score.crossed[side] += 1,
                    Some(Some(mask)) if mask == 1 << side => {
                        score.correct[side] += 1;
                        assigned[minute][side] = true;
                    }
                    Some(Some(_)) => score.wrong_side[side] += 1,
                }
            }
        }
        for side in 0..2 {
            score.minutes_with_words[side] = seen.iter().filter(|v| v[side]).count();
            score.minutes_with_correct[side] = assigned.iter().filter(|v| v[side]).count();
        }
        Ok(score)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::{Speaker, Word};
    #[test]
    fn stable_intervals_repeat_across_both_turn_boundaries() {
        for minute in [0, 1, 119] {
            let base = minute * PERIOD;
            assert_eq!(stable(base + 1_349), None);
            assert_eq!(stable(base + 1_350), Some(0));
            assert_eq!(stable(base + 47_899), Some(0));
            assert_eq!(stable(base + 47_900), None);
            assert_eq!(stable(base + 50_199), None);
            assert_eq!(stable(base + 50_200), Some(1));
            assert_eq!(stable(base + 58_899), Some(1));
            assert_eq!(stable(base + 58_900), None);
        }
    }

    fn row(track: Option<TrackId>, t: Ms) -> Segment {
        Segment {
            speaker: Speaker {
                track,
                ..Default::default()
            },
            words: vec![Word {
                start: t - 10,
                end: t + 10,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn every_stable_word_has_one_outcome_and_repeated_words_count_once_per_minute() -> Result<()> {
        let meeting = Meeting {
            tracks: HashMap::from([(1, 1), (2, 2), (3, 3)]),
            ..Default::default()
        };
        let score = meeting.score(
            &[
                row(Some(1), 2_000),
                row(Some(1), 2_500),
                row(Some(2), 3_000),
                row(None, 4_000),
                row(Some(3), 54_000),
                row(Some(4), 55_000),
                row(Some(2), 59_000),
                row(Some(2), 115_000),
            ],
            2,
        )?;
        assert_eq!(score.correct, [2, 1]);
        assert_eq!(score.wrong_side, [1, 0]);
        assert_eq!(score.crossed, [0, 1]);
        assert_eq!(score.unseen, [0, 1]);
        assert_eq!(score.withheld, [1, 0]);
        assert_eq!(score.excluded, 1);
        assert_eq!(score.minutes_with_words, [1, 2]);
        assert_eq!(score.minutes_with_correct, [1, 1]);
        assert!(meeting.score(&[row(Some(1), 120_000)], 2).is_err());
        Ok(())
    }
}
