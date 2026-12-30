use audio_capture::{FRAME_MS, Frame, N};
use common::{Ms, Quality, Word, samples_ms};
use std::collections::VecDeque;

pub struct Window {
    pub start: Ms,
    pub data: Vec<f32>,
    pub finalised: bool,
}
impl Window {
    pub fn end(&self) -> Ms {
        self.start + samples_ms(self.data.len())
    }
}

/// Time bounds are integral 16 ms frames. Partial results replace one another.
pub struct Windowing {
    max: usize,
    initial_max: usize,
    first: bool,
    cadence: usize,
    silence: usize,
    frames: VecDeque<Frame>,
    voiced: usize,
    quiet: usize,
    active: bool,
    since_partial: usize,
}
const PREROLL: usize = 16;
const OVERLAP: usize = 48;
impl Windowing {
    pub fn new(quality: Quality) -> Self {
        let (max, cadence, silence) = match quality {
            Quality::Fast => (244, 48, 20),
            Quality::Balanced => (384, 68, 31),
            Quality::Accurate => (640, 93, 43),
        };
        Self {
            max,
            initial_max: match quality {
                Quality::Fast => 150,
                Quality::Balanced => 196,
                Quality::Accurate => max,
            },
            first: true,
            cadence,
            silence,
            frames: VecDeque::with_capacity(max + 2),
            voiced: 0,
            quiet: 0,
            active: false,
            since_partial: 0,
        }
    }
    pub fn push(&mut self, frame: Frame, allow_partial: bool, mut emit: impl FnMut(Window)) {
        if self
            .frames
            .back()
            .is_some_and(|prev| prev.end().abs_diff(frame.at) > FRAME_MS * 2)
        {
            self.flush(&mut emit);
        }
        let is_voice = frame.voice >= 0.5 && frame.rms >= 0.0007;
        self.frames.push_back(frame);
        self.since_partial += 1;
        if is_voice {
            self.voiced += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        if !self.active {
            if self.quiet >= 5 {
                self.voiced = 0;
            }
            if self.voiced < 5 {
                while self.frames.len() > PREROLL {
                    self.frames.pop_front();
                }
                self.since_partial = 0;
                return;
            }
            self.active = true;
        }
        let paused = self.quiet >= self.silence;
        if paused
            || self.frames.len()
                >= if self.first {
                    self.initial_max
                } else {
                    self.max
                }
        {
            self.first = false;
            if self.voiced >= 7 {
                emit(self.snapshot(true));
            }
            self.reset(if paused { 0 } else { OVERLAP });
        } else if allow_partial && self.since_partial >= self.cadence && self.voiced >= 7 {
            self.since_partial = 0;
            emit(self.snapshot(false));
        }
    }
    pub fn flush(&mut self, mut emit: impl FnMut(Window)) {
        if self.active && self.voiced >= 7 {
            emit(self.snapshot(true));
        }
        self.reset(0);
    }
    fn snapshot(&self, finalised: bool) -> Window {
        let mut data = Vec::with_capacity(self.frames.len() * N);
        for f in &self.frames {
            data.extend_from_slice(&f.samples);
        }
        Window {
            start: self.frames[0].at,
            data,
            finalised,
        }
    }
    fn reset(&mut self, keep: usize) {
        self.frames.drain(..self.frames.len().saturating_sub(keep));
        self.active = keep > 0;
        self.quiet = 0;
        self.voiced = 0;
        self.since_partial = 0;
    }
}

#[derive(Default)]
pub struct Stitcher {
    tail: Vec<Word>,
    last_end: Ms,
}
impl Stitcher {
    /// Resolve text near an actual time overlap. Never remove a repeated word after a gap.
    pub fn merge(
        &mut self,
        start: Ms,
        end: Ms,
        mut fresh: Vec<Word>,
        finalised: bool,
    ) -> Vec<Word> {
        if start < self.last_end && !self.tail.is_empty() {
            let norm = |s: &str| {
                s.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
            };
            let cutoff = self.tail.last().map_or(0, |w| w.end);
            let mut skip = 0;
            for len in (1..=self.tail.len().min(fresh.len())).rev() {
                let old = &self.tail[self.tail.len() - len..];
                if old[0].start + 350 < start || fresh[len - 1].start > cutoff + 180 {
                    continue;
                }
                if old
                    .iter()
                    .zip(&fresh)
                    .all(|(a, b)| norm(&a.text) == norm(&b.text))
                {
                    skip = len;
                    break;
                }
            }
            fresh.drain(..skip);
            fresh.retain(|w| w.end > cutoff || w.start >= cutoff);
            for w in &mut fresh {
                w.start = w.start.max(cutoff);
            }
        }
        if finalised {
            self.tail = fresh.iter().rev().take(16).cloned().collect();
            self.tail.reverse();
            self.last_end = end;
        }
        fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn word(at: Ms, label: &str) -> Word {
        Word {
            start: at,
            end: at + 210,
            text: label.into(),
            probability: 0.9,
        }
    }
    #[test]
    fn overlap_keeps_intentional_repetition_and_partial_does_not_commit() {
        let mut stitch = Stitcher::default();
        stitch.merge(0, 2500, vec![word(1000, "jetzt"), word(2000, "Ja!")], true);
        let incoming = vec![word(1990, "ja"), word(2250, "ja")];
        assert_eq!(stitch.merge(1800, 3000, incoming.clone(), false).len(), 1);
        assert_eq!(stitch.merge(1800, 3000, incoming, true)[0].start, 2250);
        assert_eq!(
            stitch.merge(3200, 4000, vec![word(3300, "ja")], true).len(),
            1
        );
    }
    fn frame(i: Ms, voice: bool) -> Frame {
        Frame {
            at: i * FRAME_MS,
            voice: if voice { 0.95 } else { 0. },
            rms: 0.05,
            samples: [0.05; N],
        }
    }
    #[test]
    fn short_pause_finalizes_and_gap_flushes() {
        let mut w = Windowing::new(Quality::Balanced);
        let mut out = vec![];
        for i in 0..300 {
            w.push(frame(i, (30..155).contains(&i)), true, |x| out.push(x));
        }
        assert!(out.iter().any(|x| !x.finalised));
        assert_eq!(out.iter().filter(|x| x.finalised).count(), 1);
        assert!(out[0].start < 480);
        for i in 0..20 {
            w.push(frame(i + 510, true), false, |_| panic!());
        }
        w.push(frame(720, false), false, |x| out.push(x));
        assert!(out.last().unwrap().finalised);
        assert_eq!(out.last().unwrap().end(), 530 * 16);
    }
    #[test]
    fn long_speech_overlaps_and_silence_never_decodes() {
        let mut w = Windowing::new(Quality::Fast);
        let mut spans = vec![];
        for i in 0..800 {
            w.push(frame(i, i >= 200), false, |x| {
                spans.push((x.start, x.end()))
            });
        }
        w.flush(|x| spans.push((x.start, x.end())));
        assert_eq!(spans.len(), 4);
        assert_eq!(spans[0].1 - spans[1].0, OVERLAP as Ms * 16);
        assert!(spans[0].0 > 2500);
    }
}
