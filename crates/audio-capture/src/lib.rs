//! The CPAL callback only mixes into stack packets and pushes to a preallocated ring.
//! DSP, voice detection and disk I/O happen outside the device callback.
pub mod playback;
use anyhow::{Context, Result, bail, ensure};
use common::{Clock, Ms, RATE, samples_ms};
use cpal::{
    FromSample, Sample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use rubato::{Fft, FixedSync, Resampler, audioadapter_buffers::direct::SequentialSliceOfVecs};
use std::{
    fs::File,
    io::BufWriter,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const N: usize = earshot::FRAME_SIZE;
pub const FRAME_MS: Ms = 16;
const PACKET: usize = 512;

#[derive(Clone)]
pub struct Frame {
    pub at: Ms,
    pub samples: [f32; N],
    pub voice: f32,
    pub rms: f32,
}
impl Frame {
    pub fn end(&self) -> Ms {
        self.at + FRAME_MS
    }
    /// Earshot makes the speech decision. Only gate near-digital silence
    /// below -80 dBFS, consistently across the meter, ASR and AV inference.
    pub fn speech_probability(&self) -> f32 {
        if self.rms >= 0.0001 && self.voice.is_finite() {
            self.voice.clamp(0., 1.)
        } else {
            0.
        }
    }
}

#[derive(Clone, Debug)]
pub struct Microphone {
    pub id: String,
    pub name: String,
}
pub fn microphones() -> Result<Vec<Microphone>> {
    Ok(cpal::default_host()
        .input_devices()?
        .filter_map(|d| {
            Some(Microphone {
                id: d.id().ok()?.to_string(),
                name: d.description().ok()?.name().to_owned(),
            })
        })
        .collect())
}

pub struct Resample {
    fft: Fft<f32>,
    input: [Vec<f32>; 1],
    output: [Vec<f32>; 1],
    discard: usize,
    filled: usize,
}
impl Resample {
    pub fn new(rate: usize) -> Result<Self> {
        ensure!(
            (8_000..=384_000).contains(&rate),
            "Unsupported sample rate {rate}"
        );
        let fft = Fft::new(rate, RATE, rate / 100, 1, FixedSync::Both)?;
        let input = [vec![0.; fft.input_frames_next()]];
        let output = [vec![0.; fft.output_frames_max()]];
        let discard = fft.output_delay();
        Ok(Self {
            fft,
            input,
            output,
            discard,
            filled: 0,
        })
    }
    pub fn push(&mut self, mut data: &[f32], mut emit: impl FnMut(&[f32])) -> Result<()> {
        let n = self.input[0].len();
        while !data.is_empty() {
            let take = (n - self.filled).min(data.len());
            self.input[0][self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == n {
                let input = SequentialSliceOfVecs::new(&self.input, 1, n)?;
                let cap = self.output[0].len();
                let mut output = SequentialSliceOfVecs::new_mut(&mut self.output, 1, cap)?;
                let (_, written) = self.fft.process_into_buffer(&input, &mut output, None)?;
                let start = self.discard.min(written);
                self.discard -= start;
                emit(&self.output[0][start..written]);
                self.filled = 0;
            }
        }
        Ok(())
    }
}

/// Resample an offline mono fixture, including the FFT tail.
pub fn resample(samples: &[f32], rate: usize) -> Result<Vec<f32>> {
    if rate == RATE {
        return Ok(samples.to_vec());
    }
    let mut rs = Resample::new(rate)?;
    let len = (samples.len() * RATE + rate / 2) / rate;
    let mut result = Vec::with_capacity(len + 512);
    rs.push(samples, |data| result.extend_from_slice(data))?;
    while result.len() < len {
        rs.push(&[0.; 1024], |data| result.extend_from_slice(data))?;
    }
    result.truncate(len);
    Ok(result)
}

pub struct Framer {
    detector: earshot::Detector,
    partial: [f32; N],
    used: usize,
    next: Ms,
}
impl Framer {
    pub fn new(at: Ms) -> Self {
        Self {
            detector: earshot::Detector::default(),
            partial: [0.; N],
            used: 0,
            next: at,
        }
    }
    pub fn push(&mut self, mut samples: &[f32], mut emit: impl FnMut(Frame)) {
        while !samples.is_empty() {
            let take = (N - self.used).min(samples.len());
            self.partial[self.used..self.used + take].copy_from_slice(&samples[..take]);
            self.used += take;
            samples = &samples[take..];
            if self.used == N {
                let voice = self.detector.predict(&self.partial[..]).as_f32();
                let rms = (self.partial.iter().map(|x| x * x).sum::<f32>() / N as f32).sqrt();
                emit(Frame {
                    at: self.next,
                    samples: self.partial,
                    voice,
                    rms,
                });
                self.next += FRAME_MS;
                self.used = 0;
            }
        }
    }
    pub fn flush(&mut self, emit: impl FnMut(Frame)) {
        if self.used > 0 {
            self.push(&[0.; N][..N - self.used], emit)
        }
    }
}

struct Packet {
    at: Ms,
    index: u64,
    len: usize,
    mono: [f32; PACKET],
}
struct Ring {
    queue: ArrayQueue<Packet>,
    failed: AtomicBool,
    lost: AtomicU64,
}
impl Ring {
    fn new(capacity: usize) -> Self {
        Self {
            queue: ArrayQueue::new(capacity),
            failed: AtomicBool::new(false),
            lost: AtomicU64::new(0),
        }
    }
    fn capture<T: Sample>(&self, data: &[T], channels: usize, rate: u32, at: Ms, index: &mut u64)
    where
        f32: FromSample<T>,
    {
        let initial = *index;
        for chunk in data.chunks(PACKET * channels) {
            let mut packet = Packet {
                at: at + (*index - initial) * 1000 / u64::from(rate),
                index: *index,
                len: chunk.len() / channels,
                mono: [0.; PACKET],
            };
            for (dst, frame) in packet.mono.iter_mut().zip(chunk.chunks_exact(channels)) {
                *dst = frame.iter().map(|x| x.to_sample::<f32>()).sum::<f32>() / channels as f32;
            }
            *index += packet.len as u64;
            if self.queue.force_push(packet).is_some() {
                self.lost.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn open_stream<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    ring: Arc<Ring>,
    clock: Clock,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let rate = config.sample_rate;
    let errors = ring.clone();
    let mut index = 0;
    Ok(device.build_input_stream(
        config,
        move |data: &[T], info| {
            let timing = info.timestamp();
            let age = timing.callback.duration_since(timing.capture).as_millis() as u64;
            let at = clock.now().saturating_sub(age.min(2000));
            ring.capture(data, channels, rate, at, &mut index);
        },
        move |e| match e.kind() {
            cpal::ErrorKind::Xrun => {
                errors.lost.fetch_add(1, Ordering::Relaxed);
            }
            cpal::ErrorKind::RealtimeDenied => {}
            _ => errors.failed.store(true, Ordering::Release),
        },
        None,
    )?)
}

#[derive(Debug)]
pub enum Event {
    Online { rate: u32, channels: u16 },
    Retrying(String),
    Dropped(u64),
}
fn interrupted(failed: bool, idle: Duration) -> bool {
    failed || idle >= Duration::from_secs(2)
}

/// Own the clock and resampler together so that normal capture, disconnect and
/// the final queue drain all preserve the same packet order and loss handling.
struct CaptureDsp {
    rate: u32,
    anchor: Option<(Ms, u64)>,
    expected: u64,
    delivered: u64,
    resampler: Resample,
    framer: Framer,
}

impl CaptureDsp {
    fn new(rate: u32) -> Result<Self> {
        Ok(Self {
            rate,
            anchor: None,
            expected: 0,
            delivered: 0,
            resampler: Resample::new(rate as usize)?,
            framer: Framer::new(0),
        })
    }

    fn packet(&mut self, packet: Packet, emit: &mut impl FnMut(Frame)) -> Result<()> {
        let (at, idx) = self.anchor.unwrap_or((packet.at, packet.index));
        let calculated = at + packet.index.saturating_sub(idx) * 1000 / u64::from(self.rate);
        if self.anchor.is_none()
            || self.expected != packet.index
            || calculated.abs_diff(packet.at) > 80
        {
            let start = if self.anchor.is_some() {
                self.finish(emit)?;
                self.resampler = Resample::new(self.rate as usize)?;
                // Handle a late callback without ever moving backwards in session time.
                packet.at.max(self.framer.next)
            } else {
                packet.at
            };
            self.anchor = Some((start, packet.index));
            self.framer = Framer::new(start);
            self.delivered = 0;
        }
        self.expected = packet.index + packet.len as u64;
        self.resampler.push(&packet.mono[..packet.len], |out| {
            self.delivered += out.len() as u64;
            self.framer.push(out, &mut *emit);
        })
    }

    fn finish(&mut self, emit: &mut impl FnMut(Frame)) -> Result<()> {
        let Some((_, start)) = self.anchor.take() else {
            return Ok(());
        };
        // Feed only enough padding to release the real samples delayed by FFT.
        let rate = u64::from(self.rate);
        let target = ((self.expected - start) * RATE as u64 + rate / 2) / rate;
        while self.delivered < target {
            self.resampler.push(&[0.; 1024], |out| {
                let take = out.len().min((target - self.delivered) as usize);
                self.framer.push(&out[..take], &mut *emit);
                self.delivered += take as u64;
            })?;
        }
        self.framer.flush(emit);
        Ok(())
    }
}

fn until_disconnect(
    id: &str,
    clock: Clock,
    stop: &AtomicBool,
    emit: &mut impl FnMut(Frame),
    status: &mut impl FnMut(Event),
) -> Result<()> {
    let host = cpal::default_host();
    let device = if id.is_empty() {
        host.default_input_device()
    } else {
        host.device_by_id(&id.parse()?)
    }
    .context("Selected microphone is unavailable")?;
    let config = device.default_input_config()?;
    let rate = config.sample_rate();
    let channels = config.channels();
    ensure!(channels > 0, "Input has no channels");
    let ring = Arc::new(Ring::new(256));
    macro_rules! open {
        ($ty:ty) => {
            open_stream::<$ty>(&device, config.clone().into(), ring.clone(), clock)?
        };
    }
    let stream = match config.sample_format() {
        SampleFormat::F32 => open!(f32),
        SampleFormat::F64 => open!(f64),
        SampleFormat::I8 => open!(i8),
        SampleFormat::I16 => open!(i16),
        SampleFormat::I32 => open!(i32),
        SampleFormat::U8 => open!(u8),
        SampleFormat::U16 => open!(u16),
        SampleFormat::U32 => open!(u32),
        format => bail!("Unsupported microphone format {format}"),
    };
    let mut dsp = CaptureDsp::new(rate)?;
    let mut last_packet = Instant::now();
    stream.play()?;
    status(Event::Online { rate, channels });
    let disconnected = loop {
        if stop.load(Ordering::Acquire) {
            break false;
        }
        let dropped = ring.lost.swap(0, Ordering::Relaxed);
        if dropped > 0 {
            status(Event::Dropped(dropped));
        }
        let idle = if ring.queue.is_empty() {
            last_packet.elapsed()
        } else {
            Duration::ZERO
        };
        if interrupted(ring.failed.load(Ordering::Acquire), idle) {
            break true;
        }
        let Some(packet) = ring.queue.pop() else {
            thread::sleep(Duration::from_millis(2));
            continue;
        };
        last_packet = Instant::now();
        dsp.packet(packet, emit)?;
    };
    drop(stream);
    // No producer remains. Preserve queued speech even if the device was lost.
    while let Some(packet) = ring.queue.pop() {
        dsp.packet(packet, emit)?;
    }
    let lost = ring.lost.swap(0, Ordering::Relaxed);
    if lost > 0 {
        status(Event::Dropped(lost));
    }
    dsp.finish(emit)?;
    ensure!(!disconnected, "Microphone disconnected or input stalled");
    Ok(())
}

/// Blocks on the calling audio worker. An explicitly chosen device is never replaced with a different mic.
pub fn run(
    id: &str,
    clock: Clock,
    stop: &AtomicBool,
    mut emit: impl FnMut(Frame),
    mut status: impl FnMut(Event),
) {
    while !stop.load(Ordering::Acquire) {
        match until_disconnect(id, clock, stop, &mut emit, &mut status) {
            Ok(()) => break,
            Err(e) => {
                status(Event::Retrying(format!("{e:#}")));
                for _ in 0..40 {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

pub struct Recorder {
    writer: hound::WavWriter<BufWriter<File>>,
    written: usize,
}
impl Recorder {
    pub fn create(path: &Path) -> Result<Self> {
        let file = File::create_new(path)?;
        let writer = hound::WavWriter::new(
            BufWriter::new(file),
            hound::WavSpec {
                channels: 1,
                sample_rate: RATE as u32,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        Ok(Self { writer, written: 0 })
    }
    pub fn write(&mut self, frame: &Frame) -> Result<()> {
        let target = frame.at as usize * (RATE / 1000);
        // Keep playback aligned when the microphone was temporarily disconnected.
        while self.written < target {
            self.writer.write_sample(0i16)?;
            self.written += 1;
        }
        for &s in frame
            .samples
            .iter()
            .skip(self.written.saturating_sub(target))
        {
            self.writer
                .write_sample((s.clamp(-1., 1.) * i16::MAX as f32).round() as i16)?;
            self.written += 1;
        }
        if samples_ms(self.written) % 5000 < FRAME_MS {
            self.writer.flush()?;
        }
        Ok(())
    }
    pub fn finish(self) -> Result<()> {
        Ok(self.writer.finalize()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resampling_preserves_time_frequency_and_rejects_aliasing() {
        for rate in [8_000, 16_000, 44_100, 48_000, 96_000] {
            let signal = |hz: f32| {
                (0..rate)
                    .map(|i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin())
                    .collect::<Vec<_>>()
            };
            let s = resample(&signal(440.), rate).unwrap();
            assert_eq!(s.len(), RATE);
            let crossings = s.windows(2).filter(|a| a[0] < 0. && a[1] >= 0.).count();
            assert!(crossings.abs_diff(440) <= 1, "{rate}: {crossings}");
            if rate > 16000 {
                let high = resample(&signal(11000.), rate).unwrap();
                assert!(high[100..RATE - 100].iter().all(|x| x.abs() < 0.01));
            }
        }
    }
    #[test]
    fn ring_overflow_drops_oldest_without_blocking() {
        let ring = Ring::new(2);
        let mut index = 0;
        for s in [0.2f32, 0.4, 0.6] {
            ring.capture(&[s, 0.], 2, 48000, 0, &mut index);
        }
        assert_eq!(ring.lost.load(Ordering::Relaxed), 1);
        assert_eq!(ring.queue.pop().unwrap().index, 1);
        assert_eq!(ring.queue.pop().unwrap().mono[0], 0.3);
    }
    #[test]
    fn disconnect_or_stall_reopens_stream() {
        assert!(interrupted(true, Duration::ZERO));
        assert!(interrupted(false, Duration::from_secs(2)));
        assert!(!interrupted(false, Duration::from_millis(40)));
    }
    #[test]
    fn silent_frames_have_timestamps_and_no_voice() {
        let mut f = Framer::new(500);
        let mut frames = Vec::new();
        for _ in 0..10 {
            f.push(&[0.; 160], |x| frames.push(x));
        }
        f.flush(|x| frames.push(x));
        assert_eq!(frames.len(), 7);
        assert_eq!(frames[6].at, 596);
        assert!(frames.iter().all(|x| x.voice < 0.5 && x.rms == 0.));
    }
    #[test]
    fn drain_preserves_partial_callback_after_packet_loss() {
        let ring = Ring::new(4);
        let mut dsp = CaptureDsp::new(48000).unwrap();
        let mut frames = Vec::new();
        let mut emit = |frame| frames.push(frame);
        let mut index = 0;
        ring.capture(&[0.4f32; 1050], 1, 48000, 50, &mut index);
        while let Some(packet) = ring.queue.pop() {
            dsp.packet(packet, &mut emit).unwrap();
        }
        index += 4800;
        ring.capture(&[-0.3f32; 450], 1, 48000, 172, &mut index);
        dsp.packet(ring.queue.pop().unwrap(), &mut emit).unwrap();
        dsp.finish(&mut emit).unwrap();
        dsp.finish(&mut emit).unwrap();
        assert_eq!(
            frames.iter().map(|f| f.at).collect::<Vec<_>>(),
            [50, 66, 172]
        );
        assert!(frames[1].samples[45] > 0.38);
        assert!(frames[1].samples[94..].iter().all(|v| *v == 0.));
        assert!(frames[2].samples[75] < -0.28);
        assert!(frames[2].samples[150..].iter().all(|v| *v == 0.));
    }
    #[test]
    fn backwards_clock_adjustment_never_overlaps_old_audio() {
        let mut dsp = CaptureDsp::new(16000).unwrap();
        let mut timestamps = Vec::new();
        let mut emit = |f: Frame| timestamps.push(f.at);
        for (index, at) in [(0, 700), (256, 600), (512, 616)] {
            dsp.packet(
                Packet {
                    at,
                    index,
                    len: 256,
                    mono: [0.02; PACKET],
                },
                &mut emit,
            )
            .unwrap();
        }
        dsp.finish(&mut emit).unwrap();
        assert_eq!(timestamps, [700, 716, 732]);
    }
    #[test]
    fn wav_conserves_gap() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("test.wav");
        let mut w = Recorder::create(&p).unwrap();
        for at in [0, 32] {
            w.write(&Frame {
                at,
                samples: [0.5; N],
                rms: 0.5,
                voice: 0.,
            })
            .unwrap();
        }
        w.finish().unwrap();
        let s = hound::WavReader::open(p)
            .unwrap()
            .into_samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(s.len(), 3 * N);
        assert!(s[N..2 * N].iter().all(|x| *x == 0));
    }
}
