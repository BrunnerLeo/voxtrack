use super::Session;
use anyhow::Result;
use common::{Ms, Segment, timestamp};
use serde::Serialize;
use std::{fmt::Write as _, io::Write, path::Path};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Text,
    Markdown,
    Json,
    Csv,
    Srt,
    Vtt,
}
impl Format {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Markdown,
        Self::Json,
        Self::Csv,
        Self::Srt,
        Self::Vtt,
    ];
    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Markdown => "md",
            Self::Json => "json",
            Self::Csv => "csv",
            Self::Srt => "srt",
            Self::Vtt => "vtt",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "Plain text",
            Self::Markdown => "Markdown",
            Self::Json => "JSON",
            Self::Csv => "CSV",
            Self::Srt => "SubRip",
            Self::Vtt => "WebVTT",
        }
    }
}
fn time(ms: Ms, sep: char) -> String {
    format!("{}{sep}{:03}", timestamp(ms), ms % 1000)
}
fn safe_cell(s: &str) -> String {
    if s.trim_start().starts_with(['=', '+', '-', '@']) || s.starts_with(['\t', '\n', '\r']) {
        format!("'{s}")
    } else {
        s.to_owned()
    }
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn markdown(s: &str) -> String {
    let mut out = String::new();
    for c in escape(s).chars() {
        if "\\[]*_~`#|!".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
pub fn render(format: Format, session: &Session, segments: &[Segment]) -> Result<Vec<u8>> {
    match format {
        Format::Json => {
            #[derive(Serialize)]
            struct Doc<'a> {
                version: u8,
                session: &'a Session,
                segments: &'a [Segment],
            }
            return Ok(serde_json::to_vec_pretty(&Doc {
                version: 1,
                session,
                segments,
            })?);
        }
        Format::Csv => {
            let mut writer = csv::Writer::from_writer(Vec::new());
            writer.write_record(["start", "end", "speaker", "track", "profile", "text"])?;
            for s in segments {
                writer.write_record([
                    time(s.start, '.'),
                    time(s.end, '.'),
                    safe_cell(&s.speaker.name),
                    s.speaker.track.map(|v| v.to_string()).unwrap_or_default(),
                    s.speaker.profile.map(|v| v.to_string()).unwrap_or_default(),
                    safe_cell(&s.text),
                ])?;
            }
            writer.flush()?;
            return Ok(writer.into_inner()?);
        }
        _ => {}
    }
    let mut out = String::new();
    if format == Format::Vtt {
        out.push_str("WEBVTT\n\n");
    }
    if format == Format::Markdown {
        writeln!(out, "# {}\n", session.label())?;
    }
    for (i, s) in segments.iter().enumerate() {
        let name = &s.speaker.name;
        let text = s.text.replace(['\n', '\r'], " ");
        match format {
            Format::Text => writeln!(
                out,
                "[{} – {}] {name}: {text}",
                time(s.start, '.'),
                time(s.end, '.')
            )?,
            Format::Markdown => writeln!(
                out,
                "`{} – {}` **{}**  {}\n",
                time(s.start, '.'),
                time(s.end, '.'),
                markdown(name),
                markdown(&text)
            )?,
            Format::Srt | Format::Vtt => {
                let sep = if format == Format::Srt { ',' } else { '.' };
                writeln!(
                    out,
                    "{}\n{} --> {}",
                    i + 1,
                    time(s.start, sep),
                    time(s.end.max(s.start + 1), sep)
                )?;
                if format == Format::Vtt {
                    writeln!(
                        out,
                        "<v {}>{}: {}</v>\n",
                        escape(name),
                        escape(name),
                        escape(&text)
                    )?;
                } else {
                    writeln!(out, "{}: {}\n", escape(name), escape(&text))?;
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(out.into_bytes())
}
pub fn write(path: &Path, format: Format, session: &Session, segments: &[Segment]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(&render(format, session, segments)?)?;
    tmp.as_file_mut().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use common::Speaker;
    #[test]
    fn six_formats_preserve_unicode_times_and_names() {
        let session = Session {
            id: 4,
            started: 3,
            duration_ms: 5100,
            count: 1,
            recorded: false,
            finished: true,
            capture: Some(crate::CaptureReport {
                microphone_outages: 1,
                ..Default::default()
            }),
        };
        let segments = [Segment {
            start: 1020,
            end: 4056,
            text: "Grüße, \"ja\" <ok>".into(),
            speaker: Speaker {
                name: "Jörg".into(),
                ..Default::default()
            },
            words: vec![],
        }];
        for format in Format::ALL {
            let s = String::from_utf8(render(format, &session, &segments).unwrap()).unwrap();
            assert!(s.contains("Jörg") && s.contains("Grüße"));
            match format {
                Format::Srt => assert!(s.starts_with("1\n00:00:01,020 --> 00:00:04,056\nJörg")),
                Format::Vtt => assert!(
                    s.starts_with("WEBVTT\n\n1\n00:00:01.020 --> 00:00:04.056")
                        && s.contains("&lt;ok&gt;")
                ),
                Format::Json => {
                    let v: serde_json::Value = serde_json::from_str(&s).unwrap();
                    assert_eq!(v["segments"][0]["end"], 4056);
                    assert_eq!(v["session"]["capture"]["microphone_outages"], 1);
                }
                Format::Csv => {
                    let row = csv::Reader::from_reader(s.as_bytes())
                        .records()
                        .next()
                        .unwrap()
                        .unwrap();
                    assert_eq!(&row[5], segments[0].text);
                }
                _ => assert!(s.contains("00:00:01.020") && s.contains("00:00:04.056")),
            }
        }
        assert_eq!(safe_cell("=SUM(1,2)"), "'=SUM(1,2)");
    }
}
