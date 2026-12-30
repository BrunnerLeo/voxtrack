use anyhow::{Context, Result, ensure};
use common::Backend;
use face_recognition::Encoder;
use face_tracking::Detector;
use inference::{catalog::Library, environment};
use std::time::Instant;
use video_capture::Frame;
fn main() -> Result<()> {
    let lib = Library::new(std::env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
    let env = environment()?;
    let image = image::open(std::env::args_os().nth(1).context("licensed image path")?)?.to_rgb8();
    let frame = Frame::from_rgb(
        0,
        image.width() as usize,
        image.height() as usize,
        image.into_raw(),
    )?;
    let mut detector = Detector::load(&env, &lib.verified("yunet")?, Backend::Cpu)?;
    let face = detector
        .detect(&frame, 0.72)?
        .into_iter()
        .next()
        .context("No face in test image")?;
    let mut reference = None;
    for provider in [Backend::Cpu, Backend::Accelerated] {
        let mut model = Encoder::load(&env, &lib.verified("sface")?, provider)?;
        let vector = model.embed(&frame, &face)?;
        ensure!(vector.valid(), "Invalid embedding");
        let similarity = vector.cosine(reference.get_or_insert(vector.clone()));
        ensure!(similarity > 0.99, "Provider mismatch");
        let start = Instant::now();
        for _ in 0..20 {
            let _ = model.embed(&frame, &face)?;
        }
        println!(
            "{} cross-provider similarity {similarity:.5}, mean {:.2} ms",
            model.label(),
            start.elapsed().as_secs_f32() * 1000. / 20.
        );
    }
    Ok(())
}
