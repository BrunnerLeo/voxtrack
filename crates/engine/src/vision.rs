mod pair;
use crate::{Assignment, Face, Settings, Shared};
use active_speaker::{Classifier, Crops, FRAMES, PERIOD, SAMPLES, smooth};
use anyhow::Result;
use common::{Ms, TrackId};
use crossbeam_queue::ArrayQueue;
use face_recognition::{
    Adjustment, CheckBudget, Consensus, Encoder, MIN_SAMPLES, MatchState, consistent,
};
use face_tracking::{Detector, Track, Tracker};
use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
use synchronization::{Identity, Observation, SPEAKING, Signal, UNCERTAIN};
use video_capture::Frame;

pub(super) struct Models {
    pub detector: Detector,
    pub encoder: Option<Encoder>,
    pub asd: Option<Classifier>,
}
// On the shared 860M, a long Vulkan dispatch can block a DirectML
// detector beyond the tracker's gap limit. Keep the two face models on
// the capture side independent of the speaker worker and speech GPU.
fn face_backend(preference: common::Backend, vulkan_adapter: Option<&str>) -> common::Backend {
    if preference == common::Backend::Auto && vulkan_adapter.is_some_and(common::is_radeon_860m) {
        common::Backend::Cpu
    } else {
        preference
    }
}

impl Models {
    pub fn load(
        cfg: &Settings,
        record: bool,
        shared: &Shared,
        vulkan_adapter: Option<&str>,
    ) -> Result<Option<Self>> {
        let lib = cfg.library();
        {
            let mut s = shared.monitor.write();
            s.metrics.detector = "Off".into();
            s.metrics.encoder = "Off".into();
            s.metrics.speaker = "Off".into();
        }
        if !lib.present("yunet") {
            shared.warn("Install YuNet for face tracking. The camera can still preview.");
            return Ok(None);
        }
        let env = inference::environment()?;
        let face_options = face_backend(cfg.vision, vulkan_adapter);
        let detector = Detector::load(&env, &lib.verified("yunet")?, face_options)?;
        let mut encoder = None;
        if lib.present("sface") {
            match lib
                .verified("sface")
                .and_then(|path| Encoder::load(&env, &path, face_options))
            {
                Ok(m) => encoder = Some(m),
                Err(e) => shared.warn(format!("SFace is unavailable. {e:#}")),
            }
            match identity_store::Store::open(&cfg.storage).and_then(|store| store.list()) {
                Ok(p) => shared.profiles(p, cfg.recognize),
                Err(e) => shared.warn(format!("Recognition disabled. {e:#}")),
            }
        }
        let mut asd = None;
        if record {
            match lib
                .verified("light-asd")
                .and_then(|path| Classifier::load(&env, &path, cfg.vision))
            {
                Ok(m) => asd = Some(m),
                Err(e) => shared.warn(format!("Automatic speaker attribution is off. {e:#}")),
            }
        }
        let mut s = shared.monitor.write();
        s.metrics.detector = detector.label().into();
        s.metrics.vision_adapter = detector
            .adapter()
            .or_else(|| asd.as_ref().and_then(Classifier::adapter))
            .map(str::to_owned);
        if let Some(m) = encoder.as_ref() {
            s.metrics.encoder = m.label().into();
        }
        if let Some(m) = asd.as_ref() {
            s.metrics.speaker = m.label().into();
        }
        Ok(Some(Self {
            detector,
            encoder,
            asd,
        }))
    }
}

#[derive(Default)]
struct Memory {
    last: Ms,
    match_state: MatchState,
    consensus: Consensus,
    identity: Option<Identity>,
    identity_since: Ms,
    crops: Crops,
}
struct Subject {
    signal: Signal,
    crops: Crops,
    since: Ms,
    identity_since: Ms,
}
/// Two live faces cannot both acquire the same saved profile automatically.
/// Prefer a single explicit user correction. Keep the visual tracks selectable.
fn unique_profiles(signals: &mut [Signal]) {
    if signals.len() < 2 {
        return;
    }
    let mut counts = HashMap::<_, (usize, usize)>::new();
    for signal in signals.iter() {
        if let Some(id) = &signal.identity
            && let Some(profile) = id.profile
        {
            let count = counts.entry(profile).or_default();
            count.0 += 1;
            count.1 += usize::from(id.manual);
        }
    }
    for signal in signals {
        if let Some(id) = &signal.identity
            && let Some(profile) = id.profile
        {
            let (total, manual) = counts[&profile];
            if total > 1 && (!id.manual || manual != 1) {
                signal.identity = None;
            }
        }
    }
}

impl Memory {
    fn observe_identity(&mut self, at: Ms, identity: &Option<Identity>) {
        if &self.identity != identity {
            self.identity.clone_from(identity);
            self.identity_since = at;
        }
    }
}

impl Subject {
    fn score(&self, at: Ms, probability: f32) -> Signal {
        let mut face = self.signal.clone();
        // An overlapping AV window may begin before this particular identity
        // was established, even though its visual track has existed longer.
        if at < self.identity_since {
            face.identity = None;
        }
        face.probability = probability;
        face
    }
}

pub(super) struct Job {
    at: Ms,
    layout_since: Ms,
    subjects: Vec<Subject>,
    usable: bool,
}

impl Job {
    // When somebody leaves the picture, the remaining faces cannot supply
    // complete evidence about an earlier interval with more candidates.
    fn covers(&self, at: Ms) -> bool {
        at >= self.layout_since && (!self.subjects.is_empty() || self.at.saturating_sub(at) <= 280)
    }
}

/// Sparse exposure gate. An empty, dark or blown-out view cannot supply evidence
/// that someone is off camera. Do not retain the pixels or a frame histogram.
fn usable_view(frame: &Frame) -> bool {
    let mut mid = 0;
    for y in 0..12 {
        for x in 0..16 {
            let [r, g, b] = frame.pixel(
                (2 * x + 1) * frame.width / 32,
                (2 * y + 1) * frame.height / 24,
            );
            let luma = (77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) / 256;
            if (32..=242).contains(&luma) {
                mid += 1;
            }
        }
    }
    mid >= 20
}
fn carry_evidence(f: &mut Face, prior: &Face, active: bool, expiry: Ms) {
    if active
        && f.track == prior.track
        && f.since == prior.since
        && !f.ambiguous
        && prior
            .scored_at
            .is_some_and(|t| f.at.saturating_sub(t) <= expiry)
    {
        f.probability = prior.probability;
        f.scored_at = prior.scored_at;
        f.uncertain = prior.uncertain;
    }
}

fn enrollment(
    cfg: &Settings,
    shared: &Shared,
    encoder: &mut Encoder,
    frame: &Frame,
    tracks: &[Track],
) {
    let mut ids = shared.identities.lock();
    let Some(job) = ids.enrollment.as_mut() else {
        return;
    };
    let current = tracks.iter().find(|t| t.id == job.track);
    if frame.at.saturating_sub(job.created) > 20000
        || current.is_none_or(|t| t.ambiguous || t.reacquired)
    {
        shared.warn("Enrollment cancelled. Keep one selected face clearly visible and try again.");
        ids.enrollment = None;
        shared.monitor.write().enrollment = None;
        return;
    }
    if frame.at.saturating_sub(job.last) < 350 {
        return;
    }
    job.last = frame.at;
    let message = match encoder.embed(frame, &current.unwrap().face) {
        Ok(e) if consistent(&job.samples, &e) => {
            job.samples.push(e);
            "Turn slightly while staying in view".to_owned()
        }
        Ok(_) => "Sample differed. Look toward the camera.".into(),
        Err(e) => e.to_string(),
    };
    if job.samples.len() < MIN_SAMPLES {
        shared.monitor.write().enrollment = Some((job.track, job.samples.len(), message));
        return;
    }
    let job = ids.enrollment.take().unwrap();
    let saved = (|| -> Result<_> {
        let mut store = identity_store::Store::open(&cfg.storage)?;
        let id = if let Some(id) = job.append {
            store.append(id, job.samples, true)?;
            id
        } else {
            store.enroll(&job.name, job.samples, true)?
        };
        ids.profiles = Arc::new(store.list()?);
        ids.revision += 1;
        if ids.profiles.iter().any(|p| p.id == id && p.enabled) {
            ids.manual.insert(job.track, Assignment::Participant(id));
        }
        Ok(id)
    })();
    let mut s = shared.monitor.write();
    s.enrollment = None;
    match saved {
        Ok(id) => s.saved_profile = Some(id),
        Err(e) => shared.warn(format!("Enrollment failed. {e:#}")),
    }
}

/// Keep a time-based cadence on cameras whose frame rate is not a multiple
/// of the requested inference rate. A delayed camera never creates catch-up
/// bursts. A slower rate starts from the last real call immediately.
#[derive(Default)]
struct Cadence {
    next: Ms,
    previous: Option<(Ms, Ms)>,
}
impl Cadence {
    fn due(&mut self, now: Ms, step: Ms) -> bool {
        if let Some((last, prior_step)) = self.previous
            && prior_step != step
        {
            self.next = last.saturating_add(step);
            self.previous = Some((last, step));
        }
        if now < self.next {
            return false;
        }
        self.next = if self.previous.is_none() || now - self.next >= step {
            now.saturating_add(step)
        } else {
            self.next.saturating_add(step)
        };
        self.previous = Some((now, step));
        true
    }
}

fn speaker_interval(hz: u32, pressure: bool) -> Ms {
    (1000 / u64::from(hz)).max(if pressure { 400 } else { 0 })
}
fn fresh_detection(last: Option<Ms>, now: Ms) -> bool {
    last.is_some_and(|t| t <= now && now - t <= 180)
}

pub(super) fn track(
    cfg: &Settings,
    shared: &Shared,
    mut detector: Detector,
    mut encoder: Option<Encoder>,
    input: &ArrayQueue<Arc<Frame>>,
    jobs: &ArrayQueue<Job>,
) -> Result<()> {
    let use_av = shared.monitor.read().metrics.speaker != "Off";
    let mut tracker = Tracker::default();
    let mut visible = Vec::new();
    let mut memory: HashMap<TrackId, Memory> = HashMap::new();
    let mut last_revision = 0;
    let mut detection = Cadence::default();
    let mut speaker = Cadence::default();
    let mut last_detection = None;
    let mut layout_since = 0;
    let mut warned = false;
    while !shared.stopped() {
        let Some(frame) = input.pop() else {
            thread::sleep(Duration::from_millis(3));
            continue;
        };
        let at = frame.at;
        let pressure = shared.congested(at);
        let hz = if pressure {
            cfg.detection_hz.min(8)
        } else {
            cfg.detection_hz
        };
        let detect = detection.due(at, 1000 / u64::from(hz));
        if detect {
            let start = Instant::now();
            let detections = match detector.detect(&frame, 0.75) {
                Ok(d) => d,
                Err(e) => {
                    if !warned {
                        shared.warn(format!("Face tracking unavailable. {e:#}"));
                        warned = true;
                    }
                    // Detection failed. An empty list here is not evidence
                    // of an empty room. Invalidate labels and sampled crops.
                    last_detection = None;
                    tracker.update(at, &[]);
                    visible.clear();
                    memory.clear();
                    shared.lose_view(false);
                    continue;
                }
            };
            let next = tracker.update(at, &detections);
            let key = |t: &Track| (t.id, t.since, t.ambiguous);
            if last_detection.is_none() || visible.iter().map(key).ne(next.iter().map(key)) {
                layout_since = at;
            }
            visible = next;
            last_detection = Some(at);
            shared.detect_count.fetch_add(1, Ordering::Relaxed);
            {
                let mut s = shared.monitor.write();
                s.metrics.detector_ms = start.elapsed().as_secs_f32() * 1000.;
                s.metrics.detector = detector.label().into();
                if detector.adapter().is_some() || s.metrics.speaker != "DirectML" {
                    s.metrics.vision_adapter = detector.adapter().map(str::to_owned);
                }
            }
            memory.retain(|_, m| at.saturating_sub(m.last) < 1600);
            if let Some(enc) = encoder.as_mut() {
                enrollment(cfg, shared, enc, &frame, &visible);
            }
        }
        let (profiles, recognize, manual, revision) = {
            let mut ids = shared.identities.lock();
            if detect {
                ids.manual.retain(|id, _| {
                    visible
                        .iter()
                        .any(|t| t.id == *id && !t.reacquired && !t.ambiguous)
                });
            }
            (
                ids.profiles.clone(),
                ids.recognize,
                ids.manual.clone(),
                ids.revision,
            )
        };
        if last_revision != revision {
            for m in memory.values_mut() {
                m.consensus = Consensus::default();
                m.match_state = MatchState::Idle;
            }
            last_revision = revision;
        }
        let projected;
        let tracks = if detect {
            &visible
        } else {
            projected = Tracker::projected(&visible, at);
            &projected
        };
        let do_av =
            use_av && at >= 1015 && speaker.due(at, speaker_interval(cfg.speaker_hz, pressure));
        let mut signals = Vec::with_capacity(tracks.len());
        let can_check = detect && recognize && profiles.iter().any(|p| p.enabled);
        let mut encoded = 0;
        let mut paired_light = 0u64;
        let (mut checks, mut fast, mut exposure, mut motion) = (0u64, 0u64, 0u64, 0u64);
        for t in tracks {
            let m = memory.entry(t.id).or_default();
            if t.reacquired || t.ambiguous {
                *m = Memory::default();
            }
            m.last = at;
            if !t.ambiguous && use_av {
                m.crops.push(&frame, t.face.rect);
            }
            if can_check
                && !t.ambiguous
                && !manual.contains_key(&t.id)
                && m.consensus.due(at)
                && encoded < 2
                && let Some(enc) = encoder.as_mut()
            {
                let rapid = m.consensus.fast_check(at);
                let budget = CheckBudget::for_scene(tracks.len(), pressure);
                let check =
                    m.consensus
                        .check(enc, &frame, &t.face, &profiles, cfg.threshold, budget);
                m.match_state = check.state;
                encoded += 1 + usize::from(
                    budget != CheckBudget::Single && check.adjustment != Adjustment::None,
                );
                checks += 1;
                fast += u64::from(rapid);
                if check.state == MatchState::Matched {
                    exposure += u64::from(matches!(
                        check.adjustment,
                        Adjustment::Exposure | Adjustment::VerifiedExposure
                    ));
                    paired_light += u64::from(check.adjustment == Adjustment::VerifiedExposure);
                    motion += u64::from(check.adjustment == Adjustment::Motion);
                }
            }
            let participant = |id, manual| {
                profiles
                    .iter()
                    .find(|p| p.id == id && p.enabled)
                    .map(|p| Identity {
                        profile: Some(id),
                        name: p.name.clone(),
                        manual,
                    })
            };
            let identity = match manual.get(&t.id) {
                _ if t.ambiguous => None,
                Some(Assignment::Participant(id)) => participant(*id, true),
                Some(Assignment::Temporary(name)) => Some(Identity {
                    profile: None,
                    name: name.clone(),
                    manual: true,
                }),
                Some(Assignment::Unnamed) => None,
                None if recognize => m
                    .consensus
                    .current(at)
                    .and_then(|h| participant(h.id, false)),
                None => None,
            };
            signals.push(Signal {
                track: t.id,
                identity,
                probability: 0.,
                ambiguous: t.ambiguous,
            });
        }
        unique_profiles(&mut signals);
        let mut faces = Vec::with_capacity(tracks.len());
        let mut subjects = Vec::new();
        for (t, signal) in tracks.iter().zip(signals) {
            let m = memory.entry(t.id).or_default();
            if signal.identity.is_none() && m.match_state == MatchState::Matched {
                // A duplicate profile claim or an expired name requires
                // two new detections, just like a lost visual track.
                m.consensus = Consensus::default();
                m.match_state = MatchState::NoMatch;
            }
            m.observe_identity(at, &signal.identity);
            faces.push(Face {
                track: t.id,
                name: signal.label(),
                profile: signal.identity.as_ref().and_then(|x| x.profile),
                match_state: m.match_state,
                rect: t.face.rect,
                probability: 0.,
                uncertain: t.ambiguous,
                ambiguous: t.ambiguous,
                since: t.since,
                scored_at: None,
                at,
            });
            if do_av {
                subjects.push(Subject {
                    signal,
                    crops: m.crops.clone(),
                    identity_since: m.identity_since,
                    since: t.since,
                });
            }
        }
        // Do not publish a result from an old gallery after a correction,
        // disconnection or a change to recognition settings. No model
        // inference takes place while the identity lock is held.
        let ids = shared.identities.lock();
        if ids.revision != revision {
            continue;
        }
        if do_av {
            let usable = fresh_detection(last_detection, at) && usable_view(&frame);
            if jobs
                .force_push(Job {
                    at,
                    layout_since,
                    subjects,
                    usable,
                })
                .is_some()
            {
                shared.skip_count.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut s = shared.monitor.write();
        if !s.camera_ok {
            continue;
        }
        for f in &mut faces {
            if let Some(prior) = s.faces.iter().find(|p| p.track == f.track) {
                carry_evidence(
                    f,
                    prior,
                    s.mic_ok,
                    (1500 / u64::from(cfg.speaker_hz)).clamp(450, 1250),
                );
            }
        }
        if let Some(enc) = encoder.as_ref() {
            s.metrics.encoder = enc.label().into();
        }
        s.metrics.face_checks += checks;
        s.metrics.fast_face_checks += fast;
        s.metrics.exposure_matches += exposure;
        s.metrics.paired_light_matches += paired_light;
        if pressure {
            s.metrics.limited_face_checks += checks;
        }
        s.metrics.motion_matches += motion;
        s.faces = faces;
    }
    Ok(())
}

fn preview_score(scores: &[f32; FRAMES]) -> f32 {
    scores[18..23].iter().sum::<f32>() / 5.
}

/// Keep live uncertainty separate from scores integrated over saved words.
fn preview_conflict(faces: &mut [Face], at: Ms, support: pair::Support) {
    let [a, b] = faces else {
        return;
    };
    if a.scored_at != Some(at) || b.scored_at != Some(at) {
        return;
    }
    let peak = a.probability.max(b.probability);
    let next = a.probability.min(b.probability);
    let unsure = if next >= SPEAKING {
        !support.both
    } else {
        peak >= SPEAKING && (support.switching || peak - next < synchronization::MARGIN)
    };
    if unsure {
        a.uncertain = true;
        b.uncertain = true;
    }
}

/// Light-ASD uses absolute log energy. A quiet microphone can suppress its
/// predictions even when the voice detector and decoder both find speech.
/// Use one bounded gain for the classifier's private 1.015 s buffer. Estimate
/// the level on voiced frames only, but protect peaks across the whole window.
fn level_quiet_voice(audio: &mut [f32], voice: &[f32; FRAMES]) -> bool {
    const FRAME_SAMPLES: usize = common::RATE * PERIOD as usize / 1000;
    const TARGET_RMS: f32 = 0.012;
    const MAX_GAIN: f32 = 32.;
    const HEADROOM: f32 = 0.8;

    let mut energy = 0.;
    let mut count = 0;
    for (frame, &probability) in audio.as_chunks::<FRAME_SAMPLES>().0.iter().zip(voice) {
        if probability >= 0.5 {
            energy += frame.iter().map(|s| s * s).sum::<f32>();
            count += 1;
        }
    }
    if count < 3 {
        return false;
    }
    let rms = (energy / (count * FRAME_SAMPLES) as f32).sqrt();
    if !(0.0001..TARGET_RMS).contains(&rms) {
        return false;
    }
    let peak = audio.iter().map(|s| s.abs()).fold(0., f32::max);
    let gain = (TARGET_RMS / rms).min(MAX_GAIN).min(HEADROOM / peak);
    if gain <= 1. {
        return false;
    }
    for sample in audio {
        *sample *= gain;
    }
    true
}

pub(super) fn classify(
    shared: &Shared,
    mut classifier: Classifier,
    jobs: &ArrayQueue<Job>,
) -> Result<()> {
    let mut pair = pair::Pair::default();
    let mut audio = vec![0.; SAMPLES];
    let mut warned = false;
    while !shared.stopped() || !jobs.is_empty() {
        let Some(job) = jobs.pop() else {
            thread::sleep(Duration::from_millis(4));
            continue;
        };
        let (start, voice) = {
            let tape = shared.tape.lock();
            let end = tape.end().min(job.at);
            if end < 1015 || job.at.saturating_sub(end) > 180 {
                pair.reset();
                continue;
            }
            let start = end - 1015;
            let Some(v) = tape.read(start, &mut audio) else {
                pair.reset();
                continue;
            };
            (start, v)
        };
        let begin = Instant::now();
        let heard = voice.iter().filter(|v| **v >= 0.5).count() >= 3;
        let mut evaluated = Vec::new();
        let leveled = heard && level_quiet_voice(&mut audio, &voice);
        if heard {
            classifier.set_audio(&audio)?;
        }
        let mut complete = job.usable;
        let mut timing = [None; 2];
        for (i, subject) in job.subjects.iter().enumerate() {
            if subject.signal.ambiguous {
                complete = false;
                continue;
            }
            let scores = if !heard {
                [0.; FRAMES]
            } else {
                match classifier.predict_track(start, &subject.crops, job.subjects.len() == 2) {
                    Ok(Some(prediction)) => {
                        if let Some(slot) = timing.get_mut(i) {
                            *slot = prediction.synchrony;
                        }
                        smooth(&prediction.scores, &voice)
                    }
                    Ok(None) => {
                        complete = false;
                        continue;
                    }
                    Err(e) => {
                        if !warned {
                            shared.warn(format!("Active speaker prediction unavailable. {e:#}"));
                            warned = true;
                        }
                        complete = false;
                        continue;
                    }
                }
            };
            evaluated.push((subject, scores));
        }
        let support = if let [Some(a), Some(b)] = timing
            && let [(left, first), (right, second)] = evaluated.as_slice()
            && complete
        {
            pair.observe(
                job.at,
                [
                    (left.signal.track, left.since),
                    (right.signal.track, right.since),
                ],
                [a, b],
                [first, second].map(preview_score),
                [first, second].map(|scores| scores[13..23].iter().sum::<f32>() / 10.),
            )
        } else {
            pair.reset();
            pair::Support::default()
        };
        let ms = begin.elapsed().as_secs_f32() * 1000.;
        let mut timeline = shared.timeline.write();
        for i in 0..FRAMES {
            let at = start + i as Ms * PERIOD + PERIOD / 2;
            if !job.covers(at) {
                continue;
            }
            let active = voice[i.saturating_sub(1)..(i + 2).min(FRAMES)]
                .iter()
                .any(|p| *p >= 0.5);
            let mut obs = Observation {
                at,
                voice: active,
                complete,
                faces: Vec::new(),
                context: i.min(FRAMES - 1 - i) as u8,
            };
            for (subject, scores) in &evaluated {
                if subject.since > at + 80 {
                    obs.complete = false;
                    continue;
                }
                obs.faces.push(subject.score(at, scores[i]));
            }
            timeline.insert(obs);
        }
        drop(timeline);
        let mut s = shared.monitor.write();
        if heard && !evaluated.is_empty() {
            s.metrics.speaker_ms = ms;
            s.metrics.asd_windows += evaluated.len() as u64;
            if leveled {
                s.metrics.leveled_asd_windows += evaluated.len() as u64;
            }
        }
        s.metrics.speaker = classifier.label().into();
        if s.metrics.detector == "CPU" {
            s.metrics.vision_adapter = classifier.adapter().map(str::to_owned);
        }
        if !s.mic_ok || !s.camera_ok {
            continue;
        }
        for face in &mut s.faces {
            if face.since > job.at || face.at.saturating_sub(job.at) > 450 || face.ambiguous {
                continue;
            }
            let prob = evaluated
                .iter()
                .find(|(sub, _)| sub.signal.track == face.track && sub.since == face.since)
                .map_or(0., |(_, scores)| preview_score(scores));
            face.probability = prob;
            face.scored_at = Some(job.at);
            face.uncertain = (UNCERTAIN..SPEAKING).contains(&prob) || !complete;
        }
        preview_conflict(&mut s.faces, job.at, support);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    #[test]
    fn only_automatic_vision_on_the_busy_target_device_splits_work() {
        use common::Backend::{Accelerated, Auto, Cpu};
        let target = Some("AMD Radeon(TM) 860M Graphics");
        assert_eq!(face_backend(Auto, target), Cpu);
        assert_eq!(face_backend(Auto, None), Auto);
        assert_eq!(face_backend(Auto, Some("AMD Radeon 780M Graphics")), Auto);
        assert_eq!(face_backend(Accelerated, target), Accelerated);
        assert_eq!(face_backend(Cpu, target), Cpu);
    }

    #[test]
    fn quiet_speech_gets_one_gain_with_peak_headroom() {
        let mut voice = [0.; FRAMES];
        voice[..3].fill(0.9);
        let mut audio = vec![0.001; SAMPLES];
        audio[0] = -0.001;
        let last = SAMPLES - 1;
        // A transient in the trailing analysis samples still limits gain.
        audio[last] = 0.16;
        assert!(level_quiet_voice(&mut audio, &voice));
        assert!((audio[last] - 0.8).abs() < 1e-6);
        assert!((audio[0] + 0.005).abs() < 1e-6);
        assert!((audio[1] - 0.005).abs() < 1e-6);
        audio.fill(0.0002);
        assert!(level_quiet_voice(&mut audio, &voice));
        assert!(audio.iter().all(|&s| (s - 0.0064).abs() < 1e-6));
    }

    #[test]
    fn gain_uses_voiced_frames_and_leaves_silence_and_normal_levels_alone() {
        let mut voice = [0.; FRAMES];
        voice[..3].fill(1.);
        for level in [0., 0.00001, 0.02] {
            let mut audio = vec![0.; SAMPLES];
            audio[..3 * 640].fill(level);
            let before = audio.clone();
            assert!(!level_quiet_voice(&mut audio, &voice));
            assert_eq!(audio, before);
        }
        let mut audio = vec![0.001; SAMPLES];
        voice[2] = 0.4;
        assert!(!level_quiet_voice(&mut audio, &voice));
        assert!(audio.iter().all(|&s| s == 0.001));
        voice[2] = 1.;
        audio[SAMPLES - 1] = -0.95;
        assert!(!level_quiet_voice(&mut audio, &voice));
        assert!(audio[0] == 0.001 && audio[SAMPLES - 1] == -0.95);
    }

    fn named(track: TrackId, profile: i64, manual: bool) -> Signal {
        Signal {
            track,
            identity: Some(Identity {
                profile: Some(profile),
                name: "Test".into(),
                manual,
            }),
            probability: 0.91,
            ambiguous: false,
        }
    }

    #[test]
    fn ambiguous_profile_claims_are_withheld_but_user_correction_wins() {
        let mut claims = [named(1, 7, false), named(2, 7, false), named(3, 8, false)];
        unique_profiles(&mut claims);
        assert!(claims[0].identity.is_none() && claims[1].identity.is_none());
        assert_eq!(claims[2].identity.as_ref().unwrap().profile, Some(8));
        let mut claims = [named(1, 7, false), named(2, 7, true)];
        unique_profiles(&mut claims);
        assert!(claims[0].identity.is_none());
        assert!(claims[1].identity.as_ref().unwrap().manual);
    }
    #[test]
    fn later_visibility_cannot_overwrite_earlier_speaker_evidence() {
        let mut job = Job {
            at: 2000,
            layout_since: 1800,
            usable: true,
            subjects: vec![Subject {
                signal: named(2, 7, false),
                crops: Crops::default(),
                identity_since: 0,
                since: 0,
            }],
        };
        // The second person was present throughout. The first just left.
        assert!(!job.covers(1600));
        assert!(job.covers(1800));
        job.subjects.clear();
        assert!(!job.covers(1760));
        assert!(job.covers(1840));
        job.layout_since = 0;
        assert!(!job.covers(1600));
    }

    #[test]
    fn av_context_cannot_backdate_a_name() {
        let mut m = Memory::default();
        let signal = named(1, 5, false);
        m.observe_identity(420, &signal.identity);
        m.observe_identity(500, &signal.identity);
        let subject = Subject {
            signal,
            crops: m.crops.clone(),
            since: 120,
            identity_since: m.identity_since,
        };
        assert_eq!(subject.score(400, 0.96).label(), "Person 1");
        assert_eq!(subject.score(440, 0.96).label(), "Test");
        m.observe_identity(510, &None);
        m.observe_identity(540, &subject.signal.identity);
        assert_eq!(m.identity_since, 540);
    }
    fn face(since: Ms, at: Ms) -> Face {
        Face {
            track: 1,
            since,
            at,
            name: "Person 1".into(),
            match_state: MatchState::Idle,
            rect: Default::default(),
            profile: None,
            probability: 0.,
            uncertain: false,
            ambiguous: false,
            scored_at: None,
        }
    }

    #[test]
    fn two_face_preview_marks_unresolved_competition_without_changing_scores() {
        for (a, b, both, switching, unsure) in [
            (0.92, 0.93, false, false, true),
            (0.92, 0.93, true, false, false),
            (0.75, 0.65, false, false, true),
            (0.78, 0.52, false, false, true),
            (0.91, 0.40, false, false, false),
            (0.91, 0.40, false, true, true),
            (0.10, 0.92, false, true, true),
        ] {
            let mut faces = [face(0, 2000), face(0, 2000)];
            faces[1].track = 2;
            for (f, p) in faces.iter_mut().zip([a, b]) {
                f.probability = p;
                f.scored_at = Some(2000);
            }
            preview_conflict(&mut faces, 2000, pair::Support { both, switching });
            assert_eq!(faces.each_ref().map(|f| f.uncertain), [unsure; 2]);
            assert_eq!(faces.map(|f| f.probability), [a, b]);
        }
    }

    #[test]
    fn changing_the_gallery_withdraws_automatic_names_immediately() {
        let engine = Engine {
            shared: Arc::new(Shared::new(&Settings::default())),
            worker: None,
        };
        let gallery = vec![face_recognition::Profile {
            id: 7,
            name: "Test".into(),
            enabled: true,
            samples: vec![],
        }];
        engine.update_profiles(gallery.clone(), true);
        let mut f = face(120, 970);
        f.match_state = MatchState::Matched;
        f.name = "Test".into();
        f.profile = Some(7);
        let mut temp = face(120, 970);
        temp.track = 2;
        temp.name = "Temporary".into();
        engine.shared.monitor.write().faces = vec![f, temp];
        engine
            .shared
            .identities
            .lock()
            .manual
            .insert(2, Assignment::Temporary("Temporary".into()));
        let version = engine.shared.identities.lock().revision;
        engine.update_profiles(Vec::new(), false);
        let s = engine.monitor();
        assert_eq!(s.faces[0].name, "Person 1");
        assert_eq!(s.faces[0].profile, None);
        assert_eq!(s.faces[0].match_state, MatchState::Idle);
        assert_eq!(s.faces[1].name, "Temporary");
        assert!(engine.shared.identities.lock().revision > version);
    }

    #[test]
    fn occlusion_and_changing_camera_invalidate_pending_selection() {
        let engine = Engine {
            shared: Arc::new(Shared::new(&Settings::default())),
            worker: None,
        };
        {
            let mut s = engine.shared.monitor.write();
            s.camera_ok = true;
            s.elapsed = 1000;
            s.metrics.encoder = "CPU".into();
            let mut f = face(120, 970);
            // Uncertainty about speech is not ambiguity about which face was selected.
            f.uncertain = true;
            s.faces = vec![f];
        }
        assert!(engine.enroll(1, 120, None, "Example", false).is_err());
        assert!(
            engine
                .correct_face(1, 120, Assignment::Temporary("Example".into()))
                .is_ok()
        );
        assert!(engine.shared.identities.lock().profiles.is_empty());
        assert!(engine.enroll(1, 120, None, "Example", true).is_ok());
        engine.cancel_enrollment();
        engine.shared.monitor.write().faces[0].since = 980;
        assert!(engine.enroll(1, 120, None, "Example", true).is_err());
        assert!(engine.correct_face(1, 120, Assignment::Unnamed).is_err());
        engine.shared.monitor.write().faces[0].ambiguous = true;
        assert!(engine.correct_face(1, 980, Assignment::Unnamed).is_err());
        engine.shared.monitor.write().faces[0].ambiguous = false;
        engine.shared.monitor.write().camera_ok = false;
        assert!(engine.enroll(1, 980, None, "Example", true).is_err());
    }
    #[test]
    fn inference_cadence_keeps_phase_and_handles_gaps_and_rate_changes() {
        for (fps, requests) in [(25, 12), (30, 12), (25, 5), (30, 5), (30, 8)] {
            let mut cadence = Cadence::default();
            let calls = (0..(fps * 10))
                .filter(|frame| cadence.due(frame * 1000 / fps, 1000 / requests))
                .count();
            assert!(calls.abs_diff(requests as usize * 10) <= 1);
        }
        let mut cadence = Cadence::default();
        assert!(cadence.due(1015, 200));
        assert!(!cadence.due(1215, 400));
        assert!(cadence.due(1415, 400));
        assert!(!cadence.due(1500, 200));
        assert!(cadence.due(1615, 200));
        assert!(cadence.due(6500, 200));
        assert!(!cadence.due(6510, 200));
        assert!(cadence.due(6700, 200));
        for hz in 1..=12 {
            assert!(speaker_interval(hz, true) >= speaker_interval(hz, false));
        }
    }

    #[test]
    fn detector_failure_invalidates_identity_without_turning_off_preview() {
        let engine = Engine {
            shared: Arc::new(Shared::new(&Settings::default())),
            worker: None,
        };
        {
            let mut s = engine.shared.monitor.write();
            s.camera_ok = true;
            s.elapsed = 1000;
            s.metrics.encoder = "CPU".into();
            s.faces.push(face(120, 970));
        }
        engine.correct_face(1, 120, Assignment::Unnamed).unwrap();
        engine.enroll(1, 120, None, "Example", true).unwrap();
        engine.shared.lose_view(false);
        let s = engine.monitor();
        assert!(s.camera_ok && s.faces.is_empty() && s.enrollment.is_none());
        assert!(engine.shared.identities.lock().manual.is_empty());
        assert!(engine.shared.identities.lock().enrollment.is_none());
        assert!(!fresh_detection(None, 800));
        assert!(!fresh_detection(Some(900), 859));
        assert!(fresh_detection(Some(900), 1080));
        assert!(!fresh_detection(Some(900), 1081));
        engine.shared.lose_view(true);
        assert!(!engine.monitor().camera_ok);
        assert_eq!(engine.monitor().message, "Reconnecting camera");
    }

    #[test]
    fn exposure_gate_rejects_dark_or_blown_out_view() {
        for (shade, usable) in [(0, false), (17, false), (105, true), (255, false)] {
            let f = Frame::from_rgb(0, 64, 48, vec![shade; 64 * 48 * 3]).unwrap();
            assert_eq!(usable_view(&f), usable);
        }
    }
    #[test]
    fn probability_expires_from_model_time_even_as_preview_advances() {
        let mut old = face(200, 1000);
        old.scored_at = Some(900);
        old.probability = 0.93;
        let mut mid = face(200, 1300);
        carry_evidence(&mut mid, &old, true, 450);
        assert!(mid.probability > SPEAKING);
        for (mut new, mic) in [
            (face(200, 1400), true),
            (face(1210, 1330), true),
            (face(200, 1330), false),
        ] {
            carry_evidence(&mut new, &mid, mic, 450);
            assert!(new.scored_at.is_none());
            assert_eq!(new.probability, 0.);
        }
    }
}
