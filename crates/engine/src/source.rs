use crate::{Settings, Shared};
use anyhow::{Context, Result, ensure};
use audio_capture::{Event, Frame, Framer, Recorder};
use common::{Clock, Ms, RATE};
use crossbeam_channel::{Sender, TrySendError};
use crossbeam_queue::ArrayQueue;
use std::{
    fs::File,
    io::{Read, Seek},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    thread,
    time::Duration,
};
use transcription::{Window, Windowing};
use video_capture::Frame as Video;

/// Realtime QA input. The supplied raw video must be packed RGB24 at 25 FPS.
/// No hidden device fallback is allowed when a replay is selected.
#[derive(Clone)]
pub struct Replay {
    pub stem: PathBuf,
    pub width: usize,
    pub height: usize,
    pub repeats: u32,
}
impl Replay {
    pub fn validate(&self, camera: bool) -> Result<()> {
        ensure!(
            self.repeats > 0 && self.repeats <= 10000,
            "Replay repeat count outside supported range"
        );
        let p = self.stem.with_extension("wav");
        let reader = hound::WavReader::open(p).context("Open fixture WAV")?;
        let spec = reader.spec();
        ensure!(
            spec.channels == 1
                && spec.sample_rate == RATE as u32
                && spec.bits_per_sample == 16
                && spec.sample_format == hound::SampleFormat::Int
                && reader.duration() > 0,
            "Fixture WAV must be 16 kHz mono PCM16"
        );
        ensure!(
            reader.duration() <= RATE as u32 * 600,
            "Use a fixture shorter than ten minutes and loop it"
        );
        if camera {
            ensure!(
                (1..=4096).contains(&self.width) && (1..=4096).contains(&self.height),
                "Invalid replay dimensions"
            );
            let size = std::fs::metadata(self.stem.with_extension("rgb"))?.len() as usize;
            ensure!(
                size == self.width * self.height * 3 * (reader.duration() as usize / 640),
                "Wrong RGB fixture size for 25 FPS"
            );
        }
        Ok(())
    }
}
fn until(clock: Clock, at: Ms, shared: &Shared) -> bool {
    while !shared.stopped() {
        let left = at.saturating_sub(clock.now());
        if left == 0 {
            return true;
        }
        thread::sleep(Duration::from_millis(left.min(8)));
    }
    false
}

pub(super) fn camera(
    cfg: &Settings,
    clock: Clock,
    shared: &Shared,
    source: Option<&Replay>,
    queue: &ArrayQueue<Arc<Video>>,
) -> Result<()> {
    let process = shared.monitor.read().metrics.detector != "Off";
    let emit = |frame: Arc<Video>| {
        shared.camera_count.fetch_add(1, Ordering::Relaxed);
        *shared.preview.lock() = Some(frame.clone());
        if process && queue.force_push(frame).is_some() {
            shared.skip_count.fetch_add(1, Ordering::Relaxed);
        }
        let mut s = shared.monitor.write();
        if !s.camera_ok {
            s.camera_ok = true;
            if s.session.is_none() {
                s.message = "Camera preview".into();
            }
        }
    };
    if let Some(input) = source {
        let mut file = File::open(input.stem.with_extension("rgb"))?;
        let stride = input.width * input.height * 3;
        let frames = file.metadata()?.len() as usize / stride;
        for i in 0..frames * input.repeats as usize {
            if i % frames == 0 {
                file.rewind()?;
            }
            let mut rgb = vec![0; stride];
            file.read_exact(&mut rgb)?;
            let at = i as Ms * 40;
            if !until(clock, at, shared) {
                break;
            }
            emit(Arc::new(Video::from_rgb(
                at,
                input.width,
                input.height,
                rgb,
            )?));
        }
        if shared.monitor.read().session.is_none() {
            shared.halt();
        }
        return Ok(());
    }
    let mut warned = false;
    while !shared.stopped() {
        if let Err(e) = video_capture::run(&cfg.camera, clock, &shared.stop, emit) {
            if !warned {
                shared.warn(format!("Camera unavailable. Retrying. {e:#}"));
                warned = true;
            }
            let _ = queue.pop();
            shared.lose_view(true);
            *shared.preview.lock() = None;
            until(clock, clock.now() + 2500, shared);
        }
    }
    Ok(())
}

// Short utterances used to exhaust twelve slots while most of the memory
// budget was idle. Cap both the number of messages (including release markers)
// and the actual allocated sample buffers waiting for the speech worker.
pub(super) const FINAL_SLOTS: usize = 64;
const FINAL_PCM_BYTES: usize = 16 * 1024 * 1024;

// Owned by the DSP worker. Frames and CPAL events arrive synchronously, well
// outside the capture callback. Flush the last utterance before a retry wait.
struct SpeechQueue<'a> {
    windows: std::cell::RefCell<Windowing>,
    allocations: std::cell::RefCell<std::collections::VecDeque<usize>>,
    shared: &'a Shared,
    tx: Sender<Window>,
    partials: &'a ArrayQueue<Window>,
}

impl SpeechQueue<'_> {
    fn push(&self, frame: Frame) {
        let available = self.tx.is_empty() && !self.shared.congested(frame.at);
        self.windows
            .borrow_mut()
            .push(frame, available, |win| self.enqueue(win));
    }

    fn flush(&self) {
        self.windows.borrow_mut().flush(|win| self.enqueue(win));
    }

    fn send_final(&self, win: Window) -> Result<(), TrySendError<Window>> {
        // Only this worker sends finals. The receiver drains them in order,
        // so the channel length tells us which suffix is still queued. A
        // concurrent receive can only make this estimate conservative.
        let mut sizes = self.allocations.borrow_mut();
        let drained = sizes.len().saturating_sub(self.tx.len());
        sizes.drain(..drained);
        let bytes = win.data.capacity() * size_of::<f32>();
        if bytes > FINAL_PCM_BYTES.saturating_sub(sizes.iter().sum()) {
            return Err(TrySendError::Full(win));
        }
        self.tx.try_send(win)?;
        sizes.push_back(bytes);
        Ok(())
    }

    fn enqueue(&self, win: Window) {
        let at = win.end();
        if win.finalised {
            self.partials.pop();
            match self.send_final(win) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) => {
                    self.shared.monitor.write().metrics.dropped_windows += 1;
                    self.shared.warn("Transcription queue full. A speech window was lost. Select a smaller model.");
                }
                Err(TrySendError::Disconnected(_)) => self.shared.halt(),
            }
        } else {
            self.partials.force_push(win);
        }
        let depth = self.tx.len();
        if depth >= 2 {
            self.shared.defer_optional_work(at);
        }
        let mut s = self.shared.monitor.write();
        s.metrics.depth = depth;
        s.metrics.peak_depth = s.metrics.peak_depth.max(depth);
    }

    fn status(&self, event: Event) {
        if matches!(&event, Event::Retrying(_)) {
            self.flush();
        }
        let mut s = self.shared.monitor.write();
        match event {
            Event::Online { .. } => {
                s.mic_ok = true;
                s.message = "Transcribing locally".into();
            }
            Event::Retrying(error) => {
                if s.mic_ok || s.message != "Reconnecting microphone" {
                    s.metrics.microphone_outages += 1;
                    self.shared
                        .warn(format!("Microphone unavailable. Retrying. {error}"));
                }
                s.mic_ok = false;
                for face in &mut s.faces {
                    face.probability = 0.;
                    face.scored_at = None;
                    face.uncertain = face.ambiguous;
                }
                s.level = 0.;
                s.voice = false;
                s.message = "Reconnecting microphone".into();
            }
            Event::Dropped(n) => s.metrics.dropped_audio += n,
        }
    }
}

pub(super) fn audio(
    cfg: &Settings,
    clock: Clock,
    shared: &Shared,
    source: Option<&Replay>,
    mut recorder: Option<Recorder>,
    tx: Sender<Window>,
    partials: &ArrayQueue<Window>,
) -> Result<()> {
    let queue = SpeechQueue {
        allocations: std::collections::VecDeque::with_capacity(FINAL_SLOTS + 1).into(),
        windows: Windowing::new(cfg.quality).into(),
        shared,
        tx,
        partials,
    };
    let mut emit = |frame: Frame| {
        if cfg.use_camera {
            shared.tape.lock().push(frame.clone());
        }
        if let Some(file) = recorder.as_mut()
            && let Err(e) = file.write(&frame)
        {
            shared.warn(format!(
                "Audio file write failed. Transcription continues. {e:#}"
            ));
            shared.monitor.write().metrics.incomplete_wav = true;
            recorder = None;
        }
        {
            let mut s = shared.monitor.write();
            s.level = (s.level * 0.80).max(frame.rms);
            s.voice = frame.speech_probability() >= 0.5;
            s.metrics.audio_ms = clock.now().saturating_sub(frame.end());
            s.metrics.max_audio_ms = s.metrics.max_audio_ms.max(s.metrics.audio_ms);
            s.metrics.audio_frames += 1;
        }
        queue.push(frame);
    };
    let status = |e| queue.status(e);
    if let Some(input) = source {
        let mut wav = hound::WavReader::open(input.stem.with_extension("wav"))?;
        let data = wav
            .samples::<i16>()
            .map(|x| x.map(|s| s as f32 / 32768.))
            .collect::<Result<Vec<_>, _>>()?;
        let mut framer = Framer::new(0);
        let mut samples = 0;
        status(Event::Online {
            rate: RATE as u32,
            channels: 1,
        });
        'stream: for _ in 0..input.repeats {
            for block in data.chunks(256) {
                samples += block.len();
                if !until(clock, common::samples_ms(samples), shared) {
                    break 'stream;
                }
                framer.push(block, &mut emit);
            }
        }
        framer.flush(&mut emit);
        shared.halt();
    } else {
        audio_capture::run(&cfg.mic, clock, &shared.stop, emit, status);
    }
    queue.flush();
    drop(queue);
    if let Some(w) = recorder {
        w.finish().context("Finalize optional WAV")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio_capture::{FRAME_MS, N};
    use common::Quality;

    #[test]
    fn lost_device_flushes_before_retry_and_clears_live_signals() {
        let shared = Shared::new(&Settings::default());
        let (tx, rx) = crossbeam_channel::bounded(2);
        let q = SpeechQueue {
            allocations: Default::default(),
            windows: Windowing::new(Quality::Balanced).into(),
            shared: &shared,
            tx,
            partials: &ArrayQueue::new(1),
        };
        q.status(Event::Online {
            rate: 48000,
            channels: 4,
        });
        shared.monitor.write().voice = true;
        for i in 0..100 {
            q.push(Frame {
                at: i * FRAME_MS,
                voice: 0.99,
                rms: 0.1,
                samples: [0.1; N],
            });
        }
        assert!(!q.partials.is_empty());
        q.status(Event::Retrying("test".into()));
        q.status(Event::Retrying("test".into()));
        assert!(q.partials.is_empty());
        assert_eq!(rx.len(), 1);
        assert_eq!(rx.recv().unwrap().end(), 1600);
        assert!(!shared.monitor.read().voice && !shared.monitor.read().mic_ok);
        assert_eq!(shared.problems.len(), 1);
        assert_eq!(shared.monitor.read().metrics.microphone_outages, 1);
        q.status(Event::Online {
            rate: 44100,
            channels: 2,
        });
        assert!(shared.monitor.read().mic_ok);
        q.status(Event::Retrying("another disconnect".into()));
        assert_eq!(shared.monitor.read().metrics.microphone_outages, 2);
    }

    #[test]
    fn three_minutes_of_separate_turns_survive_a_stalled_consumer() {
        let shared = Shared::new(&Settings::default());
        let (tx, rx) = crossbeam_channel::bounded(FINAL_SLOTS);
        let q = SpeechQueue {
            allocations: Default::default(),
            windows: Windowing::new(Quality::Accurate).into(),
            shared: &shared,
            tx,
            partials: &ArrayQueue::new(1),
        };
        // Feed 4.8 s of speech and 1.2 s of silence thirty times. Consume
        // nothing until the producer has flushed its very last window.
        for i in 0..11_250 {
            let loud = i % 375 < 300;
            let sample = if loud { 0.1 } else { 0. };
            q.push(Frame {
                at: i * FRAME_MS,
                voice: if loud { 0.99 } else { 0. },
                rms: sample,
                samples: [sample; N],
            });
        }
        q.flush();
        assert_eq!(shared.monitor.read().metrics.dropped_windows, 0);
        assert_eq!(rx.len(), 30);
        for (i, w) in rx.try_iter().enumerate() {
            let start = i as Ms * 6000;
            assert!(w.finalised && w.start <= start && w.end() >= start + 4800);
            assert!(w.end() <= start + 6000);
        }
    }

    #[test]
    fn short_finals_share_a_fixed_memory_budget_and_keep_fifo_order() {
        let shared = Shared::new(&Settings::default());
        let (tx, rx) = crossbeam_channel::bounded(FINAL_SLOTS);
        let q = SpeechQueue {
            allocations: Default::default(),
            windows: Windowing::new(Quality::Fast).into(),
            shared: &shared,
            tx,
            partials: &ArrayQueue::new(1),
        };
        let queue = |at, samples| {
            q.enqueue(Window {
                start: at,
                finalised: true,
                continues: false,
                data: vec![0.; samples],
            })
        };
        for time in 0..FINAL_SLOTS as Ms {
            queue(time * 500, RATE / 2);
        }
        assert_eq!(rx.len(), FINAL_SLOTS);
        assert_eq!(shared.monitor.read().metrics.dropped_windows, 0);
        queue(32_000, 0);
        assert_eq!(shared.monitor.read().metrics.dropped_windows, 1);
        for time in 0..FINAL_SLOTS as Ms {
            assert_eq!(rx.try_recv().unwrap().start, time * 500);
        }
        // One large allocated buffer and a zero-size release marker fit,
        // but the next sample must wait for that allocation to leave.
        let mut data = Vec::with_capacity(FINAL_PCM_BYTES / size_of::<f32>());
        data.push(0.);
        queue(34_000, 0);
        q.enqueue(Window {
            start: 35_000,
            finalised: true,
            continues: false,
            data,
        });
        queue(36_000, 1);
        assert_eq!(rx.len(), 2);
        assert_eq!(shared.monitor.read().metrics.dropped_windows, 2);
        assert!(rx.try_recv().unwrap().release());
        queue(37_000, 1);
        assert_eq!(shared.monitor.read().metrics.dropped_windows, 3);
        assert_eq!(rx.try_recv().unwrap().start, 35_000);
        queue(38_000, 1);
        assert_eq!(rx.try_recv().unwrap().start, 38_000);
        assert!(rx.is_empty());
    }

    #[test]
    fn overload_preserves_earliest_finals_and_reports_loss() {
        let shared = Shared::new(&Settings::default());
        let (tx, rx) = crossbeam_channel::bounded(2);
        let q = SpeechQueue {
            allocations: Default::default(),
            windows: Windowing::new(Quality::Fast).into(),
            shared: &shared,
            tx,
            partials: &ArrayQueue::new(1),
        };
        let queue = |start, finalised| {
            q.enqueue(Window {
                start,
                finalised,
                continues: false,
                data: vec![0.; N],
            })
        };
        queue(0, false);
        queue(16, false);
        assert_eq!(q.partials.len(), 1);
        assert_eq!(q.partials.pop().unwrap().start, 16);
        queue(32, false);
        for at in [48, 64, 80] {
            queue(at, true);
        }
        assert!(q.partials.is_empty());
        assert!(shared.congested(1000));
        shared.defer_optional_work(20);
        assert!(shared.congested(2550));
        assert!(!shared.congested(3000));
        assert_eq!(rx.try_iter().map(|w| w.start).collect::<Vec<_>>(), [48, 64]);
        assert_eq!(shared.monitor.read().metrics.peak_depth, 2);
        assert_eq!(shared.monitor.read().metrics.dropped_windows, 1);
        assert_eq!(shared.problems.len(), 1);
        drop(rx);
        queue(96, true);
        assert!(shared.stopped());
    }
}
