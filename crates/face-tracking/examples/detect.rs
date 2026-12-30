use anyhow::{Context, Result, ensure};
use common::Backend;
use face_tracking::Detector;
use inference::{catalog::Library, environment};
use std::time::Instant;
use video_capture::Frame;
fn main() -> Result<()> {
    let lib = Library::new(std::env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
    let path = lib.verified("yunet")?;
    let image = image::open(std::env::args_os().nth(1).context("licensed image path")?)?.to_rgb8();
    let frame = Frame::from_rgb(
        0,
        image.width() as usize,
        image.height() as usize,
        image.into_raw(),
    )?;
    let env = environment()?;
    for provider in [Backend::Cpu, Backend::Accelerated] {
        let mut detector = Detector::load(&env, &path, provider)?;
        let faces = detector.detect(&frame, 0.72)?;
        ensure!(!faces.is_empty(), "No face in test image");
        let start = Instant::now();
        for _ in 0..15 {
            let _ = detector.detect(&frame, 0.72)?;
        }
        println!(
            "{} {} faces, top score {:.4}, mean {:.2} ms",
            detector.label(),
            faces.len(),
            faces[0].score,
            start.elapsed().as_secs_f32() * 1000. / 15.
        );
    }
    Ok(())
}
