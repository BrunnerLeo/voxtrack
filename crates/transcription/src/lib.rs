//! Streaming VAD windows, persistent Whisper state, timestamped UTF-8 words and overlap repair.
mod window;
use anyhow::{Context, Result, ensure};
use common::{Backend, Language, Ms, Quality, RATE, Word, samples_ms};
use std::path::{Path, PathBuf};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};
pub use window::{Stitcher, Window, Windowing};

pub fn devices() -> Vec<String> {
    #[cfg(feature = "vulkan")]
    {
        whisper_rs::vulkan::list_devices()
            .into_iter()
            .map(|d| d.name)
            .collect()
    }
    #[cfg(not(feature = "vulkan"))]
    {
        Vec::new()
    }
}

pub struct Recognizer {
    state: WhisperState,
    eot: i32,
    backend: Backend,
    adapter: Option<String>,
    path: PathBuf,
    threads: i32,
}
pub struct Decoded {
    pub words: Vec<Word>,
    pub language: String,
}

impl Recognizer {
    pub fn load(path: &Path, preference: Backend) -> Result<Self> {
        ensure!(
            path.is_file(),
            "Install the selected Whisper model in Models"
        );
        if preference != Backend::Cpu {
            let available = devices();
            if let Some(i) = common::preferred_adapter(&available) {
                match Self::open(path, Some((i, available[i].clone()))) {
                    Ok(m) => return Ok(m),
                    Err(e) => tracing::warn!(error=%e,"Vulkan initialization failed, using CPU"),
                }
            }
        }
        Self::open(path, None)
    }
    fn open(path: &Path, device: Option<(usize, String)>) -> Result<Self> {
        let gpu = device.is_some();
        let mut p = WhisperContextParameters::default();
        p.use_gpu(gpu);
        if let Some((id, _)) = &device {
            p.gpu_device(i32::try_from(*id)?);
        }
        p.flash_attn(true);
        let ctx =
            WhisperContext::new_with_params(path, p).context("Open multilingual GGML model")?;
        let eot = ctx.token_eot();
        let state = ctx.create_state().context("Allocate Whisper state")?;
        let threads = std::thread::available_parallelism()
            .map_or(4, |p| p.get().div_ceil(2).clamp(1, 6)) as i32;
        Ok(Self {
            state,
            eot,
            backend: if gpu {
                Backend::Accelerated
            } else {
                Backend::Cpu
            },
            adapter: device.map(|(_, name)| name),
            path: path.to_owned(),
            threads,
        })
    }
    pub fn adapter(&self) -> Option<&str> {
        self.adapter.as_deref()
    }
    pub fn backend(&self) -> Backend {
        self.backend
    }
    pub fn label(&self) -> &'static str {
        if self.backend == Backend::Accelerated {
            "Vulkan"
        } else {
            "CPU"
        }
    }
    pub fn decode(
        &mut self,
        audio: &[f32],
        at: Ms,
        language: Language,
        quality: Quality,
        partial: bool,
    ) -> Result<Decoded> {
        ensure!(
            !audio.is_empty() && audio.len() <= RATE * 30,
            "Whisper windows must contain up to 30 seconds of audio"
        );
        let mut padded;
        let data = if audio.len() < RATE {
            padded = audio.to_vec();
            padded.resize(RATE, 0.);
            &padded[..]
        } else {
            audio
        };
        if let Err(e) = self.decode_inner(data, language, quality, partial) {
            if self.backend == Backend::Cpu {
                return Err(e);
            }
            tracing::warn!(error=%e,"Vulkan decode failed, retrying on CPU");
            *self = Self::open(&self.path, None)?;
            self.decode_inner(data, language, quality, partial)?;
        }
        let lang = whisper_rs::get_lang_str(self.state.full_lang_id_from_state()).unwrap_or("und");
        let mut words = Vec::new();
        let limit = samples_ms(audio.len());
        for segment in self.state.as_iter() {
            if segment.no_speech_probability() > 0.92 {
                continue;
            }
            let mut pieces = Vec::new();
            for i in 0..segment.n_tokens() {
                let Some(t) = segment.get_token(i) else {
                    continue;
                };
                if t.token_id() >= self.eot {
                    continue;
                }
                let tok = t.token_data();
                pieces.push(Piece {
                    bytes: t.to_bytes()?.to_vec(),
                    t0: tok.t0,
                    t1: tok.t1,
                    p: tok.p,
                });
            }
            collect_words(
                &mut words,
                at,
                limit,
                segment.start_timestamp(),
                segment.end_timestamp(),
                pieces,
            );
        }
        window::fit_times(&mut words, at, at + limit);
        Ok(Decoded {
            words,
            language: lang.into(),
        })
    }
    fn decode_inner(
        &mut self,
        audio: &[f32],
        language: Language,
        quality: Quality,
        partial: bool,
    ) -> Result<()> {
        let strategy = if quality == Quality::Accurate && !partial {
            SamplingStrategy::BeamSearch {
                beam_size: 4,
                patience: -1.,
            }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut p = FullParams::new(strategy);
        p.set_language(language.code());
        p.set_translate(false);
        p.set_n_threads(self.threads);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_token_timestamps(true);
        p.set_no_context(true);
        p.set_suppress_nst(true);
        p.set_temperature_inc(0.);
        // Shortened encoder context is suitable for provisional text only.
        // Final lines in every mode use Whisper's full audio context.
        if partial {
            let needed = audio.len().div_ceil(320);
            p.set_audio_ctx((needed + 150).next_multiple_of(64).clamp(256, 1500) as i32);
        }
        self.state.full(p, audio).context("Whisper inference")?;
        Ok(())
    }
}

struct Piece {
    bytes: Vec<u8>,
    t0: i64,
    t1: i64,
    p: f32,
}
fn collect_words(
    words: &mut Vec<Word>,
    offset: Ms,
    limit: Ms,
    start: i64,
    end: i64,
    pieces: Vec<Piece>,
) {
    let ms = |t: i64| (t.max(0) as Ms * 10).min(limit);
    let s = ms(start);
    let e = ms(end).max(s);
    // Whisper BPE tokens can split a UTF-8 code point. Decode only after joining bytes.
    let mut grouped: Vec<Piece> = Vec::new();
    for piece in pieces {
        if let Some(last) = grouped.last_mut()
            && !piece.bytes.first().is_some_and(u8::is_ascii_whitespace)
        {
            last.bytes.extend(piece.bytes);
            last.t1 = last.t1.max(piece.t1);
            last.p = last.p.min(piece.p);
        } else {
            grouped.push(piece);
        }
    }
    let count = grouped.len() as Ms;
    for (i, word) in grouped.into_iter().enumerate() {
        let text = String::from_utf8_lossy(&word.bytes).trim().to_owned();
        if text.is_empty() {
            continue;
        }
        let (a, b) = if word.t0 >= 0 && word.t1 > word.t0 {
            (ms(word.t0), ms(word.t1))
        } else {
            (
                s + (e - s) * i as Ms / count,
                s + (e - s) * (i as Ms + 1) / count,
            )
        };
        let start = (a + offset)
            .max(words.last().map_or(offset, |w| w.end))
            .min(offset + limit);
        let end = (b + offset).max(start + 1).min(offset + limit);
        words.push(Word {
            start,
            end,
            text,
            probability: word.p.clamp(0., 1.),
        });
    }
}
pub fn text(words: &[Word]) -> String {
    words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn init_logging() {
    whisper_rs::install_logging_hooks();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_subwords_and_timestamps() {
        let mut w = vec![];
        let pieces = [
            b" Gr\xc3".to_vec(),
            b"\xbc\xc3\x9fe".to_vec(),
            b"!".to_vec(),
            b" Ja.".to_vec(),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, bytes)| Piece {
            bytes,
            t0: i as i64 * 5,
            t1: (i + 1) as i64 * 5,
            p: 0.9,
        })
        .collect();
        collect_words(&mut w, 5_000, 1_000, 0, 20, pieces);
        assert_eq!(text(&w), "Grüße! Ja.");
        assert_eq!((w[0].start, w[0].end, w[1].end), (5000, 5150, 5200));
    }
}
