use crate::{Face, Settings, Shared};
use active_speaker::{Classifier, Crops, FRAMES, PERIOD, SAMPLES, smooth};
use anyhow::Result;
use common::{Ms, TrackId};
use crossbeam_queue::ArrayQueue;
use face_recognition::{Consensus, Encoder, MIN_SAMPLES, consistent, identify};
use face_tracking::{Detector, Track, Tracker};
use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
use synchronization::{Observation, SPEAKING, Signal, UNCERTAIN};
use video_capture::Frame;

pub(super) struct Models {
    pub detector: Detector,
    pub encoder: Option<Encoder>,
    pub asd: Option<Classifier>,
}
impl Models {
    pub fn load(cfg: &Settings, record: bool, shared: &Shared) -> Result<Option<Self>> {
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
        let detector = Detector::load(&env, &lib.verified("yunet")?, cfg.vision)?;
        let mut encoder = None;
        if lib.present("sface") {
            match lib
                .verified("sface")
                .and_then(|path| Encoder::load(&env, &path, cfg.vision))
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
    last_match: Option<Ms>,
    consensus: Consensus,
    crops: Crops,
}
struct Subject {
    signal: Signal,
    crops: Crops,
    since: Ms,
}
pub(super) struct Job {
    at: Ms,
    subjects: Vec<Subject>,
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
        ids.manual.insert(job.track, Some(id));
        Ok(id)
    })();
    let mut s = shared.monitor.write();
    s.enrollment = None;
    match saved {
        Ok(id) => s.saved_profile = Some(id),
        Err(e) => shared.warn(format!("Enrollment failed. {e:#}")),
    }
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
    let mut next_detection = 0;
    let mut last_av = 0;
    let mut warned = false;
    while !shared.stopped() {
        let Some(frame) = input.pop() else {
            thread::sleep(Duration::from_millis(3));
            continue;
        };
        let at = frame.at;
        let pressure = shared.backlog.load(Ordering::Relaxed);
        let hz = if pressure {
            cfg.detection_hz.min(8)
        } else {
            cfg.detection_hz
        };
        let detect = at >= next_detection;
        if detect {
            // Carry deadline phase across capture intervals. Rounding each period
            // up to a frame would turn 12 Hz into 8.33 Hz on a 25 FPS source.
            let step = 1000 / u64::from(hz);
            next_detection = if at - next_detection >= step {
                at + step
            } else {
                next_detection + step
            };
            let start = Instant::now();
            let detections = match detector.detect(&frame, 0.75) {
                Ok(d) => d,
                Err(e) => {
                    if !warned {
                        shared.warn(format!("Face tracking unavailable. {e:#}"));
                        warned = true;
                    }
                    shared.monitor.write().faces.clear();
                    visible.clear();
                    continue;
                }
            };
            shared.detect_count.fetch_add(1, Ordering::Relaxed);
            {
                let mut s = shared.monitor.write();
                s.metrics.detector_ms = start.elapsed().as_secs_f32() * 1000.;
                s.metrics.detector = detector.label().into();
            }
            visible = tracker.update(at, &detections);
            memory.retain(|_, m| at.saturating_sub(m.last) < 1600);
            if let Some(enc) = encoder.as_mut() {
                enrollment(cfg, shared, enc, &frame, &visible);
            }
        }
        let (profiles, recognize, manual, revision) = {
            let ids = shared.identities.lock();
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
                m.last_match = None;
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
        let do_av = use_av
            && at >= 1015
            && at.saturating_sub(last_av)
                >= (if pressure {
                    400
                } else {
                    1000 / u64::from(cfg.speaker_hz)
                });
        let mut faces = Vec::with_capacity(tracks.len());
        let mut subjects = Vec::new();
        let mut encoded = 0;
        for t in tracks {
            let m = memory.entry(t.id).or_default();
            if t.reacquired || t.ambiguous {
                *m = Memory::default();
            }
            m.last = at;
            if !t.ambiguous && use_av {
                m.crops.push(&frame, t.face.rect);
            }
            if detect
                && recognize
                && !t.ambiguous
                && !manual.contains_key(&t.id)
                && profiles.iter().any(|p| p.enabled)
                && m.last_match.is_none_or(|old| at.saturating_sub(old) >= 450)
                && encoded < 2
                && let Some(enc) = encoder.as_mut()
            {
                m.last_match = Some(at);
                encoded += 1;
                let hit = enc
                    .embed(&frame, &t.face)
                    .ok()
                    .and_then(|probe| identify(&probe, &profiles, cfg.threshold));
                m.consensus.observe(at, hit);
            }
            let id = if t.ambiguous {
                None
            } else if let Some(id) = manual.get(&t.id) {
                *id
            } else if recognize {
                m.consensus.current(at).map(|h| h.id)
            } else {
                None
            };
            let identity = id.and_then(|id| {
                profiles
                    .iter()
                    .find(|p| p.id == id && p.enabled)
                    .map(|p| (id, p.name.clone()))
            });
            let signal = Signal {
                track: t.id,
                identity,
                probability: 0.,
                ambiguous: t.ambiguous,
            };
            faces.push(Face {
                track: t.id,
                name: signal.label(),
                profile: signal.identity.as_ref().map(|x| x.0),
                rect: t.face.rect,
                probability: 0.,
                uncertain: t.ambiguous,
                at,
            });
            if do_av {
                subjects.push(Subject {
                    signal,
                    crops: m.crops.clone(),
                    since: t.since,
                });
            }
        }
        if do_av {
            last_av = at;
            if jobs.force_push(Job { at, subjects }).is_some() {
                shared.skip_count.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut s = shared.monitor.write();
        for f in &mut faces {
            if let Some(prior) = s
                .faces
                .iter()
                .find(|p| p.track == f.track && at.saturating_sub(p.at) <= 400)
            {
                f.probability = prior.probability;
                f.uncertain |= (UNCERTAIN..SPEAKING).contains(&f.probability);
            }
        }
        if let Some(enc) = encoder.as_ref() {
            s.metrics.encoder = enc.label().into();
        }
        s.faces = faces;
    }
    Ok(())
}

pub(super) fn classify(
    shared: &Shared,
    mut classifier: Classifier,
    jobs: &ArrayQueue<Job>,
) -> Result<()> {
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
                continue;
            }
            let start = end - 1015;
            let Some(v) = tape.read(start, &mut audio) else {
                continue;
            };
            (start, v)
        };
        let begin = Instant::now();
        let heard = voice.iter().filter(|v| **v >= 0.5).count() >= 3;
        let mut evaluated = Vec::new();
        if heard {
            classifier.set_audio(&audio)?;
        }
        let mut complete = true;
        for subject in &job.subjects {
            if subject.signal.ambiguous {
                complete = false;
                continue;
            }
            let scores = if !heard {
                [0.; FRAMES]
            } else {
                match classifier.predict(start, &subject.crops) {
                    Ok(Some(scores)) => smooth(&scores, &voice),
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
        let ms = begin.elapsed().as_secs_f32() * 1000.;
        let mut timeline = shared.timeline.write();
        for i in 0..FRAMES {
            let at = start + i as Ms * PERIOD + PERIOD / 2;
            if job.subjects.is_empty() && job.at.saturating_sub(at) > 280 {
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
                let mut face = subject.signal.clone();
                face.probability = scores[i];
                obs.faces.push(face);
            }
            timeline.insert(obs);
        }
        drop(timeline);
        let mut s = shared.monitor.write();
        if heard && !evaluated.is_empty() {
            s.metrics.speaker_ms = ms;
            s.metrics.asd_windows += evaluated.len() as u64;
        }
        s.metrics.speaker = classifier.label().into();
        for face in &mut s.faces {
            let prob = evaluated
                .iter()
                .find(|(sub, _)| sub.signal.track == face.track)
                .map_or(0., |(_, scores)| scores[18..23].iter().sum::<f32>() / 5.);
            face.probability = prob;
            face.uncertain = (UNCERTAIN..SPEAKING).contains(&prob) || !complete;
        }
    }
    Ok(())
}
