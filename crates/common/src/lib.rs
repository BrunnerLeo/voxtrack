//! Shared timebase and value types. Milliseconds always refer to the current session.
use serde::{Deserialize, Serialize};
use std::time::Instant;

pub const RATE: usize = 16_000;
pub type Ms = u64;
pub type TrackId = u64;
pub type ProfileId = i64;

#[derive(Clone, Copy, Debug)]
pub struct Clock(Instant);

impl Default for Clock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock {
    pub fn now(self) -> Ms {
        self.0.elapsed().as_millis() as Ms
    }
}

pub fn samples_ms(samples: usize) -> Ms {
    samples as u64 * 1000 / RATE as u64
}

pub fn timestamp(ms: Ms) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60
    )
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub start: Ms,
    pub end: Ms,
    pub text: String,
    pub probability: f32,
}

/// Why the recording pipeline withheld a speaker label. Older sessions
/// and manually cleared labels have no recorded reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnassignedReason {
    AudioOnly,
    InsufficientEvidence,
    CompetingSignals,
    WeakActivity,
    Mixed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Speaker {
    pub track: Option<TrackId>,
    pub profile: Option<ProfileId>,
    pub name: String,
    pub confidence: f32,
    pub corrected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unassigned_reason: Option<UnassignedReason>,
}
impl Speaker {
    pub fn unknown() -> Self {
        Self {
            name: "Unknown".into(),
            ..Self::default()
        }
    }
    pub fn unassigned(reason: UnassignedReason) -> Self {
        Self {
            unassigned_reason: Some(reason),
            ..Self::unknown()
        }
    }
    pub fn temporary(track: TrackId) -> Self {
        Self {
            track: Some(track),
            name: format!("Person {track}"),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: Ms,
    pub end: Ms,
    pub speaker: Speaker,
    pub text: String,
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backend {
    #[default]
    Auto,
    Cpu,
    Accelerated,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    Auto,
    German,
    English,
}
impl Language {
    pub fn code(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::German => Some("de"),
            Self::English => Some("en"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Fast,
    #[default]
    Balanced,
    Accurate,
}

/// Match the model token, independent of the driver display name.
pub fn is_radeon_860m(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("radeon")
        && lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|s| s == "860m")
}

/// Provider indices are independent. In particular, Vulkan can list a docked
/// GPU before the integrated Radeon of the target ThinkPad.
pub fn preferred_adapter(devices: &[String]) -> Option<usize> {
    devices
        .iter()
        .position(|name| is_radeon_860m(name))
        .or_else(|| (!devices.is_empty()).then_some(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefer_target_gpu_without_assuming_the_adapter_order() {
        let adapters = [
            "Quadro P400".to_owned(),
            "AMD Radeon(TM) 860M Graphics".to_owned(),
        ];
        assert_eq!(preferred_adapter(&adapters), Some(1));
        assert_eq!(preferred_adapter(&adapters[..1]), Some(0));
        assert_eq!(preferred_adapter(&[]), None);
        assert!(is_radeon_860m("amd radeon 860M"));
        assert!(!is_radeon_860m("Radeon 1860M"));
        assert!(!is_radeon_860m("GeForce 860M"));
        assert!(!is_radeon_860m("Radeon 860M2"));
    }
    #[test]
    fn sample_clock_does_not_accumulate_roundoff() {
        assert_eq!(samples_ms(RATE * 7200), 7_200_000);
        assert_eq!(timestamp(7_201_891), "02:00:01");
        assert_eq!(timestamp(3_599_999), "00:59:59");
    }
}
