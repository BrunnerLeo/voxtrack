use crate::{Cache, Cached, Settings, Shared};
use anyhow::{Context, Result};
use common::{Clock, Language, Ms, Quality, RATE};
use crossbeam_channel::{Receiver, RecvTimeoutError};
use crossbeam_queue::ArrayQueue;
use std::time::{Duration, Instant};
use transcription::{Recognizer, Stitcher, Window, text};

// Time from the end of each word to its durable commit. Fixed 100 ms bins
// bound memory independently of session length. The overflow bin reports
// the measured maximum, so quantiles are upper bounds.
#[derive(Clone, Debug)]
struct WordLag {
    counts: [u64; 301],
    words: u64,
    max: Ms,
}
impl Default for WordLag {
    fn default() -> Self {
        Self {
            counts: [0; 301],
            words: 0,
            max: 0,
        }
    }
}
impl WordLag {
    fn record(&mut self, now: Ms, words: impl Iterator<Item = Ms>) {
        for end in words {
            let lag = now.saturating_sub(end);
            self.counts[(lag / 100).min(300) as usize] += 1;
            self.words += 1;
            self.max = self.max.max(lag);
        }
    }
    fn percentile_ms(&self, p: u8) -> Option<Ms> {
        if self.words == 0 {
            return None;
        }
        let rank = (self.words * u64::from(p.clamp(1, 100))).div_ceil(100);
        let mut total = 0;
        for (i, n) in self.counts.iter().enumerate() {
            total += n;
            if total >= rank {
                return Some(if i == 300 {
                    self.max
                } else {
                    (i as u64 * 100 + 99).min(self.max)
                });
            }
        }
        None
    }
}

pub(super) fn prepare(cfg: &Settings, cache: &Cache) -> Result<Cached> {
    let path = cfg.library().verified(&cfg.model)?;
    if let Some(cached) = cache.0.lock().take()
        && cached.path == path
        && cached.preference == cfg.speech
    {
        return Ok(cached);
    }
    let mut model = Recognizer::load(&path, cfg.speech)?;
    // Compile kernels before enabling the microphone. Never show warm-up output.
    model.decode(
        &vec![0.; RATE * 12 / 10],
        0,
        Language::English,
        Quality::Fast,
        true,
    )?;
    Ok(Cached {
        path,
        preference: cfg.speech,
        model,
    })
}

/// Pull existing overlapping finals together only when already queued. Keep
/// the first incompatible item for the next turn so FIFO order is unchanged.
fn batch(
    mut speech: Window,
    finals: &Receiver<Window>,
    pending: &mut Option<Window>,
) -> (Window, u64) {
    let mut count = 0;
    while speech.finalised
        && speech.continues
        && let Ok(next) = finals.try_recv()
    {
        if !speech.extend_continuation(&next) {
            *pending = Some(next);
            break;
        }
        count += 1;
    }
    (speech, count)
}

pub(super) fn run(
    cfg: &Settings,
    clock: Clock,
    shared: &Shared,
    model: &mut Recognizer,
    store: &mut session_store::Store,
    finals: Receiver<Window>,
    partials: &ArrayQueue<Window>,
) -> Result<()> {
    let id = shared
        .monitor
        .read()
        .session
        .context("Missing session ID")?;
    let mut stitcher = Stitcher::default();
    let mut last_final = 0;
    let mut committed = 0usize;
    let mut lag = WordLag::default();
    let mut attribution = synchronization::AttributionStats::default();
    let mut pending = None;
    loop {
        let next = pending
            .take()
            .map_or_else(|| finals.recv_timeout(Duration::from_millis(12)), Ok);
        let window = match next {
            Ok(w) => w,
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                let Some(w) = partials.pop() else { continue };
                if shared.stopped()
                    || w.end() <= last_final
                    || clock.now().saturating_sub(w.end()) > 2000
                {
                    continue;
                }
                w
            }
        };
        let (window, merged) = batch(window, &finals, &mut pending);
        let duration = window.end().saturating_sub(window.start).max(1);
        let quality = if cfg.quality == Quality::Accurate
            && (!finals.is_empty() || pending.is_some() || merged > 0)
        {
            Quality::Balanced
        } else {
            cfg.quality
        };
        let started = Instant::now();
        let (words, language) = if window.release() {
            (Vec::new(), None)
        } else {
            let decoded = model.decode(
                &window.data,
                window.start,
                cfg.language,
                quality,
                !window.finalised,
            )?;
            (decoded.words, Some(decoded.language))
        };
        let took = started.elapsed();
        let rtf = took.as_secs_f32() * 1000. / duration as f32;
        let words = stitcher.consume(&window, words);
        let now = clock.now();
        if window.finalised {
            last_final = window.end();
            let segments = match shared.single_speaker.as_deref() {
                Some(name) => {
                    synchronization::Timeline::labeled_segments(words, name, &mut attribution)
                }
                None if !cfg.use_camera => {
                    synchronization::Timeline::audio_only_segments(words, &mut attribution)
                }
                None => shared
                    .timeline
                    .read()
                    .segments_counted(words, &mut attribution),
            };
            if !segments.is_empty() {
                store
                    .append(id, committed, &segments)
                    .context("Autosave failed. Earlier segments are still saved.")?;
                lag.record(
                    clock.now(),
                    segments.iter().flat_map(|s| s.words.iter().map(|w| w.end)),
                );
                committed += segments.len();
                shared.segments.write().extend(segments);
            }
            let mut s = shared.monitor.write();
            if committed > 0 {
                let m = &mut s.metrics;
                m.first_final_ms.get_or_insert_with(|| clock.now());
                m.committed_words = lag.words;
                m.attribution = attribution;
                m.word_lag_p50_ms = lag.percentile_ms(50);
                m.word_lag_p95_ms = lag.percentile_ms(95);
                m.word_lag_max_ms = lag.max;
            }
            s.partial = text(stitcher.pending());
        } else if finals.is_empty() {
            let mut s = shared.monitor.write();
            if !words.is_empty() {
                s.metrics.first_partial_ms.get_or_insert(now);
            }
            s.partial = text(&words);
        }
        let mut s = shared.monitor.write();
        s.metrics.depth = finals.len() + usize::from(pending.is_some());
        s.metrics.peak_depth = s.metrics.peak_depth.max(s.metrics.depth);
        if s.metrics.depth > 0 || rtf > 0.85 {
            shared.defer_optional_work(clock.now());
        }
        let Some(language) = language else {
            continue;
        };
        s.language = language;
        let m = &mut s.metrics;
        m.engine = model.label().into();
        m.speech_adapter = model.adapter().map(str::to_owned);
        m.rtf = rtf;
        m.transcript_ms = clock.now().saturating_sub(window.end());
        m.inference_count += 1;
        m.speech_compute_ms += took.as_millis() as u64;
        m.merged_windows += merged;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_keeps_the_first_gap_and_release_in_order() {
        let (tx, rx) = crossbeam_channel::bounded(5);
        let w = |at, samples, continues| Window {
            start: at,
            data: vec![0.4; samples],
            finalised: true,
            continues,
        };
        tx.send(w(200, 6400, true)).unwrap();
        tx.send(w(500, 6400, true)).unwrap();
        tx.send(w(900, 0, false)).unwrap();
        tx.send(w(1500, 6400, false)).unwrap();
        let mut pending = None;
        let (first, n) = batch(w(0, 6400, true), &rx, &mut pending);
        assert_eq!((first.start, first.end(), n), (0, 900, 2));
        assert!(pending.take().unwrap().release());
        assert_eq!(rx.recv().unwrap().start, 1500);
        assert!(rx.is_empty());
    }
    #[test]
    fn word_lag_is_bounded_and_includes_stop_and_outliers() {
        let mut lag = WordLag::default();
        assert_eq!(lag.percentile_ms(50), None);
        lag.record(1000, [1001, 980, 910, 701, 501].into_iter());
        assert_eq!(lag.percentile_ms(50), Some(99));
        assert_eq!(lag.percentile_ms(95), Some(499));
        lag.record(44_000, [1].into_iter());
        assert_eq!(lag.words, 6);
        assert_eq!(lag.percentile_ms(95), Some(43_999));
        assert_eq!(lag.max, 43_999);
    }
}
