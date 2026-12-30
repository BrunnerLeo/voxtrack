use audio_capture::{FRAME_MS, Frame, N};
use common::{Ms, Quality, RATE, Word, samples_ms};
use std::collections::VecDeque;

pub struct Window {
    pub start: Ms,
    pub data: Vec<f32>,
    pub finalised: bool,
    /// True for a hard boundary with speech continuing into the next window.
    pub continues: bool,
}
impl Window {
    pub fn end(&self) -> Ms {
        self.start + samples_ms(self.data.len())
    }
    /// Catch up with pending finals without decoding the same audio twice.
    /// Require identical overlapping samples, no gap and a bounded total span.
    /// Never bridge a pause, release marker or missing window.
    pub fn extend_continuation(&mut self, next: &Self) -> bool {
        if !self.finalised
            || !self.continues
            || !next.finalised
            || next.release()
            || next.start < self.start
            || next.start >= self.end()
            || next.end() <= self.end()
            || next.end() - self.start > 24_000
        {
            return false;
        }
        let overlap = (self.end() - next.start) as usize * (RATE / 1000);
        if overlap == 0
            || overlap > self.data.len()
            || overlap >= next.data.len()
            || self.data[self.data.len() - overlap..] != next.data[..overlap]
        {
            return false;
        }
        self.data.extend_from_slice(&next.data[overlap..]);
        self.continues = next.continues;
        true
    }
    /// A pause immediately following a hard cut can leave no additional
    /// speech to decode. Release any tentative edge words without inference.
    pub fn release(&self) -> bool {
        self.data.is_empty()
    }
}

/// All bounds use integral 16 ms frames. Keep acoustic context when a speaker
/// runs through a deadline, never across a device gap or detected turn end.
pub struct Windowing {
    max: usize,
    initial_max: usize,
    overlap: usize,
    continuation: bool,
    cadence: usize,
    silence: usize,
    frames: VecDeque<Frame>,
    voiced: usize,
    quiet: usize,
    active: bool,
    since_partial: usize,
}
const PREROLL: usize = 16;
impl Windowing {
    pub fn new(quality: Quality) -> Self {
        let (initial_max, max, overlap, cadence, silence) = match quality {
            Quality::Fast => (145, 307, 145, 55, 23),
            Quality::Balanced => (182, 422, 182, 68, 31),
            Quality::Accurate => (640, 800, 200, 93, 43),
        };
        Self {
            max,
            initial_max,
            overlap,
            continuation: false,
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
        let is_voice = frame.speech_probability() >= 0.5;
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
        // Restart the short initial deadline after *every* pause. Only a
        // continuous utterance needs the longer limit and acoustic overlap.
        let deadline = if self.continuation {
            self.max
        } else {
            self.initial_max
        };
        if self.quiet >= self.silence {
            self.flush(emit);
        } else if self.frames.len() >= deadline {
            if self.voiced >= 7 {
                let continues = self.quiet < 10;
                emit(self.snapshot(true, continues));
                self.reset(if continues { self.overlap } else { 0 });
            } else {
                self.flush(emit);
            }
        } else if allow_partial && self.since_partial >= self.cadence && self.voiced >= 7 {
            self.since_partial = 0;
            emit(self.snapshot(false, false));
        }
    }
    pub fn flush(&mut self, mut emit: impl FnMut(Window)) {
        if self.active && self.voiced >= 7 {
            emit(self.snapshot(true, false));
        } else if self.continuation {
            emit(Window {
                start: self.frames.back().map_or(0, Frame::end),
                data: Vec::new(),
                finalised: true,
                continues: false,
            });
        }
        self.reset(0);
    }
    fn snapshot(&self, finalised: bool, continues: bool) -> Window {
        let mut data = Vec::with_capacity(self.frames.len() * N);
        for f in &self.frames {
            data.extend_from_slice(&f.samples);
        }
        Window {
            start: self.frames[0].at,
            data,
            finalised,
            continues,
        }
    }
    fn reset(&mut self, keep: usize) {
        self.frames.drain(..self.frames.len().saturating_sub(keep));
        self.active = keep > 0;
        self.continuation = keep > 0;
        self.quiet = 0;
        self.voiced = 0;
        self.since_partial = 0;
    }
}

/// Repair rounded token boundaries at the end of the available audio, including
/// tokens clipped by Whisper's short-utterance padding. Preserve word order.
pub(super) fn fit_times(words: &mut Vec<Word>, floor: Ms, end: Ms) {
    let duration = end.saturating_sub(floor);
    words.truncate(duration as usize);
    let minimum = (duration / words.len().max(1) as Ms).clamp(1, 10);
    let mut ceiling = end;
    for (i, w) in words.iter_mut().enumerate().rev() {
        let earliest = floor + i as Ms * minimum;
        w.end = w.end.clamp(earliest + minimum, ceiling);
        w.start = w.start.clamp(earliest, w.end - minimum);
        ceiling = w.start;
    }
}

#[derive(Default)]
pub struct Stitcher {
    tail: Vec<Word>,
    pending: Vec<Word>,
    last_end: Ms,
}

fn normalize(word: &Word) -> String {
    word.text
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}
fn midpoint(word: &Word) -> Ms {
    word.start + word.end.saturating_sub(word.start) / 2
}

/// Find the best matching committed suffix anywhere in the new overlap. The
/// new prefix may have begun partway through a word or omitted it completely.
fn overlap_prefix(tail: &[Word], fresh: &[Word], start: Ms) -> usize {
    let Some(last) = tail.last() else {
        return 0;
    };
    let cutoff = last.end;
    let old: Vec<_> = tail
        .iter()
        .rev()
        .take_while(|w| w.end + 300 >= start)
        .map(normalize)
        .collect();
    let new: Vec<_> = fresh
        .iter()
        .take_while(|w| w.start <= cutoff + 500)
        .map(normalize)
        .collect();
    let mut best = (0, 0, 0);
    for (i, w) in fresh.iter().take(new.len()).enumerate() {
        let distance = midpoint(w).abs_diff(midpoint(last));
        if distance > 750 || new[i].is_empty() {
            continue;
        }
        let matches = old
            .iter()
            .zip(new[..=i].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        if matches >= 2 || (matches == 1 && distance <= 320 && w.start < cutoff) {
            let score = (matches, 750 - distance, i + 1);
            if score > best {
                best = score;
            }
        }
    }
    if best.0 > 0 {
        best.2
    } else {
        fresh.partition_point(|w| midpoint(w) < cutoff.saturating_sub(30))
    }
}

impl Stitcher {
    pub fn pending(&self) -> &[Word] {
        &self.pending
    }
    pub fn consume(&mut self, win: &Window, fresh: Vec<Word>) -> Vec<Word> {
        self.merge(win.start, win.end(), fresh, win.finalised, win.continues)
    }
    fn merge(
        &mut self,
        start: Ms,
        end: Ms,
        mut fresh: Vec<Word>,
        finalised: bool,
        continues: bool,
    ) -> Vec<Word> {
        let overlap = start < self.last_end;
        let floor = self.tail.last().map_or(0, |w| w.end);
        if overlap {
            let skip = overlap_prefix(&self.tail, &fresh, start);
            fresh.drain(..skip);
        }
        // A successor with enough context is allowed to correct the unsettled
        // word(s). Preserve them on a pause, skipped window or empty decode.
        if !self.pending.is_empty() && (!overlap || fresh.is_empty()) {
            fresh.splice(..0, self.pending.iter().cloned());
        }
        fit_times(&mut fresh, floor, end);
        if finalised {
            self.pending.clear();
            if continues && fresh.len() > 1 {
                let cut = fresh
                    .partition_point(|w| w.end + 460 <= end)
                    .max(fresh.len().saturating_sub(3))
                    .max(1);
                self.pending = fresh.split_off(cut);
            }
            self.tail.extend(fresh.iter().cloned());
            self.tail.drain(..self.tail.len().saturating_sub(20));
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
        stitch.merge(
            0,
            2500,
            vec![word(1000, "jetzt"), word(2000, "Ja!")],
            true,
            false,
        );
        let incoming = vec![word(1990, "ja"), word(2250, "ja")];
        assert_eq!(
            stitch
                .merge(1800, 3000, incoming.clone(), false, false)
                .len(),
            1
        );
        assert_eq!(
            stitch.merge(1800, 3000, incoming, true, false)[0].start,
            2250
        );
        assert_eq!(
            stitch
                .merge(3200, 4000, vec![word(3300, "ja")], true, false)
                .len(),
            1
        );
    }
    #[test]
    fn clips_are_repaired_backwards_without_leaving_zero_intervals() {
        let mut words = vec![word(400, "one"), word(610, "two"), word(610, "three")];
        fit_times(&mut words, 400, 610);
        assert!(
            words
                .iter()
                .all(|w| w.start < w.end && w.start >= 400 && w.end <= 610)
        );
        assert!(words.windows(2).all(|p| p[0].end <= p[1].start));
        assert_eq!(words[0].start, 400);
        assert_eq!(words[2].end, 610);
    }
    #[test]
    fn overlapping_context_can_replace_only_uncommitted_edge_words() {
        let mut s = Stitcher::default();
        let first = s.merge(
            0,
            2912,
            vec![
                word(850, "in"),
                word(1450, "the"),
                word(2110, "new"),
                word(2620, "confer"),
            ],
            true,
            true,
        );
        assert_eq!(crate::text(&first), "in the new");
        assert_eq!(crate::text(s.pending()), "confer");
        let later = vec![
            word(400, "noise"),
            word(950, "in"),
            word(1560, "the"),
            word(2270, "new"),
            word(2560, "conference"),
            word(3200, "room"),
        ];
        let partial = s.merge(0, 4200, later.clone(), false, false);
        assert_eq!(crate::text(&partial), "conference room");
        assert_eq!(crate::text(s.pending()), "confer");
        let revised = s.merge(0, 4400, later, true, false);
        assert_eq!(revised, partial);
        assert!(s.pending().is_empty());
        assert_eq!(
            s.merge(4600, 5500, vec![word(4600, "room")], true, false)
                .len(),
            1
        );
    }
    #[test]
    fn backlogged_windows_can_reconstruct_contiguous_speech_without_sample_loss() {
        for quality in [Quality::Fast, Quality::Balanced, Quality::Accurate] {
            let mut windower = Windowing::new(quality);
            let mut windows = vec![];
            let mut samples = vec![];
            for i in 0..910 {
                let mut input = frame(i, true);
                input.samples.fill(i as f32 * 0.0001);
                samples.extend_from_slice(&input.samples);
                windower.push(input, false, |w| windows.push(w));
            }
            windower.flush(|w| windows.push(w));
            assert!(windows.len() > 1);
            let mut first = windows.remove(0);
            for next in windows {
                assert!(first.extend_continuation(&next));
            }
            assert_eq!(first.data, samples);
            assert!(!first.continues);
        }
    }
    #[test]
    fn batches_stop_at_nonmatching_audio_time_limits_and_silence() {
        let w = |at, count, continues| Window {
            start: at,
            data: vec![0.05; N * count],
            finalised: true,
            continues,
        };
        let mut a = w(0, 200, true);
        let mut b = w(1600, 200, true);
        b.data[0] = 0.8;
        assert!(!a.extend_continuation(&b));
        assert!(!a.extend_continuation(&w(1600, 1500, true)));
        assert!(!a.extend_continuation(&w(3400, 200, true)));
        assert!(!a.extend_continuation(&w(3200, 0, false)));
        assert_eq!(a.end(), 3200);
        assert!(a.extend_continuation(&w(1600, 200, false)));
        assert!(!a.extend_continuation(&w(3200, 200, true)));
        assert_eq!(a.end(), 4800);
    }
    #[test]
    fn silent_boundary_and_immediate_stop_release_a_held_word_once() {
        for quiet in [0, 50] {
            let mut w = Windowing::new(Quality::Balanced);
            let mut s = Stitcher::default();
            let mut out = vec![];
            for i in 0..182 + quiet {
                w.push(frame(i, i < 182), false, |v| out.push(v));
            }
            w.flush(|v| out.push(v));
            assert_eq!(out.len(), 2);
            assert!(out[0].continues && out[1].release());
            let words = s.consume(&out[0], vec![word(1900, "good"), word(2600, "morning")]);
            assert_eq!(crate::text(&words), "good");
            assert_eq!(crate::text(&s.consume(&out[1], vec![])), "morning");
            assert!(s.pending().is_empty());
        }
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
    fn short_deadline_restarts_on_each_new_turn_without_crossing_silence() {
        for quality in [Quality::Fast, Quality::Balanced, Quality::Accurate] {
            let mut windower = Windowing::new(quality);
            let initial = windower.initial_max;
            let mut out = vec![];
            // A short first turn and enough silence to finalize it.
            for i in 0..180 {
                windower.push(frame(i, i < 80), false, |w| out.push(w));
            }
            assert_eq!(out.len(), 1);
            let end = out[0].end();
            for i in 180..180 + initial as Ms {
                windower.push(frame(i, true), false, |w| out.push(w));
            }
            assert_eq!(out.len(), 2);
            assert!(out[1].continues && out[1].start >= end);
            assert_eq!(out[1].data.len(), initial * N);
            let new_end = out[1].end();
            for i in 180 + initial as Ms..180 + initial as Ms + windower.max as Ms {
                windower.push(frame(i, true), false, |w| out.push(w));
                if out.len() == 3 {
                    break;
                }
            }
            assert_eq!(out[2].data.len(), windower.max * N);
            assert_eq!(new_end - out[2].start, windower.overlap as Ms * FRAME_MS);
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
    fn speech_decision_survives_quiet_input_but_digital_silence_does_not() {
        for (rms, voice, count) in [(0.0003, true, 1), (0., true, 0), (0.02, false, 0)] {
            let mut vad = Windowing::new(Quality::Balanced);
            let mut windows = vec![];
            for i in 0..96 {
                let mut f = frame(i, voice);
                f.rms = rms;
                f.samples.fill(rms);
                vad.push(f, false, |w| windows.push(w));
            }
            vad.flush(|w| windows.push(w));
            assert_eq!(windows.len(), count);
        }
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
        assert_eq!(spans[0].1 - spans[1].0, 145 * 16);
        assert!(spans[0].0 > 2500);
    }
}
