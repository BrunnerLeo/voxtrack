//! Word attribution is independent of decoder windows and wall-clock completion order.
//! All observations are indexed by the shared monotonic capture clock.
use common::{Ms, ProfileId, Segment, Speaker, TrackId, UnassignedReason, Word};
use std::collections::{BTreeMap, HashMap};

pub const SPEAKING: f32 = 0.70;
pub const UNCERTAIN: f32 = 0.38;
/// When the runner-up reaches the uncertain band, require a lead at
/// least as wide as the band before committing a single speaker.
pub const MARGIN: f32 = SPEAKING - UNCERTAIN;
const TICK: Ms = 40;
const HISTORY: Ms = 180_000;

// A word can coincide with a brief dip inside an otherwise clear turn.
// Use half a second on either side only to check a candidate with local
// evidence. Any conflicting face, scene break or bad view vetoes recovery.
const EXTRA: Ms = 13 * TICK;
const MAX_PAUSE: Ms = 5 * TICK;

#[derive(Clone, Copy, Debug, Default)]
pub struct AttributionStats {
    /// Words explicitly labeled by the user for this recording.
    pub manual: u64,
    pub visible: u64,
    /// Subset of visible words that required the extended window.
    pub contextual: u64,
    pub off_camera: u64,
    pub missing: u64,
    pub competing: u64,
    pub weak: u64,
}
impl AttributionStats {
    pub fn unknown(self) -> u64 {
        self.missing + self.competing + self.weak
    }
    pub fn total(self) -> u64 {
        self.manual + self.visible + self.off_camera + self.unknown()
    }
}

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
    peak: f32,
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

    // A brief lead between active faces can come from a dip
    // in the other track. Check the same pair over the nearby turn. Count
    // each local sample twice and each nearby sample once. This can veto a
    // label, never promote a different face or supply a name.
    fn close_rival(
        &self,
        from: Ms,
        to: Ms,
        voiced: usize,
        (lead, a): &(TrackId, Votes),
        (rival, b): &(TrackId, Votes),
    ) -> bool {
        if a.seen != voiced || b.seen != voiced || b.peak < UNCERTAIN {
            return false;
        }
        #[derive(Default)]
        struct Side {
            voiced: usize,
            both: usize,
            lead: f32,
            rival: f32,
        }
        let mut sides = [Side::default(), Side::default()];
        let mut pair_only = true;
        let mut last = None;
        let mut extra = 0;
        let mut lead_sum = 2. * a.sum;
        let mut rival_sum = 2. * b.sum;
        for (&time, obs) in self
            .observations
            .range(from.saturating_sub(EXTRA)..=to.saturating_add(EXTRA))
        {
            if !obs.complete {
                return false;
            }
            pair_only &= obs.faces.len() == 2;
            if !obs.voice {
                continue;
            }
            if last.is_some_and(|t| time - t > MAX_PAUSE) {
                return false;
            }
            last = Some(time);
            if (from..=to).contains(&time) {
                continue;
            }
            let score = |track: &TrackId| {
                obs.faces
                    .iter()
                    .find(|f| f.track == *track && !f.ambiguous && f.probability.is_finite())
                    .map(|f| f.probability.clamp(0., 1.))
            };
            let (Some(winner_score), Some(rival_score)) = (score(lead), score(rival)) else {
                return false;
            };
            extra += 1;
            lead_sum += winner_score;
            rival_sum += rival_score;
            let side = &mut sides[usize::from(time > to)];
            side.voiced += 1;
            side.both += usize::from(winner_score >= SPEAKING && rival_score >= SPEAKING);
            side.lead += winner_score;
            side.rival += rival_score;
        }
        let close = |samples: usize, lead: f32, rival: f32| {
            rival >= UNCERTAIN * samples as f32 && lead - rival < MARGIN * samples as f32
        };
        if extra >= 5 && close(2 * voiced + extra, lead_sum, rival_sum) {
            return true;
        }
        // Overlap just before a word can be masked by a quiet rival after it
        // (or vice versa). Check each side separately only for the same pair
        // with sustained simultaneous evidence. A clean handover is insufficient.
        pair_only
            && sides.iter().any(|side| {
                side.both >= 5
                    && side.both * 2 >= side.voiced
                    && side.rival >= SPEAKING * side.voiced as f32
                    && close(voiced + side.voiced, a.sum + side.lead, b.sum + side.rival)
            })
    }

    fn surrounding_speech(&self, from: Ms, to: Ms, track: TrackId, local: &Votes) -> Option<f32> {
        // The extra evidence is for short words, not for averaging over a
        // change of speaker or extrapolating across an incomplete view.
        if to.saturating_sub(from) > 900 {
            return None;
        }
        let mut last = None;
        let mut voiced = 0;
        let mut positive = 0;
        let mut sum = 0.;
        let mut identity = local.identity.as_ref();
        for (&time, obs) in self
            .observations
            .range(from.saturating_sub(EXTRA)..=to.saturating_add(EXTRA))
        {
            if !obs.complete
                || obs.faces.iter().any(|f| {
                    f.ambiguous
                        || !f.probability.is_finite()
                        || (f.track != track && f.probability >= UNCERTAIN)
                })
            {
                return None;
            }
            let face = obs.faces.iter().find(|f| f.track == track)?;
            if let Some(id) = &face.identity {
                if identity.is_some_and(|prior| prior != id) {
                    return None;
                }
                identity = Some(id);
            }
            if !obs.voice {
                continue;
            }
            if last.is_some_and(|t| time - t > MAX_PAUSE) {
                return None;
            }
            last = Some(time);
            voiced += 1;
            sum += face.probability.clamp(0., 1.);
            positive += usize::from(face.probability >= SPEAKING);
        }
        if voiced < 12 || positive * 2 < voiced {
            return None;
        }
        let score = sum / voiced as f32;
        (score >= SPEAKING).then_some(score)
    }

    pub fn attribute(&self, start: Ms, end: Ms) -> Speaker {
        self.resolve(start, end, &mut AttributionStats::default())
    }

    fn resolve(&self, start: Ms, end: Ms, counts: &mut AttributionStats) -> Speaker {
        let mut votes: HashMap<TrackId, Votes> = HashMap::new();
        let mut voiced = 0;
        let mut off_camera = 0;
        let mut simultaneous = 0;
        let from = start.saturating_sub(80);
        let to = end.max(start).saturating_add(80);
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
                v.peak = v.peak.max(face.probability);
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
        if voiced < 3 {
            counts.missing += 1;
            return Speaker::unassigned(UnassignedReason::InsufficientEvidence);
        }
        if simultaneous * 3 >= voiced {
            counts.competing += 1;
            return Speaker::unassigned(UnassignedReason::CompetingSignals);
        }
        if off_camera >= 4 && off_camera * 5 >= voiced * 4 {
            counts.off_camera += 1;
            return Speaker {
                name: "Off-camera".into(),
                confidence: off_camera as f32 / voiced as f32,
                ..Default::default()
            };
        }
        let mut sorted: Vec<_> = votes.into_iter().collect();
        sorted.sort_by(|a, b| b.1.sum.total_cmp(&a.1.sum));
        let Some((track, v)) = sorted.first() else {
            counts.missing += 1;
            return Speaker::unassigned(UnassignedReason::InsufficientEvidence);
        };
        let best = v.sum / voiced as f32;
        let next = sorted.get(1).map_or(0., |(_, x)| x.sum / voiced as f32);
        if v.conflict || (next > 0. && best - next < MARGIN) {
            counts.competing += 1;
            return Speaker::unassigned(UnassignedReason::CompetingSignals);
        }
        let confidence = if best >= SPEAKING && v.positive * 2 >= voiced {
            if sorted
                .iter()
                .skip(1)
                .any(|other| self.close_rival(from, to, voiced, &sorted[0], other))
            {
                counts.competing += 1;
                return Speaker::unassigned(UnassignedReason::CompetingSignals);
            }
            best
        } else if v.seen == voiced
            && v.positive > 0
            && best >= 0.55
            && let Some(score) = self.surrounding_speech(from, to, *track, v)
        {
            counts.contextual += 1;
            score
        } else {
            if v.seen < voiced {
                counts.missing += 1;
                return Speaker::unassigned(UnassignedReason::InsufficientEvidence);
            }
            counts.weak += 1;
            return Speaker::unassigned(UnassignedReason::WeakActivity);
        };
        counts.visible += 1;
        // A wider speech window must never introduce a name. Identity
        // evidence is restricted to the word's original neighborhood.
        let mut speaker = Speaker::temporary(*track);
        if v.identified * 4 >= v.seen * 3
            && let Some(id) = &v.identity
        {
            speaker.name = id.name.clone();
            speaker.profile = id.profile;
            speaker.corrected = id.manual;
        }
        speaker.confidence = confidence;
        speaker
    }

    /// Keep word timestamps intact. Avoid isolated speaker flips due to a single
    /// very short token by evaluating a minimum 240 ms neighborhood.
    pub fn segments(&self, words: Vec<Word>) -> Vec<Segment> {
        self.segments_counted(words, &mut AttributionStats::default())
    }
    pub fn segments_counted(
        &self,
        words: Vec<Word>,
        counts: &mut AttributionStats,
    ) -> Vec<Segment> {
        Self::group(words, |word| {
            let pad = 240u64.saturating_sub(word.end.saturating_sub(word.start)) / 2;
            self.resolve(
                word.start.saturating_sub(pad),
                word.end.saturating_add(pad),
                counts,
            )
        })
    }

    /// An explicitly disabled camera is distinguishable from a missing view.
    pub fn audio_only_segments(words: Vec<Word>, counts: &mut AttributionStats) -> Vec<Segment> {
        counts.missing += words.len() as u64;
        Self::group(words, |_| Speaker::unassigned(UnassignedReason::AudioOnly))
    }

    /// Apply an explicit transcript label without manufacturing a match.
    pub fn labeled_segments(
        words: Vec<Word>,
        name: &str,
        counts: &mut AttributionStats,
    ) -> Vec<Segment> {
        counts.manual += words.len() as u64;
        Self::group(words, |_| Speaker {
            name: name.to_owned(),
            confidence: 1.,
            corrected: true,
            ..Speaker::default()
        })
    }

    fn group(words: Vec<Word>, mut assign: impl FnMut(&Word) -> Speaker) -> Vec<Segment> {
        let mut result: Vec<Segment> = Vec::new();
        for word in words {
            let speaker = assign(&word);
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
                // Keep the original line breaks even when successive words
                // were withheld for different reasons.
                if prev.speaker.unassigned_reason != speaker.unassigned_reason {
                    prev.speaker.unassigned_reason = Some(UnassignedReason::Mixed);
                }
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
