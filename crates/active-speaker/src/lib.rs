//! Timestamp-aligned audio and video for the licensed Light-ASD audiovisual model.
mod mfcc;
mod timing;
use anyhow::{Result, ensure};
use audio_capture::Frame as Audio;
use common::{Backend, Ms};
use face_tracking::Rect;
use inference::{
    Model,
    ort::{self, environment::Environment, value::TensorRef},
};
pub use mfcc::Mfcc;
use std::{collections::VecDeque, path::Path};
pub use timing::Synchrony;
use video_capture::Frame;

pub const SAMPLES: usize = 16_240;
pub const FRAMES: usize = 25;
pub const SIDE: usize = 112;
const PLANE: usize = SIDE * SIDE;
pub const VIDEO: usize = FRAMES * PLANE;
pub const PERIOD: Ms = 40;

pub struct AudioTape {
    frames: VecDeque<Audio>,
}
impl Default for AudioTape {
    fn default() -> Self {
        Self {
            frames: VecDeque::with_capacity(384),
        }
    }
}
impl AudioTape {
    pub fn push(&mut self, frame: Audio) {
        if self
            .frames
            .back()
            .is_some_and(|x| x.end().abs_diff(frame.at) > 32)
        {
            self.frames.clear();
        }
        if self.frames.len() == 384 {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }
    pub fn end(&self) -> Ms {
        self.frames.back().map_or(0, Audio::end)
    }
    /// Include 15 ms extra audio for the last analysis frame.
    pub fn read(&self, start: Ms, out: &mut [f32]) -> Option<[f32; FRAMES]> {
        if out.len() != SAMPLES || self.end() < start + 1015 || self.frames.front()?.at > start {
            return None;
        }
        let mut voice = [0f32; FRAMES];
        let mut written = 0;
        out.fill(0.);
        for frame in &self.frames {
            if frame.end() <= start {
                continue;
            }
            if frame.at >= start + 1015 {
                break;
            }
            let offset = (frame.at.saturating_sub(start) * 16) as usize;
            let from = (start.saturating_sub(frame.at) * 16) as usize;
            let n = (SAMPLES - offset).min(frame.samples.len() - from);
            out[offset..offset + n].copy_from_slice(&frame.samples[from..from + n]);
            written += n;
            let slot = (offset / 640).min(FRAMES - 1);
            voice[slot] = voice[slot].max(frame.speech_probability());
        }
        (written >= SAMPLES - 256).then_some(voice)
    }
}

/// Keep only grayscale AV crops in RAM, with no facial images on disk.
#[derive(Clone, Default)]
pub struct Crops {
    frames: VecDeque<(Ms, std::sync::Arc<Vec<u8>>)>,
}
impl Crops {
    pub fn push(&mut self, source: &Frame, rect: Rect) {
        if self.frames.back().is_some_and(|(at, _)| source.at <= *at) {
            return;
        }
        if self
            .frames
            .back()
            .is_some_and(|(at, _)| source.at - *at > 180)
        {
            self.frames.clear();
        }
        let mut pixels = if self.frames.len() >= 60
            || self
                .frames
                .front()
                .is_some_and(|(at, _)| source.at - *at > 1500)
        {
            std::sync::Arc::try_unwrap(self.frames.pop_front().unwrap().1)
                .unwrap_or_else(|_| vec![0; PLANE])
        } else {
            vec![0; PLANE]
        };
        let [cx, cy] = rect.center();
        // Equivalent to the reference 1.4x shifted context crop, then center 112 of 224.
        let size = rect.w.max(rect.h);
        let step = 0.7 * size / SIDE as f32;
        let y0 = cy - 0.15 * size;
        let x0 = cx - 0.35 * size;
        for (i, p) in pixels.iter_mut().enumerate() {
            let x = x0 + (i % SIDE) as f32 * step;
            let y = y0 + (i / SIDE) as f32 * step;
            let [r, g, b] = source.sample(x, y, 110.);
            *p = (0.299 * r + 0.587 * g + 0.114 * b).round() as u8;
        }
        self.frames
            .push_back((source.at, std::sync::Arc::new(pixels)));
    }
    pub fn sample(&self, start: Ms, out: &mut [f32]) -> bool {
        if out.len() != VIDEO || self.frames.len() < 8 {
            return false;
        }
        let mut index = 0;
        let mut good = 0;
        for (i, dst) in out.as_chunks_mut::<PLANE>().0.iter_mut().enumerate() {
            let target = start + i as Ms * PERIOD + PERIOD / 2;
            while index + 1 < self.frames.len()
                && self.frames[index + 1].0.abs_diff(target) < self.frames[index].0.abs_diff(target)
            {
                index += 1;
            }
            let (at, pixels) = &self.frames[index];
            if at.abs_diff(target) <= 70 {
                good += 1;
            }
            if at.abs_diff(target) > 280 {
                return false;
            }
            for (d, s) in dst.iter_mut().zip(pixels.iter()) {
                *d = *s as f32;
            }
        }
        good >= 19
    }
}

pub struct Prediction {
    pub scores: [f32; FRAMES],
    pub synchrony: Option<Synchrony>,
}

pub struct Classifier {
    model: Model,
    mfcc: Mfcc,
    audio: [f32; 1300],
    video: Vec<f32>,
}
impl Classifier {
    pub fn load(env: &Environment, path: &Path, provider: Backend) -> Result<Self> {
        Ok(Self {
            model: Model::load(env, path, provider)?,
            mfcc: Mfcc::default(),
            audio: [0.; 1300],
            video: vec![0.; VIDEO],
        })
    }
    pub fn adapter(&self) -> Option<&str> {
        self.model.adapter()
    }
    pub fn label(&self) -> &'static str {
        self.model.label()
    }
    pub fn set_audio(&mut self, audio: &[f32]) -> Result<()> {
        ensure!(
            audio.len() == SAMPLES,
            "Audio window must contain 16240 samples"
        );
        self.mfcc.compute(audio, &mut self.audio);
        Ok(())
    }
    pub fn predict(&mut self, start: Ms, crops: &Crops) -> Result<Option<[f32; FRAMES]>> {
        Ok(self.predict_track(start, crops, false)?.map(|p| p.scores))
    }
    pub fn predict_track(
        &mut self,
        start: Ms,
        crops: &Crops,
        compare: bool,
    ) -> Result<Option<Prediction>> {
        if !crops.sample(start, &mut self.video) {
            return Ok(None);
        }
        let audio = &self.audio;
        let video = &self.video[..];
        self.model.run(|session| {
            let a = TensorRef::from_array_view(([1usize, 100, 13], &audio[..]))?;
            let v = TensorRef::from_array_view(([1usize, FRAMES, SIDE, SIDE], video))?;
            let out = session.run(ort::inputs![a, v])?;
            let scores = out[0].try_extract_tensor::<f32>()?.1;
            ensure!(
                scores.len() == FRAMES && scores.iter().all(|p| (0.0..=1.0).contains(p)),
                "Invalid Light-ASD output"
            );
            let synchrony = if compare {
                timing::estimate(audio, video)
            } else {
                None
            };
            Ok(Some(Prediction {
                scores: std::array::from_fn(|i| scores[i]),
                synchrony,
            }))
        })
    }
}

/// Require voice in a local ±80 ms neighborhood and at least five consecutive
/// plausible audiovisual frames (200 ms). Retain scores below threshold as uncertainty.
pub fn smooth(scores: &[f32; FRAMES], voice: &[f32; FRAMES]) -> [f32; FRAMES] {
    let mut p = [0f32; FRAMES];
    for (i, probability) in p.iter_mut().enumerate() {
        let range = i.saturating_sub(2)..(i + 3).min(FRAMES);
        if voice[range.clone()].iter().any(|v| *v >= 0.5) {
            *probability = scores[range.clone()].iter().sum::<f32>() / range.len() as f32;
        }
    }
    let mut run = 0;
    for i in 0..=FRAMES {
        if i < FRAMES && p[i] >= 0.55 {
            run += 1;
        } else {
            if run < 5 {
                for x in &mut p[i - run..i] {
                    *x = x.min(0.54);
                }
            }
            run = 0;
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silent_mouth_and_short_spike_are_not_speech() {
        assert_eq!(smooth(&[1.; 25], &[0.; 25]), [0.; 25]);
        let mut spike = [0.; 25];
        spike[4] = 1.;
        assert!(smooth(&spike, &[1.; 25]).iter().all(|s| *s < 0.6));
        assert!(smooth(&[0.95; 25], &[0.8; 25]).iter().all(|s| *s > 0.9));
    }
    #[test]
    fn aligns_arbitrary_audio_boundaries_and_detects_gaps() {
        let mut tape = AudioTape::default();
        for i in 0..75 {
            tape.push(Audio {
                at: i * 16,
                samples: [i as f32; 256],
                voice: 0.9,
                rms: 0.4,
            });
        }
        let mut out = vec![0.; SAMPLES];
        assert!(tape.read(37, &mut out).is_some());
        assert_eq!((out[0], out[175], out[176]), (2., 2., 3.));
        tape.push(Audio {
            at: 2400,
            samples: [0.; 256],
            voice: 0.,
            rms: 0.,
        });
        assert!(tape.read(37, &mut out).is_none());
    }
    #[test]
    fn quiet_speech_and_digital_silence_match_the_audio_gate() {
        for (rms, expected) in [(0.0003, 0.9), (0., 0.)] {
            let mut tape = AudioTape::default();
            for i in 0..65 {
                tape.push(Audio {
                    at: i * 16,
                    samples: [rms; 256],
                    voice: 0.9,
                    rms,
                });
            }
            let mut out = vec![0.; SAMPLES];
            let voice = tape.read(0, &mut out).unwrap();
            assert!(voice.iter().all(|v| *v == expected));
        }
    }
    #[test]
    fn crops_sample_30hz_to_25hz_and_expire() {
        let mut crops = Crops::default();
        for i in 0..32 {
            let f = Frame::from_rgb(i * 33, 8, 8, vec![i as u8; 192]).unwrap();
            crops.push(
                &f,
                Rect {
                    x: 0.,
                    y: 0.,
                    w: 6.,
                    h: 6.,
                },
            );
        }
        let mut out = vec![0.; VIDEO];
        assert!(crops.sample(0, &mut out));
        assert!(!crops.sample(1000, &mut out));
    }
}
