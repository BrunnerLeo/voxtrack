//! Run against explicitly selected, licensed 16 kHz mono PCM fixtures.
#[path = "../../../benchmarks/wer.rs"]
mod wer;
use anyhow::{Context, Result, ensure};
use common::{Backend, Language, Quality, RATE};
use std::{path::PathBuf, time::Instant};
use transcription::{Recognizer, text};
fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    whisper_rs::install_logging_hooks();
    let mut args = std::env::args_os().skip(1);
    let model = PathBuf::from(args.next().context("model path")?);
    let backend = match args
        .next()
        .context("cpu or vulkan")?
        .to_string_lossy()
        .as_ref()
    {
        "vulkan" => Backend::Accelerated,
        "cpu" => Backend::Cpu,
        _ => anyhow::bail!("cpu or vulkan"),
    };
    let begin = Instant::now();
    let mut rec = Recognizer::load(&model, backend)?;
    ensure!(
        rec.backend() == backend,
        "Requested accelerator is unavailable"
    );
    let load = begin.elapsed().as_millis();
    for path in args {
        let path = PathBuf::from(path);
        let reference = if let Some(root) = std::env::var_os("VOXTRACK_REFERENCE_DIR") {
            let txt = PathBuf::from(root)
                .join(path.file_name().context("Input filename")?)
                .with_extension("txt");
            if txt.try_exists()? {
                Some(std::fs::read_to_string(txt)?)
            } else {
                None
            }
        } else {
            None
        };
        let mut reader = hound::WavReader::open(&path)?;
        ensure!(
            reader.spec().channels == 1 && reader.spec().sample_rate == RATE as u32,
            "16 kHz mono required"
        );
        let samples: Vec<_> = reader
            .samples::<i16>()
            .map(|v| v.map(|x| x as f32 / 32768.))
            .collect::<Result<_, _>>()?;
        for (partial, pass) in [(true, 0), (true, 1), (false, 0), (false, 1), (false, 2)] {
            let d = if partial {
                &samples[..samples.len().min(RATE * 12 / 10)]
            } else {
                &samples
            };
            let t = Instant::now();
            let out = rec.decode(d, 0, Language::Auto, Quality::Balanced, partial)?;
            let took = t.elapsed();
            ensure!(rec.backend() == backend, "Backend changed during benchmark");
            let row = serde_json::json!({"model":model.file_name().unwrap().to_string_lossy(),"fixture":path.file_name().unwrap().to_string_lossy(),"load_ms":load,"backend":rec.label(),"adapter":rec.adapter(),"pass":pass,"partial":partial,"audio_ms":d.len()/16,"wall_ms":took.as_millis(),"rtf":took.as_secs_f64()*RATE as f64/d.len() as f64,"language":out.language,"wer":reference.as_deref().filter(|_|!partial).map(|reference|wer::score(reference,&text(&out.words))),"words":out.words.len(),"last_end_ms":out.words.last().map(|w|w.end)});
            println!("{row}");
        }
    }
    Ok(())
}
