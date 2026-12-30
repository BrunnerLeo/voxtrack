//! Word attribution is independent of decoder windows and wall-clock completion order.
//! All observations are indexed by the shared monotonic capture clock.
use common::{Ms, ProfileId, Segment, Speaker, TrackId, Word};
use std::collections::{BTreeMap, HashMap};

pub const SPEAKING: f32 = 0.70;
pub const UNCERTAIN: f32 = 0.38;
/// When the runner-up reaches the uncertain band, require a lead at
/// least as wide as the band before committing a single speaker.
pub const MARGIN: f32 = SPEAKING - UNCERTAIN;
const TICK: Ms = 40;
const HISTORY: Ms = 180_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub profile: Option<ProfileId>,
    pub name: String,
    /// Set only when the user explicitly named this track.
    pub manual: bool,
}
#[derive(Clone, Debug)]
pub struct Signal {
    pub track: TrackId,
    pub identity: Option<Identity>,
    pub probability: f32,
    pub ambiguous: bool,
}
impl Signal {
    pub fn label(&self) -> String {
        self.identity
            .as_ref()
            .map(|identity| identity.name.clone())
            .unwrap_or_else(|| format!("Person {}", self.track))
    }
}
#[derive(Clone, Default)]
pub struct Observation {
    pub at: Ms,
    pub voice: bool,
    /// True only when the camera and detector were working and all visible
    /// faces had usable AV samples. Missing evidence is never off-camera evidence.
    pub complete: bool,
    pub faces: Vec<Signal>,
    /// Prefer the middle of an overlapping model context to its edges.
    pub context: u8,
}
impl Observation {
    pub fn active(&self) -> impl Iterator<Item = &Signal> {
        self.faces
            .iter()
            .filter(|s| self.voice && !s.ambiguous && s.probability >= SPEAKING)
    }
}
#[derive(Default)]
pub struct Timeline {
    observations: BTreeMap<Ms, Observation>,
}
#[derive(Default)]
struct Votes {
    sum: f32,
    positive: usize,
    seen: usize,
    identified: usize,
    identity: Option<Identity>,
    conflict: bool,
}
impl Timeline {
    pub fn insert(&mut self, obs: Observation) {
        let key = (obs.at + TICK / 2) / TICK * TICK;
        if self
            .observations
            .get(&key)
            .is_none_or(|old| (obs.complete, obs.context) >= (old.complete, old.context))
        {
            self.observations.insert(key, obs);
        }
        let cutoff = self
            .observations
            .last_key_value()
            .map_or(0, |(at, _)| at.saturating_sub(HISTORY));
        while self
            .observations
            .first_key_value()
            .is_some_and(|(at, _)| *at < cutoff)
        {
            self.observations.pop_first();
        }
    }
    pub fn latest(&self) -> Option<&Observation> {
        self.observations.last_key_value().map(|x| x.1)
    }
    pub fn len(&self) -> usize {
        self.observations.len()
    }
    pub fn is_empty(&self) -> bool {
        self.observations.is_empty()
    }

    pub fn attribute(&self, start: Ms, end: Ms) -> Speaker {
        let mut votes: HashMap<TrackId, Votes> = HashMap::new();
        let mut voiced = 0;
        let mut off_camera = 0;
        let mut simultaneous = 0;
        let from = start.saturating_sub(80);
        let to = end.max(start) + 80;
        for (_, obs) in self.observations.range(from..=to) {
            if !obs.voice {
                continue;
            }
            voiced += 1;
            if obs.complete
                && obs
                    .faces
                    .iter()
                    .all(|f| !f.ambiguous && f.probability < 0.24)
            {
                off_camera += 1;
            }
            if obs.active().count() > 1 {
                simultaneous += 1;
            }
            // If evaluation had to skip a face, it could also be speaking.
            if !obs.complete {
                continue;
            }
            for face in &obs.faces {
                if face.ambiguous || !face.probability.is_finite() {
                    continue;
                }
                let v = votes.entry(face.track).or_default();
                v.sum += face.probability.clamp(0., 1.);
                v.seen += 1;
                if face.probability >= SPEAKING {
                    v.positive += 1;
                }
                if let Some(id) = &face.identity {
                    if v.identity
                        .as_ref()
                        .is_some_and(|prior| prior.profile != id.profile || prior.name != id.name)
                    {
                        v.conflict = true;
                    }
                    v.identified += 1;
                    v.identity = Some(id.clone());
                }
            }
        }
        if voiced < 3 || simultaneous * 3 >= voiced {
            return Speaker::unknown();
        }
        if off_camera >= 4 && off_camera * 5 >= voiced * 4 {
            return Speaker {
                name: "Off-camera".into(),
                confidence: off_camera as f32 / voiced as f32,
                ..Default::default()
            };
        }
        let mut sorted: Vec<_> = votes.into_iter().collect();
        sorted.sort_by(|a, b| b.1.sum.total_cmp(&a.1.sum));
        let Some((track, v)) = sorted.first() else {
            return Speaker::unknown();
        };
        let best = v.sum / voiced as f32;
        let next = sorted.get(1).map_or(0., |(_, x)| x.sum / voiced as f32);
        if best < SPEAKING || best - next < MARGIN || v.positive * 2 < voiced || v.conflict {
            return Speaker::unknown();
        }
        let mut speaker = Speaker::temporary(*track);
        if v.identified * 4 >= v.seen * 3
            && let Some(id) = &v.identity
        {
            speaker.name = id.name.clone();
            speaker.profile = id.profile;
            speaker.corrected = id.manual;
        }
        speaker.confidence = best;
        speaker
    }

    /// Keep word timestamps intact. Avoid isolated speaker flips due to a single
    /// very short token by evaluating a minimum 240 ms neighborhood.
    pub fn segments(&self, words: Vec<Word>) -> Vec<Segment> {
        let mut result: Vec<Segment> = Vec::new();
        for word in words {
            let pad = 240u64.saturating_sub(word.end.saturating_sub(word.start)) / 2;
            let speaker = self.attribute(word.start.saturating_sub(pad), word.end + pad);
            if let Some(prev) = result.last_mut()
                && prev.speaker.track == speaker.track
                && prev.speaker.profile == speaker.profile
                && prev.speaker.name == speaker.name
                && prev.speaker.corrected == speaker.corrected
                && word.start.saturating_sub(prev.end) < 850
                && word.end.saturating_sub(prev.start) < 10_000
            {
                prev.end = word.end;
                prev.text.push(' ');
                prev.text.push_str(&word.text);
                prev.speaker.confidence = prev.speaker.confidence.min(speaker.confidence);
                prev.words.push(word);
            } else {
                result.push(Segment {
                    start: word.start,
                    end: word.end,
                    text: word.text.clone(),
                    words: vec![word],
                    speaker,
                });
            }
        }
        result
    }
}
