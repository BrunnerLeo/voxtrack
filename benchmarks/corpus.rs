//! Evaluate FLEURS with an isolated model. Each utterance starts a fresh VAD,
//! overlap stitcher and window sequence. No microphone, camera, DB, text logs,
//! or sleeps. Partial decodes are omitted because only final words are scored.
#[path = "wer.rs"]
mod wer;

use anyhow::{Context, Result, bail, ensure};
use audio_capture::Framer;
use common::{Backend, Language, Quality, RATE};
use inference::catalog::Library;
use serde_json::json;
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Instant,
};
use transcription::{Recognizer, Stitcher, Window, Windowing, text};

#[derive(Default)]
struct Total {
    reference: u64,
    edits: u64,
    substitutions: u64,
    deletions: u64,
    insertions: u64,
    hypothesis: u64,
    samples: u64,
    decoded: u64,
    matching_language: u64,
    rows: usize,
    skipped_long: usize,
    empty: usize,
    nonpositive_words: usize,
    compute: f64,
}

fn waveform(root: &Path, line: &str) -> Result<(Vec<f32>, String)> {
    let fields = line.split('\t').collect::<Vec<_>>();
    ensure!(fields.len() == 7, "Unexpected metadata layout");
    let file = fields[1];
    ensure!(
        file.strip_suffix(".wav")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())),
        "Unexpected sample path"
    );
    let mut wav = hound::WavReader::open(root.join(file))?;
    let spec = wav.spec();
    ensure!(
        spec.channels == 1
            && spec.sample_rate == RATE as u32
            && spec.sample_format == hound::SampleFormat::Float
            && spec.bits_per_sample == 32
            && wav.duration() <= RATE as u32 * 100,
        "Unexpected WAV format"
    );
    let pcm = wav.samples::<f32>().collect::<Result<Vec<_>, _>>()?;
    ensure!(
        !pcm.is_empty() && pcm.iter().all(|s| s.is_finite()),
        "Invalid PCM"
    );
    Ok((pcm, fields[3].to_owned()))
}

fn windows(pcm: &[f32], quality: Quality) -> Vec<Window> {
    let mut framer = Framer::new(0);
    let mut vad = Windowing::new(quality);
    let mut out = vec![];
    let mut frame = |f| vad.push(f, false, |w| out.push(w));
    framer.push(pcm, &mut frame);
    framer.flush(frame);
    vad.flush(|w| out.push(w));
    out
}

fn main() -> Result<()> {
    transcription::init_logging();
    let mut args = env::args().skip(1);
    let key = args.next().unwrap_or_else(|| "small".into());
    let backend = match args.next().as_deref() {
        Some("cpu") => Backend::Cpu,
        Some("vulkan") => Backend::Accelerated,
        _ => bail!("Choose cpu or vulkan"),
    };
    let mode = args.next().unwrap_or_else(|| "balanced".into());
    let quality = match mode.as_str() {
        "clip" | "balanced" => Quality::Balanced,
        "fast" => Quality::Fast,
        "accurate" => Quality::Accurate,
        _ => bail!("Choose clip, balanced, fast or accurate"),
    };
    let split = args.next().unwrap_or_else(|| "dev".into());
    ensure!(
        matches!(split.as_str(), "dev" | "test"),
        "Choose dev or test"
    );
    let limit: usize = args.next().unwrap_or_else(|| "0".into()).parse()?;
    let fixed = match args.next().as_deref() {
        None | Some("auto") => false,
        Some("fixed") => true,
        _ => bail!("Choose auto or fixed"),
    };
    let lib = Library::new(env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?);
    let root = PathBuf::from(env::var_os("VOXTRACK_FLEURS").context("Set VOXTRACK_FLEURS")?);
    let details = env::var_os("VOXTRACK_CORPUS_DETAILS").is_some();
    let mut rec = Recognizer::load(&lib.verified(&key)?, backend)?;
    ensure!(rec.backend() == backend, "Requested backend unavailable");
    for (locale, expected) in [("de_de", Language::German), ("en_us", Language::English)] {
        let lang = if fixed { expected } else { Language::Auto };
        let meta = fs::read_to_string(root.join(format!("{locale}-{split}.tsv")))?;
        let rows: Vec<_> = meta.lines().collect();
        let n = if limit == 0 {
            rows.len()
        } else {
            limit.min(rows.len())
        };
        let audio = root.join(locale).join(&split);
        let mut total = Total::default();
        let start = Instant::now();
        for i in 0..n {
            let idx = i * rows.len() / n;
            let (pcm, reference) = waveform(&audio, rows[idx])?;
            let candidates = if mode == "clip" {
                if pcm.len() > RATE * 30 {
                    total.skipped_long += 1;
                    continue;
                }
                vec![Window {
                    start: 0,
                    data: pcm.clone(),
                    finalised: true,
                    continues: false,
                }]
            } else {
                windows(&pcm, quality)
            };
            let mut stitched = Stitcher::default();
            let mut words = vec![];
            let mut stats = vec![];
            for win in candidates {
                if win.release() {
                    words.extend(stitched.consume(&win, Vec::new()));
                    continue;
                }
                let t = Instant::now();
                let decoded = rec.decode(&win.data, win.start, lang, quality, false)?;
                total.compute += t.elapsed().as_secs_f64();
                total.decoded += 1;
                total.matching_language +=
                    u64::from(Some(decoded.language.as_str()) == expected.code());
                let raw = decoded.words.len();
                let result = stitched.consume(&win, decoded.words);
                if details {
                    stats.push(json!([
                        win.start,
                        win.end(),
                        decoded.language,
                        raw,
                        result.len(),
                        stitched.pending().len()
                    ]));
                }
                words.extend(result);
            }
            ensure!(rec.backend() == backend, "Backend changed during benchmark");
            ensure!(
                words.windows(2).all(|p| p[0].end <= p[1].start),
                "Timestamp overlap on {locale} row {idx}"
            );
            total.nonpositive_words += words.iter().filter(|w| w.start >= w.end).count();
            let score = wer::score(&reference, &text(&words));
            let count = |key: &str| score[key].as_u64().unwrap();
            total.reference += count("reference");
            total.hypothesis += count("hypothesis");
            total.edits += count("edits");
            total.substitutions += count("substitutions");
            total.insertions += count("insertions");
            total.deletions += count("deletions");
            if details {
                eprintln!(
                    "{}",
                    json!({"locale":locale,"row":idx,"windows":stats,"score":score})
                );
            }
            total.empty += usize::from(words.is_empty());
            total.rows += 1;
            total.samples += pcm.len() as u64;
            if (i + 1) % 25 == 0 {
                eprintln!(
                    "{locale} {mode} {}/{} · {} edits / {} reference words · {:.1}s",
                    i + 1,
                    n,
                    total.edits,
                    total.reference,
                    start.elapsed().as_secs_f64()
                );
            }
        }
        ensure!(total.reference > 0 && total.rows > 0);
        let duration = total.samples as f64 / RATE as f64;
        println!(
            "{}",
            json!({
                "corpus":"google/fleurs","locale":locale,"split":split,"mode":mode,"fixed_language":fixed,"model":key,
                "backend":rec.label(),"adapter":rec.adapter(),"rows":total.rows,"skipped_long":total.skipped_long,"empty":total.empty,
                "decodes":total.decoded,"language_hits":total.matching_language,"audio_s":duration,
                "decode_s":total.compute,"wall_s":start.elapsed().as_secs_f64(),"decode_rtf":total.compute/duration,
                "nonpositive_words":total.nonpositive_words,"reference":total.reference,"hypothesis":total.hypothesis,
                "deletions":total.deletions,"insertions":total.insertions,"substitutions":total.substitutions,
                "edits":total.edits,"wer":total.edits as f64/total.reference as f64
            })
        );
    }
    Ok(())
}
