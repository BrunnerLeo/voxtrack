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
    stop: AtomicBool,
    consumed: AtomicU64,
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
        let shared = Arc::new(Shared {
            fifo: ArrayQueue::new(RATE * 2),
            eof: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            consumed: AtomicU64::new(0),
        });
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
        self.shared.stop.load(Ordering::Relaxed)
            || (self.shared.eof.load(Ordering::Acquire) && self.shared.fifo.is_empty())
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
fn output<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: Arc<Shared>,
) -> Result<cpal::Stream> {
    let channels = config.channels as usize;
    let step = RATE as f64 / f64::from(config.sample_rate);
    let errors = shared.clone();
    let mut phase = 1.;
    let (mut a, mut b) = (0f32, 0f32);
    Ok(device.build_output_stream(
        config,
        move |out: &mut [T], _| {
            let mut count = 0;
            for frame in out.chunks_exact_mut(channels) {
                while phase >= 1. {
                    a = b;
                    b = if let Some(v) = shared.fifo.pop() {
                        count += 1;
                        v as f32 / 32768.
                    } else {
                        0.
                    };
                    phase -= 1.;
                }
                let v = a + (b - a) * phase as f32;
                for x in frame {
                    *x = T::from_sample(v);
                }
                phase += step;
            }
            shared.consumed.fetch_add(count, Ordering::Relaxed);
        },
        move |_| errors.stop.store(true, Ordering::Release),
        None,
    )?)
}
