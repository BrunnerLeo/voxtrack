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
            {
                let _ = queue.pop();
                let mut ids = shared.identities.lock();
                ids.manual.clear();
                ids.revision += 1;
                if ids.enrollment.take().is_some() {
                    shared.warn("Enrollment cancelled because the camera disconnected.");
                }
                let mut s = shared.monitor.write();
                s.enrollment = None;
                s.camera_ok = false;
                s.faces.clear();
                if s.session.is_none() {
                    s.message = "Reconnecting camera".into();
                }
            }
            *shared.preview.lock() = None;
            until(clock, clock.now() + 2500, shared);
        }
    }
    Ok(())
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
    let mut windows = Windowing::new(cfg.quality);
    let enqueue = |win: Window| {
        if win.finalised {
            partials.pop();
            match tx.try_send(win) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) => {
                    shared.monitor.write().metrics.dropped_windows += 1;
                    shared.warn("Transcription queue full. A speech window was lost. Select a smaller model.");
                }
                Err(TrySendError::Disconnected(_)) => shared.halt(),
            }
        } else {
            partials.force_push(win);
        }
        let depth = tx.len();
        shared.backlog.store(depth >= 2, Ordering::Relaxed);
        let mut s = shared.monitor.write();
        s.metrics.depth = depth;
        s.metrics.peak_depth = s.metrics.peak_depth.max(depth);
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
            recorder = None;
        }
        {
            let mut s = shared.monitor.write();
            s.level = (s.level * 0.80).max(frame.rms);
            s.voice = frame.voice >= 0.5;
            s.metrics.audio_ms = clock.now().saturating_sub(frame.end());
            s.metrics.max_audio_ms = s.metrics.max_audio_ms.max(s.metrics.audio_ms);
            s.metrics.audio_frames += 1;
        }
        windows.push(
            frame,
            tx.is_empty() && !shared.backlog.load(Ordering::Relaxed),
            enqueue,
        );
    };
    let status = |e| {
        let mut s = shared.monitor.write();
        match e {
            Event::Online { .. } => {
                s.mic_ok = true;
                s.message = "Transcribing locally".into();
            }
            Event::Retrying(error) => {
                if s.mic_ok || s.message != "Reconnecting microphone" {
                    shared.warn(format!("Microphone unavailable. Retrying. {error}"));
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
    };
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
    windows.flush(enqueue);
    drop(tx);
    if let Some(w) = recorder {
        w.finish().context("Finalize optional WAV")?;
    }
    Ok(())
}
