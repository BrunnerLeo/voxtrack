//! Playback for retained session WAVs. The callback never touches the file system.
use anyhow::{Context, Result, bail, ensure};
use common::{Ms, RATE};
use cpal::{
    FromSample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

struct Shared {
    fifo: ArrayQueue<i16>,
    eof: AtomicBool,
    drained: AtomicBool,
    failed: AtomicBool,
    stop: AtomicBool,
    consumed: AtomicU64,
}
impl Shared {
    fn new() -> Self {
        Self {
            fifo: ArrayQueue::new(RATE * 2),
            eof: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            consumed: AtomicU64::new(0),
        }
    }
}

pub struct Playback {
    shared: Arc<Shared>,
    start: Ms,
    worker: Option<JoinHandle<()>>,
    _stream: cpal::Stream,
}
impl Playback {
    pub fn from_time(path: &Path, start: Ms) -> Result<Self> {
        let mut reader = hound::WavReader::open(path)?;
        let spec = reader.spec();
        ensure!(
            spec.sample_rate == RATE as u32
                && spec.channels == 1
                && spec.bits_per_sample == 16
                && spec.sample_format == hound::SampleFormat::Int,
            "Expected an original VoxTrack WAV"
        );
        let index = u32::try_from(start.saturating_mul(16))?;
        ensure!(
            index < reader.duration(),
            "Timestamp lies beyond the audio file"
        );
        reader.seek(index)?;
        let device = cpal::default_host()
            .default_output_device()
            .context("No playback device")?;
        let config = device.default_output_config()?;
        let shared = Arc::new(Shared::new());
        let stream = match config.sample_format() {
            SampleFormat::F32 => output::<f32>(&device, config.into(), shared.clone())?,
            SampleFormat::I16 => output::<i16>(&device, config.into(), shared.clone())?,
            SampleFormat::U16 => output::<u16>(&device, config.into(), shared.clone())?,
            SampleFormat::I32 => output::<i32>(&device, config.into(), shared.clone())?,
            f => bail!("Unsupported output sample format {f}"),
        };
        stream.play()?;
        let sink = shared.clone();
        let worker = thread::Builder::new()
            .name("vox-playback".into())
            .spawn(move || {
                for sample in reader.samples::<i16>() {
                    let Ok(s) = sample else {
                        sink.failed.store(true, Ordering::Release);
                        break;
                    };
                    if sink.stop.load(Ordering::Relaxed) {
                        break;
                    }
                    while sink.fifo.push(s).is_err() {
                        if sink.stop.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(6));
                    }
                }
                sink.eof.store(true, Ordering::Release);
            })?;
        Ok(Self {
            shared,
            start,
            worker: Some(worker),
            _stream: stream,
        })
    }
    pub fn position(&self) -> Ms {
        self.start + self.shared.consumed.load(Ordering::Relaxed) / 16
    }
    pub fn ended(&self) -> bool {
        self.shared.stop.load(Ordering::Relaxed) || self.shared.drained.load(Ordering::Acquire)
    }
    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
/// Linear PCM interpolation with an integer phase. A temporarily empty FIFO
/// outputs silence and keeps the source playhead stationary.
struct Mixer {
    rate: u32,
    phase: u32,
    left: Option<f32>,
    right: Option<f32>,
}
impl Mixer {
    fn new(rate: u32) -> Self {
        Self {
            rate,
            phase: 0,
            left: None,
            right: None,
        }
    }
    fn render<T: SizedSample + FromSample<f32>>(
        &mut self,
        shared: &Shared,
        out: &mut [T],
        channels: usize,
    ) {
        let read = || shared.fifo.pop().map(|n| n as f32 / 32768.);
        let mut count = 0;
        out.fill(T::from_sample(0.));
        'audio: for frame in out.chunks_exact_mut(channels) {
            loop {
                let Some(a) = self.left.or_else(read) else {
                    if shared.eof.load(Ordering::Acquire) && shared.fifo.is_empty() {
                        shared.drained.store(true, Ordering::Release);
                    }
                    break 'audio;
                };
                self.left = Some(a);
                if self.phase >= self.rate {
                    self.phase -= self.rate;
                    count += 1;
                    self.left = self.right.take();
                    continue;
                }
                if self.phase > 0 && self.right.is_none() {
                    self.right = read();
                    if self.right.is_none() && !shared.eof.load(Ordering::Acquire) {
                        break 'audio;
                    }
                }
                let b = self.right.unwrap_or(a);
                let v = a + (b - a) * (self.phase as f32 / self.rate as f32);
                frame.fill(T::from_sample(v));
                self.phase += RATE as u32;
                break;
            }
        }
        shared.consumed.fetch_add(count, Ordering::Relaxed);
    }
}
fn output<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: Arc<Shared>,
) -> Result<cpal::Stream> {
    let channels = config.channels as usize;
    ensure!(
        channels > 0 && (8000..=384000).contains(&config.sample_rate),
        "Unsupported playback format"
    );
    let mut mixer = Mixer::new(config.sample_rate);
    let errors = shared.clone();
    Ok(device.build_output_stream(
        config,
        move |out: &mut [T], _| mixer.render(&shared, out, channels),
        move |_| {
            errors.failed.store(true, Ordering::Release);
            errors.stop.store(true, Ordering::Release);
        },
        None,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mono_to_stereo_resumes_after_starvation_without_advancing_position() {
        let src = Shared::new();
        let mut mixer = Mixer::new(48000);
        let mut output = [1f32; 18];
        mixer.render(&src, &mut output, 2);
        assert!(output.iter().all(|v| *v == 0.));
        assert_eq!(src.consumed.load(Ordering::Relaxed), 0);
        src.fifo.push(0).unwrap();
        src.fifo.push(16384).unwrap();
        src.fifo.push(-16384).unwrap();
        src.eof.store(true, Ordering::Release);
        mixer.render(&src, &mut output, 2);
        assert_eq!(output[0], 0.);
        assert!((output[2] - 1. / 6.).abs() < 1e-5);
        assert_eq!(output[6], 0.5);
        assert_eq!(output[12], -0.5);
        assert!(output.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
        assert!(!src.drained.load(Ordering::Acquire));
        mixer.render(&src, &mut output, 2);
        assert!(src.drained.load(Ordering::Acquire));
        assert_eq!(src.consumed.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn fractional_device_rate_finishes_exactly_on_sample_boundary() {
        let src = Shared::new();
        let mut mixer = Mixer::new(44100);
        for _ in 0..RATE {
            src.fifo.push(8192).unwrap();
        }
        src.eof.store(true, Ordering::Release);
        let mut out = vec![0i16; 44102];
        for chunk in out.chunks_mut(157) {
            mixer.render(&src, chunk, 1);
        }
        assert!(out[..44100].iter().all(|s| *s == 8192));
        assert_eq!(out[44100], 0);
        assert_eq!(src.consumed.load(Ordering::Relaxed), RATE as u64);
        assert!(src.drained.load(Ordering::Acquire));
    }
}
