//! Evaluate two-input Light-ASD on an explicit 25 Hz RGB24/PCM pair.
use active_speaker::{Classifier, Crops, SAMPLES};
use anyhow::{Context, Result, ensure};
use common::Backend;
use face_tracking::Detector;
use inference::{catalog::Library, environment};
use std::{fs::File, io::Read, path::PathBuf, time::Instant};
use video_capture::Frame;

fn main() -> Result<()> {
    let lib = Library::new(std::env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
    let path = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("fixture path (without extension)")?,
    );
    let env = environment()?;
    let mut reader = hound::WavReader::open(path.with_extension("wav"))?;
    let audio: Vec<f32> = reader
        .samples::<i16>()
        .map(|x| x.map(|s| s as f32 / 32768.))
        .collect::<Result<_, _>>()?;
    let mut input = File::open(path.with_extension("rgb"))?;
    let mut detector = Detector::load(&env, &lib.verified("yunet")?, Backend::Cpu)?;
    let mut models = [
        Classifier::load(&env, &lib.verified("light-asd")?, Backend::Cpu)?,
        Classifier::load(&env, &lib.verified("light-asd")?, Backend::Accelerated)?,
    ];
    let mut crops = Crops::default();
    let mut tested = 0;
    let mut detected = 0;
    let mut diff = 0f32;
    let mut audio_delta = 0f32;
    let mut visual_delta = 0f32;
    let mut times = [Vec::new(), Vec::new()];
    let mut previous = None;
    let mut matched = Vec::new();
    for i in 0..(audio.len() / 640) {
        let mut rgb = vec![0; 640 * 360 * 3];
        input.read_exact(&mut rgb)?;
        let frame = Frame::from_rgb(i as u64 * 40, 640, 360, rgb)?;
        if let Some(face) = detector.detect(&frame, 0.70)?.first() {
            crops.push(&frame, face.rect);
            detected += 1;
        }
        if i < 25 || i % 10 != 5 {
            continue;
        }
        let start = (i - 25) as u64 * 40;
        let sample = start as usize * 16;
        if sample + SAMPLES > audio.len() {
            break;
        }
        let mut reference = None;
        for (j, model) in models.iter_mut().enumerate() {
            let now = Instant::now();
            model.set_audio(&audio[sample..sample + SAMPLES])?;
            let Some(scores) = model.predict(start, &crops)? else {
                continue;
            };
            times[j].push(now.elapsed().as_secs_f32() * 1000.);
            if j == 0 {
                let score = scores.iter().sum::<f32>() / 25.;
                matched.push(score);
                reference = Some(scores);
                tested += 1;
                if let Some(prior) = previous.as_ref() {
                    let control = model.predict(0, prior)?.unwrap();
                    visual_delta += control
                        .iter()
                        .zip(scores)
                        .map(|(a, b)| (a - b).abs())
                        .sum::<f32>()
                        / 25.;
                }
                model.set_audio(&[0.; SAMPLES])?;
                let silence = model.predict(start, &crops)?.unwrap();
                audio_delta += silence
                    .iter()
                    .zip(scores)
                    .map(|(a, b)| (a - b).abs())
                    .sum::<f32>()
                    / 25.;
            } else if let Some(a) = reference {
                for (p, q) in a.iter().zip(scores) {
                    diff = diff.max((p - q).abs());
                }
            }
        }
        if previous.is_none() && reference.is_some() {
            let mut other = Crops::default();
            let solid = vec![128; 32 * 32 * 3];
            for t in 0..25 {
                other.push(
                    &Frame::from_rgb(t * 40, 32, 32, solid.clone())?,
                    face_tracking::Rect {
                        x: 2.,
                        y: 1.,
                        w: 24.,
                        h: 24.,
                    },
                );
            }
            previous = Some(other);
        }
    }
    println!("Detected {detected} frames, {tested} AV windows");
    ensure!(tested > 0, "No matched samples");
    for (m, t) in models.iter().zip(&times) {
        println!(
            "{} {:.2} ms warm mean",
            m.label(),
            t.iter().skip(1).sum::<f32>() / (t.len() - 1).max(1) as f32
        );
    }
    println!(
        "max provider diff {diff:.6}, audio intervention mean abs change {:.4}, video intervention {:.4}, mean aligned score {:.4}",
        audio_delta / tested as f32,
        visual_delta / (tested - 1).max(1) as f32,
        matched.iter().sum::<f32>() / tested as f32
    );
    ensure!(
        diff < 0.04 && audio_delta > 0.001 && visual_delta > 0.001,
        "Check classifier inputs or provider parity"
    );
    Ok(())
}
