//! Local, bounded capture pipeline. UI reads small snapshots and immutable shared frames.
mod config;
mod source;
mod speech;
mod vision;
use active_speaker::AudioTape;
use anyhow::{Context, Result, ensure};
use common::{Backend, Clock, Ms, ProfileId, Segment, TrackId};
pub use config::{Settings, default_dir};
use crossbeam_queue::ArrayQueue;
use face_recognition::{Embedding, Profile};
use face_tracking::Rect;
use parking_lot::{Mutex, RwLock};
pub use source::Replay;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use synchronization::Timeline;
use video_capture::Frame;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Loading,
    Preview,
    Recording,
    Finishing,
    Stopped,
    Failed,
}
#[derive(Clone, Debug)]
pub struct Face {
    pub track: TrackId,
    pub rect: Rect,
    pub name: String,
    pub profile: Option<ProfileId>,
    /// Current face comparison only. Independent of speaking activity.
    pub match_state: face_recognition::MatchState,
    pub probability: f32,
    pub uncertain: bool,
    /// Visual ambiguity is independent of uncertainty about speech.
    pub ambiguous: bool,
    pub since: Ms,
    pub at: Ms,
    pub scored_at: Option<Ms>,
}
#[derive(Clone, Default, Debug)]
pub struct Metrics {
    pub audio_ms: Ms,
    pub transcript_ms: Ms,
    pub camera_fps: f32,
    pub tracking_fps: f32,
    pub speaker_ms: f32,
    pub detector_ms: f32,
    pub cpu: f32,
    pub depth: usize,
    pub peak_depth: usize,
    pub dropped_video: u64,
    pub dropped_audio: u64,
    pub dropped_windows: u64,
    pub microphone_outages: u64,
    pub incomplete_wav: bool,
    pub rtf: f32,
    pub engine: String,
    pub speech_adapter: Option<String>,
    pub vision_adapter: Option<String>,
    pub detector: String,
    pub speaker: String,
    pub encoder: String,
    /// Aggregate checks, with no identity numbers, scores or vectors.
    pub face_checks: u64,
    pub fast_face_checks: u64,
    pub exposure_matches: u64,
    /// Dim checks that also passed directly on the original image.
    pub paired_light_matches: u64,
    /// Subset of all name checks while speech was backlogged.
    pub limited_face_checks: u64,
    pub motion_matches: u64,
    pub first_partial_ms: Option<Ms>,
    pub first_final_ms: Option<Ms>,
    pub inference_count: u64,
    pub merged_windows: u64,
    pub camera_frames: u64,
    pub asd_windows: u64,
    /// Subset of scored face windows that used a quiet-voice adjustment.
    pub leveled_asd_windows: u64,
    pub audio_frames: u64,
    pub max_audio_ms: u64,
    pub speech_compute_ms: u64,
    pub drain_ms: Ms,
    pub committed_words: u64,
    pub attribution: synchronization::AttributionStats,
    pub word_lag_p50_ms: Option<Ms>,
    pub word_lag_p95_ms: Option<Ms>,
    pub word_lag_max_ms: Ms,
}
#[derive(Clone, Default, Debug)]
pub struct Monitor {
    pub phase: Phase,
    pub session: Option<i64>,
    pub elapsed: Ms,
    pub metrics: Metrics,
    pub level: f32,
    pub voice: bool,
    pub partial: String,
    pub language: String,
    pub faces: Vec<Face>,
    pub camera_ok: bool,
    pub mic_ok: bool,
    pub message: String,
    pub enrollment: Option<(TrackId, usize, String)>,
    pub saved_profile: Option<ProfileId>,
}

#[derive(Clone, Default)]
pub struct Cache(Arc<Mutex<Option<Cached>>>);
struct Cached {
    path: PathBuf,
    preference: Backend,
    model: transcription::Recognizer,
}
impl Cache {
    pub fn clear(&self) {
        *self.0.lock() = None;
    }
}
struct Enroll {
    track: TrackId,
    append: Option<ProfileId>,
    name: String,
    samples: Vec<Embedding>,
    last: Ms,
    created: Ms,
}
#[derive(Clone, Debug)]
pub enum Assignment {
    Unnamed,
    Participant(ProfileId),
    Temporary(String),
}

impl Monitor {
    pub fn selectable(&self, track: TrackId, since: Ms) -> bool {
        self.camera_ok
            && self.faces.iter().any(|f| {
                f.track == track
                    && f.since == since
                    && !f.ambiguous
                    && self.elapsed.saturating_sub(f.at) < 450
            })
    }
}
#[derive(Default)]
struct Identities {
    profiles: Arc<Vec<Profile>>,
    recognize: bool,
    revision: u64,
    manual: HashMap<TrackId, Assignment>,
    enrollment: Option<Enroll>,
}

struct Shared {
    stop: AtomicBool,
    monitor: RwLock<Monitor>,
    preview: Mutex<Option<Arc<Frame>>>,
    segments: RwLock<Vec<Segment>>,
    problems: ArrayQueue<String>,
    timeline: RwLock<Timeline>,
    single_speaker: Option<String>,
    tape: Mutex<AudioTape>,
    identities: Mutex<Identities>,
    camera_count: AtomicU64,
    detect_count: AtomicU64,
    skip_count: AtomicU64,
    defer_until: AtomicU64,
}
impl Shared {
    fn new(cfg: &Settings) -> Self {
        Self {
            stop: AtomicBool::new(false),
            monitor: RwLock::new(Monitor {
                message: "Preparing local models".into(),
                ..Default::default()
            }),
            preview: Mutex::new(None),
            segments: RwLock::new(vec![]),
            problems: ArrayQueue::new(16),
            timeline: RwLock::new(Timeline::default()),
            single_speaker: None,
            tape: Mutex::new(AudioTape::default()),
            identities: Mutex::new(Identities {
                recognize: cfg.recognize,
                ..Default::default()
            }),
            camera_count: AtomicU64::new(0),
            detect_count: AtomicU64::new(0),
            skip_count: AtomicU64::new(0),
            defer_until: AtomicU64::new(0),
        }
    }
    // Never leave tracking permanently throttled after one slow decode or
    // clear the pressure signal just because a new window has been queued.
    fn defer_optional_work(&self, at: Ms) {
        self.defer_until
            .fetch_max(at.saturating_add(2500), Ordering::Relaxed);
    }
    fn congested(&self, at: Ms) -> bool {
        at < self.defer_until.load(Ordering::Relaxed)
    }
    // Clear identity state before another frame can be selected. A failed
    // detector still allows a live preview, unlike a disconnected camera.
    fn lose_view(&self, disconnected: bool) {
        let mut ids = self.identities.lock();
        ids.manual.clear();
        ids.revision += 1;
        if ids.enrollment.take().is_some() {
            self.warn("Enrollment cancelled because face tracking was interrupted.");
        }
        let mut s = self.monitor.write();
        s.enrollment = None;
        s.faces.clear();
        if disconnected {
            s.camera_ok = false;
            if s.session.is_none() {
                s.message = "Reconnecting camera".into();
            }
        }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    fn halt(&self) {
        self.stop.store(true, Ordering::Release);
    }
    fn warn(&self, message: impl Into<String>) {
        let _ = self.problems.force_push(message.into());
    }
    fn profiles(&self, profiles: Vec<Profile>, recognize: bool) {
        let mut ids = self.identities.lock();
        // Opening Participants reloads the gallery. An unchanged list must
        // not interrupt automatic matches or restart the two-view check.
        if ids.recognize == recognize && *ids.profiles == profiles {
            return;
        }
        ids.manual.retain(|_, a| match a {
            Assignment::Participant(id) => profiles.iter().any(|p| p.id == *id && p.enabled),
            _ => true,
        });
        ids.profiles = Arc::new(profiles);
        ids.recognize = recognize;
        ids.revision += 1;
        // A disabled or changed gallery must invalidate suggestions even
        // while a worker is still evaluating the previous revision.
        for face in &mut self.monitor.write().faces {
            face.match_state = face_recognition::MatchState::Idle;
            if face.profile.is_some()
                && !matches!(ids.manual.get(&face.track), Some(Assignment::Participant(id)) if face.profile==Some(*id))
            {
                face.profile = None;
                face.name = format!("Person {}", face.track);
            }
        }
    }
}
pub struct Engine {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}
impl Engine {
    /// Passing a replay provides the only sources. Hardware is never opened in this mode.
    pub fn start(
        cfg: Settings,
        record: bool,
        replay: Option<Replay>,
        cache: Cache,
    ) -> Result<Self> {
        Self::launch(cfg, record, replay, cache, None)
    }

    /// A user-supplied transcript label for one recording. Never put this in
    /// settings, the model cache or the gallery.
    pub fn record_as(
        cfg: Settings,
        replay: Option<Replay>,
        cache: Cache,
        label: &str,
    ) -> Result<Self> {
        Self::launch(
            cfg,
            true,
            replay,
            cache,
            Some(Self::recording_label(label)?),
        )
    }

    pub fn recording_label(input: &str) -> Result<String> {
        let label = identity_store::valid_name(input)?;
        ensure!(
            !["Unknown", "Off-camera"]
                .iter()
                .any(|name| label.eq_ignore_ascii_case(name)),
            "Choose a name other than Unknown or Off-camera"
        );
        Ok(label)
    }

    pub fn single_speaker(&self) -> Option<&str> {
        self.shared.single_speaker.as_deref()
    }

    fn launch(
        cfg: Settings,
        record: bool,
        replay: Option<Replay>,
        cache: Cache,
        single_speaker: Option<String>,
    ) -> Result<Self> {
        cfg.validate()?;
        ensure!(record || cfg.use_camera, "Enable a camera to preview");
        let shared = Arc::new(Shared {
            single_speaker,
            ..Shared::new(&cfg)
        });
        let inner = shared.clone();
        let worker = thread::Builder::new()
            .name("vox-supervisor".into())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    supervise(&cfg, &inner, record, replay, cache)
                }));
                inner.halt();
                *inner.preview.lock() = None;
                inner.identities.lock().enrollment = None;
                let mut s = inner.monitor.write();
                s.camera_ok = false;
                s.mic_ok = false;
                s.level = 0.;
                s.voice = false;
                s.partial.clear();
                s.faces.clear();
                s.enrollment = None;
                match outcome {
                    Ok(Ok(())) => {
                        s.phase = Phase::Stopped;
                        s.message = if record {
                            "Session saved"
                        } else {
                            "Preview closed"
                        }
                        .into();
                    }
                    Ok(Err(e)) => {
                        s.phase = Phase::Failed;
                        s.message = format!("{e:#}");
                        inner.warn(s.message.clone());
                    }
                    Err(_) => {
                        s.phase = Phase::Failed;
                        s.message =
                            "A capture worker failed. Saved rows are available in History.".into();
                        inner.warn(s.message.clone());
                    }
                }
            })?;
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }
    pub fn monitor(&self) -> Monitor {
        self.shared.monitor.read().clone()
    }
    pub fn problem(&self) -> Option<String> {
        self.shared.problems.pop()
    }
    pub fn preview(&self) -> Option<Arc<Frame>> {
        self.shared.preview.lock().clone()
    }
    pub fn new_segments(&self, from: usize) -> Vec<Segment> {
        self.shared
            .segments
            .read()
            .get(from..)
            .unwrap_or_default()
            .to_vec()
    }
    pub fn is_done(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }
    pub fn stop(&self) {
        self.shared.halt();
    }
    pub fn join(&mut self) {
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
    pub fn update_profiles(&self, profiles: Vec<Profile>, enabled: bool) {
        self.shared.profiles(profiles, enabled);
    }
    pub fn correct_face(
        &self,
        track: TrackId,
        since: Ms,
        mut assignment: Assignment,
    ) -> Result<()> {
        let mut ids = self.shared.identities.lock();
        ensure!(
            self.shared.monitor.read().selectable(track, since),
            "Select a clearly visible face again"
        );
        match &mut assignment {
            Assignment::Temporary(label) => *label = identity_store::valid_name(label)?,
            Assignment::Participant(id) => ensure!(
                ids.profiles.iter().any(|p| p.id == *id && p.enabled),
                "Choose an enabled participant"
            ),
            Assignment::Unnamed => {}
        }
        ids.manual.insert(track, assignment);
        ids.revision += 1;
        Ok(())
    }
    pub fn enroll(
        &self,
        track: TrackId,
        since: Ms,
        append: Option<ProfileId>,
        name: &str,
        consent: bool,
    ) -> Result<()> {
        ensure!(consent, "Consent is required");
        let name = identity_store::valid_name(name)?;
        let mut ids = self.shared.identities.lock();
        ensure!(ids.enrollment.is_none(), "An enrollment is already running");
        let mut monitor = self.shared.monitor.write();
        ensure!(
            monitor.selectable(track, since),
            "Select a clearly visible face"
        );
        ensure!(
            !monitor.metrics.encoder.is_empty() && monitor.metrics.encoder != "Off",
            "SFace is unavailable. Reinstall it in Models."
        );
        if let Some(id) = append {
            ensure!(
                ids.profiles.iter().any(|p| p.id == id && p.name == name),
                "The participant changed. Please select them again."
            );
        }
        ids.enrollment = Some(Enroll {
            track,
            append,
            name,
            samples: vec![],
            last: 0,
            created: monitor.elapsed,
        });
        monitor.saved_profile = None;
        monitor.enrollment = Some((track, 0, "Look toward the camera".into()));
        Ok(())
    }
    pub fn cancel_enrollment(&self) {
        self.shared.identities.lock().enrollment = None;
        self.shared.monitor.write().enrollment = None;
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
        self.join();
    }
}

fn supervise(
    cfg: &Settings,
    shared: &Arc<Shared>,
    record: bool,
    replay: Option<Replay>,
    cache: Cache,
) -> Result<()> {
    let model = if record {
        Some(speech::prepare(cfg, &cache)?)
    } else {
        None
    };
    if shared.stopped() {
        return Ok(());
    }
    let vision = if cfg.use_camera {
        shared.monitor.write().message = "Preparing camera and vision".into();
        // Use the device actually opened by the decoder, including any
        // fallback during loading. Preview alone has no competing decoder.
        let vulkan_adapter = model
            .as_ref()
            .filter(|m| m.model.backend() == common::Backend::Accelerated)
            .and_then(|m| m.model.adapter());
        match vision::Models::load(
            cfg,
            record && shared.single_speaker.is_none(),
            shared,
            vulkan_adapter,
        ) {
            Ok(m) => m,
            Err(e) => {
                shared.warn(format!("Preview only. Vision unavailable. {e:#}"));
                None
            }
        }
    } else {
        None
    };
    if shared.stopped() {
        return Ok(());
    }
    if let Some(input) = replay.as_ref() {
        input.validate(cfg.use_camera)?;
    }
    let mut store = session_store::Store::open(&cfg.storage)?;
    let id = if record { Some(store.start()?) } else { None };
    let mut recorder = None;
    if cfg.keep_audio
        && let Some(sid) = id
    {
        let file = audio_capture::Recorder::create(&store.prepare_recording(sid)?)?;
        store.mark_recorded(sid)?;
        recorder = Some(file);
    }
    let clock = Clock::default();
    {
        let mut s = shared.monitor.write();
        s.phase = if record {
            Phase::Recording
        } else {
            Phase::Preview
        };
        s.message = if record {
            "Waiting for microphone"
        } else {
            "Opening camera"
        }
        .into();
        s.session = id;
        if let Some(m) = model.as_ref() {
            s.metrics.engine = m.model.label().into();
            s.metrics.speech_adapter = m.model.adapter().map(str::to_owned);
        }
    }
    let frames = ArrayQueue::new(1);
    let visual_jobs = ArrayQueue::new(1);
    let (final_tx, final_rx) = crossbeam_channel::bounded(source::FINAL_SLOTS);
    let partials = ArrayQueue::new(1);
    let result = thread::scope(|scope| -> Result<()> {
        let mut handles = vec![];
        // A panic or fatal error in any worker releases all sibling loops.
        fn launch<'scope, 'env: 'scope>(
            scope: &'scope thread::Scope<'scope, 'env>,
            shared: &'scope Shared,
            name: &str,
            job: impl FnOnce() -> Result<()> + Send + 'scope,
        ) -> std::io::Result<thread::ScopedJoinHandle<'scope, Result<()>>> {
            thread::Builder::new()
                .name(name.to_owned())
                .spawn_scoped(scope, move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                    let outcome =
                        result.unwrap_or_else(|_| Err(anyhow::anyhow!("Worker panicked")));
                    if outcome.is_err() {
                        shared.halt();
                    }
                    outcome
                })
                .inspect_err(|_| shared.halt())
        }
        let source = replay.as_ref();
        if let Some(models) = vision {
            let vision::Models {
                detector,
                encoder,
                asd,
            } = models;
            if let Some(classifier) = asd {
                let jobs = &visual_jobs;
                handles.push(launch(
                    scope,
                    shared,
                    "vox-active-speaker",
                    Box::new(move || vision::classify(shared, classifier, jobs)),
                )?);
            }
            let jobs = &visual_jobs;
            let input = &frames;
            handles.push(launch(
                scope,
                shared,
                "vox-vision",
                Box::new(move || vision::track(cfg, shared, detector, encoder, input, jobs)),
            )?);
        }
        if cfg.use_camera {
            let video_queue = &frames;
            handles.push(launch(
                scope,
                shared,
                "vox-camera",
                Box::new(move || source::camera(cfg, clock, shared, source, video_queue)),
            )?);
        }
        if record {
            let partials = &partials;
            handles.push(launch(
                scope,
                shared,
                "vox-audio",
                Box::new(move || {
                    source::audio(cfg, clock, shared, source, recorder, final_tx, partials)
                }),
            )?);
        } else {
            drop(final_tx);
        }
        if let Some(mut cached) = model {
            let partials = &partials;
            let db = &mut store;
            handles.push(launch(
                scope,
                shared,
                "vox-whisper",
                Box::new(move || {
                    let result = speech::run(
                        cfg,
                        clock,
                        shared,
                        &mut cached.model,
                        db,
                        final_rx,
                        partials,
                    );
                    if result.is_ok() {
                        *cache.0.lock() = Some(cached);
                    }
                    result
                }),
            )?);
        }
        let mut perf = sysinfo::System::new().ok();
        if let Some(perf) = perf.as_mut() {
            perf.refresh_cpu_usage();
        }
        let mut measured = Instant::now();
        let mut frames_last = shared.camera_count.load(Ordering::Relaxed);
        shared.detect_count.store(0, Ordering::Relaxed);
        while !shared.stopped() {
            let mut s = shared.monitor.write();
            s.elapsed = clock.now();
            if measured.elapsed() >= Duration::from_secs(1) {
                drop(s);
                if let Some(perf) = perf.as_mut() {
                    perf.refresh_cpu_usage();
                }
                s = shared.monitor.write();
                let seconds = measured.elapsed().as_secs_f32();
                let m = &mut s.metrics;
                m.cpu = perf.as_ref().map_or(0., |p| p.global_cpu_usage());
                m.camera_frames = shared.camera_count.load(Ordering::Relaxed);
                m.camera_fps = (m.camera_frames - frames_last) as f32 / seconds;
                frames_last = m.camera_frames;
                m.tracking_fps = shared.detect_count.swap(0, Ordering::Relaxed) as f32 / seconds;
                m.dropped_video = shared.skip_count.load(Ordering::Relaxed);
                measured = Instant::now();
            }
            drop(s);
            thread::sleep(Duration::from_millis(32));
        }
        {
            let mut s = shared.monitor.write();
            s.elapsed = clock.now();
            s.phase = Phase::Finishing;
            s.message = "Saving final words".into();
        }
        let mut error = None;
        for handle in handles {
            if let Err(e) = handle
                .join()
                .map_err(|_| anyhow::anyhow!("Worker shutdown"))?
            {
                error.get_or_insert(e);
            }
        }
        if let Some(e) = error {
            return Err(e);
        }
        Ok(())
    });
    let elapsed = {
        let mut s = shared.monitor.write();
        s.metrics.camera_frames = shared.camera_count.load(Ordering::Relaxed);
        s.metrics.dropped_video = shared.skip_count.load(Ordering::Relaxed);
        s.metrics.drain_ms = clock.now().saturating_sub(s.elapsed);
        s.elapsed
    };
    // A worker failure must leave the session marked Interrupted. The last
    // committed duration and all earlier encrypted rows remain recoverable.
    result?;
    if let Some(id) = id {
        let report = {
            let s = shared.monitor.read();
            session_store::CaptureReport {
                audio_events: s.metrics.dropped_audio,
                microphone_outages: s.metrics.microphone_outages,
                dropped_windows: s.metrics.dropped_windows,
                incomplete_wav: s.metrics.incomplete_wav,
            }
        };
        store
            .finish(id, elapsed, report)
            .context("Finalize session")?;
    }
    Ok(())
}
