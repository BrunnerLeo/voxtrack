use crate::kit::*;
use anyhow::{Context as _, Result};
use common::{Backend, Language, Ms, ProfileId, Quality, Segment, Speaker, TrackId, timestamp};
use crossbeam_channel::{Receiver, Sender};
use engine::{Cache, Engine, Monitor, Phase, Settings};
use face_recognition::Profile;
use inference::catalog::{self, CATALOG};
use parking_lot::Mutex;
use session_store::{
    Session,
    export::{self, Format},
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod background;
mod dialogs;
mod navigation;
mod pages;
#[cfg(feature = "qa")]
mod qa;
mod storage;
mod studio;
mod transcript;
use background::{Devices, Message, Transfer};
use dialogs::Dialog;
use transcript::Transcript;

/// A camera track keeps one lane, and with it one color, in the roster
/// and the transcript margin. The camera overlay keeps its status colors.
fn lane(track: Option<TrackId>, profile: Option<ProfileId>) -> Option<usize> {
    track
        .or(profile.map(|id| id as u64))
        .map(|id| id as usize % LANES)
}
fn manual_label(s: &Speaker) -> bool {
    s.corrected && !matches!(s.name.as_str(), "Unknown" | "Off-camera")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Studio,
    People,
    History,
    Review,
    Models,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
enum SettingsTab {
    #[default]
    Speech,
    Devices,
    Recognition,
    Storage,
}

pub struct Desktop {
    cfg: Settings,
    cfg_path: PathBuf,
    page: Page,
    theme: Theme,
    logo: egui::TextureHandle,
    runtime: tokio::runtime::Runtime,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    devices: Devices,
    scanning: bool,
    transfer: Option<Transfer>,
    files: Vec<String>,
    cache: Cache,
    run: Option<Engine>,
    running_settings: Option<Settings>,
    settings_tab: SettingsTab,
    monitor: Monitor,
    pending_record: bool,
    // Pending only until the next recording starts. Never serialized.
    next_speaker: Option<String>,
    closing: bool,
    stopping: bool,
    camera: Option<egui::TextureHandle>,
    frame_at: Option<Ms>,
    transcript: Transcript,
    review: Transcript,
    history: Vec<Session>,
    profiles: Vec<Profile>,
    dialog: Option<Dialog>,
    toast: Option<(String, bool, Instant)>,
    config_dirty: Option<Instant>,
    save_failed: bool,
    fps: (Instant, u32, f32),
    active_input: Vec<f32>,
    last_meter: Instant,
    last_saved: Option<ProfileId>,
    sample_target: Option<ProfileId>,
    storage_error: Option<String>,
    storage_lock: Option<std::fs::File>,
    history_request: u64,
    #[cfg(feature = "qa")]
    qa: Option<qa::Review>,
}

impl Desktop {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self> {
        let ctx = &cc.egui_ctx;
        install_fonts(ctx);
        let mut cfg_path = engine::default_dir().join("settings.json");
        #[cfg(feature = "qa")]
        let qa = qa::Review::from_env(&mut cfg_path)?;
        #[cfg(not(feature = "qa"))]
        let _ = &mut cfg_path;
        let cfg = Settings::default();
        let theme = Theme::new(cfg.light);
        theme.apply(ctx);
        let logo = image::load_from_memory(crate::LOGO)?.into_rgba8();
        let texture = ctx.load_texture(
            "VoxTrack",
            egui::ColorImage::from_rgba_unmultiplied(
                [logo.width() as usize, logo.height() as usize],
                logo.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let (tx, rx) = crossbeam_channel::bounded(32);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("vox-io")
            .enable_time()
            .build()?;
        let mut app = Self {
            cfg,
            cfg_path,
            page: Page::Studio,
            theme,
            logo: texture,
            runtime,
            tx,
            rx,
            devices: Devices::default(),
            scanning: false,
            transfer: None,
            files: vec![],
            cache: Cache::default(),
            run: None,
            running_settings: None,
            settings_tab: SettingsTab::default(),
            monitor: Monitor::default(),
            pending_record: false,
            next_speaker: None,
            closing: false,
            stopping: false,
            camera: None,
            frame_at: None,
            transcript: Transcript::default(),
            review: Transcript::default(),
            history: vec![],
            profiles: vec![],
            dialog: None,
            toast: None,
            config_dirty: None,
            save_failed: false,
            fps: (Instant::now(), 0, 0.),
            active_input: vec![0.; 42],
            last_meter: Instant::now(),
            last_saved: None,
            sample_target: None,
            storage_lock: None,
            storage_error: None,
            history_request: 0,
            #[cfg(feature = "qa")]
            qa,
        };
        app.restore_storage(ctx);
        app.scan(ctx);
        Ok(app)
    }
    fn open_storage(&mut self) -> Result<()> {
        let lease = storage::acquire(&self.cfg.storage)?;
        let sessions = session_store::Store::open(&self.cfg.storage)?;
        if let Err(e) = sessions.prune_recordings(self.cfg.retention_days) {
            self.error(format!(
                "Some expired recordings could not be removed. {e:#}"
            ));
        }
        self.history = sessions.history()?;
        self.storage_lock = Some(lease);
        self.refresh_models();
        if let Err(e) = self.refresh_profiles() {
            self.error(e);
        }
        Ok(())
    }
    fn refresh_profiles(&mut self) -> Result<()> {
        self.profiles = identity_store::Store::open(&self.cfg.storage)?.list()?;
        if let Some(run) = &self.run {
            run.update_profiles(self.profiles.clone(), self.cfg.recognize);
        }
        Ok(())
    }
    fn refresh_history(&mut self) -> Result<()> {
        self.history = session_store::Store::open(&self.cfg.storage)?.history()?;
        if let Some(current) = self.transcript.session.as_mut()
            && let Some(s) = self.history.iter().find(|x| x.id == current.id)
        {
            *current = s.clone();
        }
        Ok(())
    }
    fn installed(&self, id: &str) -> bool {
        self.files.iter().any(|key| key == id)
    }
    fn refresh_models(&mut self) {
        let lib = self.cfg.library();
        self.files = CATALOG
            .iter()
            .filter(|e| lib.present(&e.id))
            .map(|e| e.id.clone())
            .collect();
    }
    fn notify(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), false, Instant::now()));
    }
    fn error(&mut self, e: impl std::fmt::Display) {
        self.toast = Some((format!("{e:#}"), true, Instant::now()));
    }
    fn model_changed(&mut self) {
        // A pending import may finish after a newer choice in Studio or Settings.
        if let Some(transfer) = &mut self.transfer {
            transfer.activate = false;
        }
        self.cache.clear();
        self.dirty();
    }
    fn dirty(&mut self) {
        self.config_dirty = Some(Instant::now());
        self.save_failed = false;
    }
    fn persist(&mut self) {
        match self.cfg.save(&self.cfg_path) {
            Ok(()) => {
                self.config_dirty = None;
                self.save_failed = false;
            }
            Err(e) => {
                self.save_failed = true;
                self.error(format!("Could not save your settings. {e:#}"));
            }
        }
    }
    fn theme_toggle(&mut self, ctx: &Context) {
        self.cfg.light = !self.cfg.light;
        self.theme = Theme::new(self.cfg.light);
        self.theme.apply(ctx);
        self.dirty();
    }
    // Preferences can change while a worker is still using the original inputs.
    fn active_settings(&self) -> &Settings {
        self.running_settings.as_ref().unwrap_or(&self.cfg)
    }
    fn recording(&self) -> bool {
        self.run.is_some() && self.monitor.session.is_some()
    }
    fn start(&mut self, record: bool) {
        if self.run.is_some() {
            return;
        }
        if record && !self.installed(&self.cfg.model) {
            self.page = Page::Models;
            return;
        }
        self.review.stop_playback();
        self.transcript.stop_playback();
        if record {
            self.transcript = Transcript::default();
        }
        self.camera = None;
        self.frame_at = None;
        self.last_saved = None;
        self.stopping = false;
        self.monitor = Monitor::default();
        self.page = Page::Studio;
        self.toast = None;
        #[cfg(feature = "qa")]
        let replay = self.qa.as_ref().and_then(|q| q.replay.clone());
        #[cfg(feature = "qa")]
        if std::env::var_os("VOXTRACK_QA").is_some() && replay.is_none() {
            self.error("QA requires a replay source.");
            return;
        }
        #[cfg(not(feature = "qa"))]
        let replay = None;
        let mut settings = self.cfg.clone();
        if crate::startup::cpu_safe() {
            settings.speech = Backend::Cpu;
            settings.vision = Backend::Cpu;
        }
        let result = if let Some(label) = self.next_speaker.as_deref().filter(|_| record) {
            Engine::record_as(settings.clone(), replay, self.cache.clone(), label)
        } else {
            Engine::start(settings.clone(), record, replay, self.cache.clone())
        };
        match result {
            Ok(run) => {
                if record {
                    self.next_speaker = None;
                }
                self.running_settings = Some(settings);
                self.run = Some(run);
            }
            Err(e) => self.error(e),
        }
    }
    fn stop(&mut self) {
        if let Some(run) = self.run.as_ref() {
            run.stop();
            self.stopping = true;
        }
    }
    fn set_page(&mut self, new: Page) {
        if self.page != new {
            self.history_request = self.history_request.wrapping_add(1);
            self.review.stop_playback();
            self.transcript.stop_playback();
            self.page = new;
            if matches!(new, Page::History)
                && let Err(e) = self.refresh_history()
            {
                self.error(e);
            }
            if new == Page::Models {
                self.refresh_models();
            }
            if new == Page::People
                && let Err(e) = self.refresh_profiles()
            {
                self.error(e);
            }
        }
    }
    fn tick(&mut self, ctx: &Context) {
        self.events(ctx);
        if !self.save_failed
            && self
                .config_dirty
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(180))
        {
            self.persist();
        }
        if let Some(run) = &self.run {
            // Once the worker reports completion, read its terminal state and
            // all remaining lines together before retiring this engine.
            let done = run.is_done();
            let monitor = run.monitor();
            let problem = run.problem();
            let rows = run.new_segments(self.transcript.rows.len());
            if let Some(frame) = run.preview()
                && self.page == Page::Studio
                && self.frame_at != Some(frame.at)
            {
                let image = egui::ColorImage::from_rgb([frame.width, frame.height], &frame.rgb);
                match &mut self.camera {
                    Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                    None => {
                        self.camera =
                            Some(ctx.load_texture("Preview", image, egui::TextureOptions::LINEAR))
                    }
                }
                self.frame_at = Some(frame.at);
            }
            if !monitor.camera_ok {
                self.camera = None;
                self.frame_at = None;
            }
            if let Some(session_id) = monitor.session
                && self.transcript.session.is_none()
                && let Err(e) = self.refresh_current(session_id)
            {
                self.error(e);
            }
            self.transcript.rows.extend(rows);
            if let Some(ref mut session) = self.transcript.session
                && monitor.session == Some(session.id)
            {
                session.count = self.transcript.rows.len();
                session.duration_ms = monitor.elapsed;
            }
            if let Some(problem) = problem {
                self.error(problem);
            }
            if monitor.saved_profile.is_none() {
                self.last_saved = None;
            }
            if monitor.saved_profile.is_some() && monitor.saved_profile != self.last_saved {
                self.last_saved = monitor.saved_profile;
                match self.refresh_profiles() {
                    Ok(()) => self.notify("Enrollment saved on this device"),
                    Err(e) => self.error(e),
                }
            }
            if self.last_meter.elapsed() >= Duration::from_millis(60) {
                self.active_input.rotate_left(1);
                *self.active_input.last_mut().unwrap() = monitor.level;
                self.last_meter = Instant::now();
            }
            self.monitor = monitor;
            if done {
                self.run.take();
                self.running_settings = None;
                self.sample_target = None;
                self.stopping = false;
                self.camera = None;
                self.frame_at = None;
                self.active_input.fill(0.);
                if self.monitor.phase == Phase::Failed {
                    self.error(self.monitor.message.clone());
                }
                if let Err(e) = self.refresh_history() {
                    self.error(e);
                }
                if self.pending_record && !self.closing {
                    self.pending_record = false;
                    self.start(true);
                }
            }
        }
        // Studio and Settings share the same camera preferences. End the
        // old preview on a change and leave opening a device to the user.
        if self.monitor.phase == Phase::Preview
            && !self.stopping
            && let Some(live) = self.running_settings.as_ref()
        {
            let a = &live.camera;
            let b = &self.cfg.camera;
            if self.cfg.use_camera != live.use_camera
                || a.id != b.id
                || (a.width, a.height, a.fps) != (b.width, b.height, b.fps)
            {
                self.stop();
                if self.cfg.use_camera {
                    self.notify("Camera settings changed. Preview ended.");
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && (self.run.is_some() || self.transfer.is_some())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
            self.stop();
            if let Some(t) = &self.transfer {
                t.cancel.store(true, Ordering::Relaxed);
            }
        }
        if self.closing && self.run.is_none() && self.transfer.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let busy = self.run.is_some() || self.transcript.playing() || self.review.playing();
        if busy {
            ctx.request_repaint();
        } else if self.transfer.is_some()
            || (self.config_dirty.is_some() && !self.save_failed)
            || self.toast.is_some()
            || self.dialog.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }
    fn refresh_current(&mut self, id: i64) -> Result<()> {
        self.refresh_history()?;
        self.transcript.session = self.history.iter().find(|s| s.id == id).cloned();
        Ok(())
    }
    fn current(&mut self) -> &mut Transcript {
        if self.page == Page::Review {
            &mut self.review
        } else {
            &mut self.transcript
        }
    }
    /// The status strip has a reserved slot. A notice must never steal a
    /// click from the input controls, the recording timer or the save retry.
    fn notice(&mut self, ui: &Ui, slot: Rect) -> bool {
        let Some((s, error, t)) = &self.toast else {
            return false;
        };
        let ttl = Duration::from_secs(if *error { 12 } else { 4 });
        if t.elapsed() > ttl {
            self.toast = None;
            return false;
        }
        let p = self.theme;
        let fg = if *error { p.orange } else { p.mint };
        let width = (measure(ui, s, regular(13.)) + 70.).min(slot.width());
        let r = rect(slot.left(), slot.center().y - 16., width, 32.);
        ui.painter().rect_filled(r, 8, tint(fg, 20));
        icon(
            ui,
            r.left_center() + vec2(16., 0.),
            if *error {
                ic::WARNING_CIRCLE
            } else {
                ic::CHECK_CIRCLE
            },
            18.,
            fg,
        );
        single(
            ui,
            at(r, 32., 0., r.width() - 64., r.height()),
            s,
            regular(13.),
            p.fg,
        );
        icon(ui, r.right_center() - vec2(15., 0.), ic::X, 14., p.dim);
        if hit(ui, r, "dismiss-message").on_hover_text(s).clicked() {
            self.toast = None;
        }
        true
    }
}

impl eframe::App for Desktop {
    #[cfg(feature = "qa")]
    fn raw_input_hook(&mut self, _: &Context, input: &mut egui::RawInput) {
        if let Some(q) = &mut self.qa {
            q.events(input);
        }
    }
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
    }
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.fps.1 += 1;
        if self.fps.0.elapsed() >= Duration::from_secs(1) {
            self.fps.2 = self.fps.1 as f32 / self.fps.0.elapsed().as_secs_f32();
            self.fps.0 = Instant::now();
            self.fps.1 = 0;
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, self.theme.bg);
        if self.storage_error.is_some() {
            self.recover_storage(ui);
            self.dialogs(ui.ctx());
            self.notice(
                ui,
                rect(
                    full.left() + 16.,
                    full.bottom() - 46.,
                    full.width() - 32.,
                    40.,
                ),
            );
            #[cfg(feature = "qa")]
            self.check_render(ui.ctx());
            return;
        }
        let body = self.navigation(ui, full);
        match self.page {
            Page::Studio => self.studio(ui, body),
            Page::People => self.people(ui, body),
            Page::Models => self.models(ui, body),
            Page::Settings => self.settings(ui, body),
            Page::History => self.history(ui, body),
            Page::Review => self.review_page(ui, body),
        }
        // A change can arrive after this frame's tick, immediately before idle.
        if self.config_dirty.is_some() && !self.save_failed {
            ui.ctx().request_repaint_after(Duration::from_millis(180));
        }
        self.dialogs(ui.ctx());
        if self.toast.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
        #[cfg(feature = "qa")]
        self.check_render(ui.ctx());
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.config_dirty.is_some() {
            self.persist();
        }
        self.stop();
        if let Some(t) = &self.transfer {
            t.cancel.store(true, Ordering::Relaxed);
        }
    }
}
