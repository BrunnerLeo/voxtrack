//! Native-render smoke test. Compiled only with the explicit "qa" feature.
//! Every session uses a licensed replay and an isolated, newly created folder.
use super::*;
mod selectors;
use anyhow::ensure;
use std::{env, fs};
pub(super) struct Review {
    pub replay: Option<engine::Replay>,
    dir: PathBuf,
    index: usize,
    deadline: Instant,
    due: Instant,
    done: Arc<AtomicBool>,
    static_only: bool,
    selectors: bool,
    reopen: bool,
    profiles: bool,
    frames: Vec<f32>,
    before_batch: Vec<Segment>,
    suggestion_verified: bool,
    reasons_verified: bool,
    captured: bool,
    hold_storage: Option<std::fs::File>,
    events: std::collections::VecDeque<egui::Event>,
}
impl Review {
    pub(super) fn from_env(path: &mut PathBuf) -> Result<Option<Self>> {
        let Some(dir) = env::var_os("VOXTRACK_QA") else {
            return Ok(None);
        };
        let dir = PathBuf::from(dir);
        ensure!(dir.is_absolute(), "Use an absolute QA path");
        fs::create_dir(&dir).context("Use an unused QA output folder")?;
        let selectors = env::var_os("VOXTRACK_QA_SELECTORS").is_some();
        let reopen = selectors && env::var_os("VOXTRACK_QA_REOPEN").is_some();
        if reopen {
            let previous = dir.parent().context("Missing selector output")?;
            ensure!(
                previous.join("result.json").is_file(),
                "First launch did not finish"
            );
            *path = previous.join("settings.json");
            ensure!(
                Settings::load(path)?.storage == previous.join("data"),
                "Expected isolated selector settings"
            );
        } else {
            *path = dir.join("settings.json");
            Settings {
                storage: dir.join("data"),
                ..Default::default()
            }
            .save(path)?;
        }
        let stem =
            PathBuf::from(env::var_os("VOXTRACK_FIXTURES").context("Set VOXTRACK_FIXTURES")?)
                .join("en");
        let replay = engine::Replay {
            stem,
            width: 640,
            height: 360,
            // The CPU-only Small pipeline can take most of the first clip
            // to save a line. Leave time to interact with a live face.
            repeats: if crate::startup::cpu_safe() { 2 } else { 1 },
        };
        let static_only = env::var_os("VOXTRACK_QA_STATIC").is_some();
        if !static_only {
            replay.validate(true)?;
        }
        let hold_storage = if reopen {
            None
        } else {
            Some(storage::acquire(&dir.join("data"))?)
        };
        Ok(Some(Self {
            hold_storage,
            replay: Some(replay),
            dir,
            index: 0,
            deadline: Instant::now() + Duration::from_secs(180),
            due: Instant::now() + Duration::from_millis(450),
            done: Arc::new(AtomicBool::new(true)),
            static_only,
            selectors,
            reopen,
            profiles: env::var_os("VOXTRACK_QA_PROFILES").is_some() && !static_only,
            frames: vec![],
            before_batch: vec![],
            suggestion_verified: false,
            reasons_verified: false,
            captured: false,
            events: Default::default(),
        }))
    }
    pub(super) fn events(&mut self, input: &mut egui::RawInput) {
        // Feed only this window. These events never reach OS input devices.
        input.events.clear();
        if let Some(event) = self.events.pop_front() {
            input.events.push(event);
        }
    }
    fn click(&mut self, ctx: &Context, id: impl std::hash::Hash + std::fmt::Debug) -> Result<()> {
        let r: Rect = ctx
            .data_mut(|d| d.get_temp(Id::unique(("qa-rect", &id))))
            .with_context(|| format!("Missing widget {id:?}"))?;
        let pos = r.center();
        self.events.push_back(egui::Event::PointerMoved(pos));
        for pressed in [true, false] {
            self.events.push_back(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        Ok(())
    }
    fn type_text(&mut self, text: &str) {
        self.events.push_back(egui::Event::Text(text.into()));
    }
    fn capture(&mut self, ctx: &Context, label: &str) {
        let dir = self.dir.clone();
        let filename = dir.join(format!("{label}.png"));
        let done = self.done.clone();
        done.store(false, Ordering::Release);
        ctx.request_screenshot(move |img| {
            let pixels: Vec<_> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            if let Err(e) = image::save_buffer(
                filename,
                &pixels,
                img.width() as u32,
                img.height() as u32,
                image::ColorType::Rgba8,
            ) {
                let _ = fs::write(dir.join("error.txt"), e.to_string());
            }
            done.store(true, Ordering::Release);
        });
    }
}
impl Desktop {
    pub(super) fn check_render(&mut self, ctx: &Context) {
        let Some(mut qa) = self.qa.take() else { return };
        if self.recording() && self.monitor.elapsed > 2000 {
            qa.frames.push(ctx.input(|i| i.unstable_dt));
        }
        ctx.request_repaint();
        let now = Instant::now();
        if now >= qa.deadline || self.monitor.phase == Phase::Failed {
            let _ = fs::write(
                qa.dir.join("error.txt"),
                format!("Step {}. {}", qa.index, self.monitor.message),
            );
            self.stop();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if now >= qa.due && qa.done.load(Ordering::Acquire) && qa.events.is_empty() {
            let result = self.render_step(ctx, &mut qa);
            if let Err(e) = result {
                let _ = fs::write(
                    qa.dir.join("error.txt"),
                    format!("Step {}. {e:#}", qa.index),
                );
                self.stop();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.qa = Some(qa);

            return;
        }
        self.qa = Some(qa);
    }
    fn render_step(&mut self, ctx: &Context, q: &mut Review) -> Result<()> {
        // eframe delivers screenshot requests on the following swap. Keep the
        // current view unchanged until the PNG has been written.
        macro_rules! snapshot {
            ($label:expr) => {
                if !q.captured {
                    q.captured = true;
                    q.capture(ctx, $label);
                    return Ok(());
                }
            };
        }
        if q.hold_storage.is_some() {
            ensure!(
                self.storage_error.is_some() && self.storage_lock.is_none(),
                "Second writer should be blocked"
            );
            snapshot!("recovery");
            q.hold_storage.take();
            q.click(ctx, "retry-storage")?;
            q.captured = false;
            q.due = Instant::now() + Duration::from_millis(220);
            return Ok(());
        }
        if q.selectors && q.index < 99 {
            return self.exercise_selectors(ctx, q);
        }
        match q.index {
            0 => {
                ensure!(
                    self.storage_error.is_none() && self.storage_lock.is_some(),
                    "Storage retry failed"
                );
                snapshot!("initial");
                q.click(ctx, "Models")?;
            }
            1 => {
                ensure!(self.page == Page::Models, "Models navigation");
                snapshot!("models");
                q.click(ctx, "download-all")?;
            }
            2 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Setup(_))),
                    "Setup dialog"
                );
                snapshot!("setup");
                q.click(ctx, "cancel")?;
            }
            3 => {
                ensure!(self.dialog.is_none(), "Cancel setup");
                q.click(ctx, "Participants")?;
            }
            4 => {
                ensure!(self.page == Page::People, "Participants navigation");
                snapshot!("participants");
                q.click(ctx, "settings")?;
            }
            5 => {
                ensure!(self.page == Page::Settings, "Settings navigation");
                snapshot!("settings");
                q.click(ctx, "theme")?;
                q.click(ctx, "Studio")?;
            }
            6 => {
                ensure!(self.page == Page::Studio && self.cfg.light, "Light theme");
                snapshot!("light");
                q.click(ctx, "theme")?;
                q.events.push_back(egui::Event::PointerGone);
                if q.static_only {
                    q.index = 98;
                } else {
                    let source = PathBuf::from(
                        env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?,
                    );
                    self.install(
                        ctx,
                        ["small", "yunet", "light-asd", "sface"]
                            .map(String::from)
                            .to_vec(),
                        Some(source),
                    );
                }
            }
            7 => {
                if self.transfer.is_some() || self.config_dirty.is_some() {
                    return Ok(());
                }
                ensure!(self.files.len() == 4, "Offline model installation failed");
                self.toast = None;
                snapshot!("ready");
                q.click(ctx, "studio-model")?;
                q.index = 77;
            }
            78 => {
                let tiny = CATALOG
                    .iter()
                    .filter(|e| e.role == "Speech")
                    .position(|e| e.id == "tiny")
                    .context("Missing Tiny")?;
                q.click(ctx, ("option", "studio-model", tiny))?;
            }
            79 => {
                ensure!(
                    self.cfg.model == "tiny" && !self.installed("tiny") && self.transfer.is_none()
                );
                snapshot!("installed-alternative");
                q.click(ctx, "use-installed")?;
            }
            80 => {
                ensure!(
                    self.installed(&self.cfg.model)
                        && self.transfer.is_none()
                        && self.run.is_none(),
                    "Switching back to the installed model should not start a download or capture"
                );
                q.click(ctx, "preview")?;
            }
            81 => {
                ensure!(self.run.is_some(), "Camera preview failed");
                if self.monitor.faces.is_empty() {
                    return Ok(());
                }
                ensure!(
                    self.monitor.phase == Phase::Preview
                        && !self.monitor.mic_ok
                        && self.monitor.session.is_none(),
                    "Preview opened the microphone or a session"
                );
                snapshot!("preview");
                q.click(ctx, "language")?;
                q.index = 59;
            }
            60 => {
                ensure!(self.monitor.phase == Phase::Preview && egui::Popup::is_any_open(ctx));
                q.click(ctx, ("option", "language", 2usize))?;
            }
            61 => {
                ensure!(
                    self.cfg.language == Language::English
                        && self.monitor.phase == Phase::Preview
                        && !self.monitor.mic_ok
                );
                q.click(ctx, "record")?;
            }
            62 => {
                if !self.recording() || self.monitor.phase != Phase::Recording {
                    ensure!(
                        self.run.is_some() || self.pending_record,
                        "Recording never started"
                    );
                    return Ok(());
                }
                ensure!(self.active_settings().language == Language::English);
                q.click(ctx, "settings")?;
            }
            63 => {
                ensure!(self.page == Page::Settings && self.recording());
                q.click(ctx, "language-setting")?;
            }
            64 => q.click(ctx, ("option", "language-setting", 1usize))?,
            65 => {
                ensure!(
                    self.cfg.language == Language::German
                        && self.active_settings().language == Language::English,
                    "New preference replaced a live input"
                );
                snapshot!("live-settings");
                q.click(ctx, "return-to-studio")?;
                q.index = 7;
            }
            8 => {
                ensure!(self.page == Page::Studio, "Return to recording");
                if self.monitor.elapsed < 5400
                    || self.monitor.faces.is_empty()
                    || self.transcript.rows.is_empty()
                {
                    ensure!(self.run.is_some(), "No face or final transcript in replay");
                    return Ok(());
                }
                snapshot!("live");
                q.click(ctx, ("face-box", self.monitor.faces[0].track))?;
            }
            9 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Face { consent: false, .. })),
                    "Face selection should start unchecked"
                );
                snapshot!("face");
                q.click(ctx, "new-name")?;
                q.type_text("Guest");
            }
            10 => {
                ensure!(
                    matches!(self.dialog,Some(Dialog::Face{ref name,consent:false,..}) if name=="Guest"),
                    "Name input failed"
                );
                q.click(ctx, "assign")?;
            }
            11 => {
                if self.monitor.faces.iter().all(|f| f.name != "Guest") {
                    ensure!(self.run.is_some(), "Temporary label failed");
                    return Ok(());
                }
                ensure!(
                    self.profiles.is_empty(),
                    "Temporary label created a profile"
                );
                snapshot!("temporary");
                q.click(ctx, "stats")?;
            }
            12 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Metrics)),
                    "Performance panel"
                );
                snapshot!("performance");
                q.click(ctx, "confirm")?;
            }
            13 => {
                if self.run.is_some() {
                    return Ok(());
                }
                ensure!(self.dialog.is_none(), "Close performance panel");
                snapshot!("finished");
                let session = self.transcript.session.as_ref().context("No session")?;
                let rows = session_store::Store::open(&self.cfg.storage)?.load(session.id)?;
                ensure!(
                    rows == self.transcript.rows && rows.len() >= 2,
                    "Session persistence mismatch"
                );
                ensure!(
                    identity_store::Store::open(&self.cfg.storage)?
                        .list()?
                        .is_empty(),
                    "Unexpected persistent profile"
                );
                q.click(ctx, "History")?;
            }
            14 => {
                ensure!(self.page == Page::History, "History navigation");
                snapshot!("history");
                q.click(ctx, ("history", self.history[0].id))?;
            }
            15 => {
                if self.page != Page::Review {
                    return Ok(());
                }
                snapshot!("review");
                q.click(ctx, ("who", 0usize))?;
                q.index = 81;
            }
            82 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Correct(_)))
                        && self.review.selected == BTreeSet::from([0]),
                    "Clicking a speaker should target one line"
                );
                q.click(ctx, "speaker-list")?;
            }
            83 => q.click(ctx, ("option", "speaker-list", 1usize))?,
            84 => {
                ensure!(matches!(self.dialog,Some(Dialog::Correct(ref label)) if label=="Unknown"));
                q.click(ctx, "confirm")?;
            }
            85 => {
                ensure!(self.dialog.is_none() && self.review.rows[0].speaker.name == "Unknown");
                self.toast = None;
                snapshot!("unknown");
                q.click(ctx, "fix-unknown")?;
            }
            86 => {
                let expected: BTreeSet<_> = self
                    .review
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        r.speaker.name == "Unknown"
                            && r.speaker.track.is_none()
                            && r.speaker.profile.is_none()
                    })
                    .map(|(i, _)| i)
                    .collect();
                ensure!(
                    expected.contains(&0)
                        && self.review.selected == expected
                        && matches!(self.dialog, Some(Dialog::Correct(_))),
                    "Unknown selection mismatch"
                );
                q.click(ctx, "speaker-name")?;
                q.type_text("Narrator");
            }
            87 => {
                ensure!(
                    matches!(self.dialog,Some(Dialog::Correct(ref label)) if label=="Narrator")
                );
                snapshot!("assign-unknown");
                q.before_batch = self.review.rows.clone();
                q.click(ctx, "confirm")?;
            }
            88 => {
                let saved =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    self.review.rows == saved
                        && self.transcript.rows == saved
                        && q.before_batch.len() == saved.len()
                );
                for (mut before, after) in q.before_batch.drain(..).zip(&saved) {
                    if before.speaker.name == "Unknown"
                        && before.speaker.track.is_none()
                        && before.speaker.profile.is_none()
                    {
                        before.speaker = Speaker {
                            name: "Narrator".into(),
                            corrected: true,
                            confidence: 1.,
                            ..Default::default()
                        };
                    }
                    ensure!(
                        &before == after,
                        "Batch assignment touched the wrong line or altered words"
                    );
                }
                self.toast = None;
                q.click(ctx, ("row", 0usize))?;
                q.index = 15;
            }
            16 => {
                ensure!(self.review.selected.contains(&0), "Select row 1");
                q.click(ctx, ("row", 1usize))?;
            }
            17 => {
                ensure!(self.review.selected.len() == 2, "Select row 2");
                q.click(ctx, "correct")?;
            }
            18 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Correct(_))),
                    "Correction action"
                );
                q.click(ctx, "speaker-list")?;
                q.index = 65;
            }
            66 => q.click(ctx, ("option", "speaker-list", 2usize))?,
            67 => {
                ensure!(
                    matches!(self.dialog,Some(Dialog::Correct(ref label)) if label=="Off-camera")
                );
                q.click(ctx, "speaker-list")?;
            }
            68 => q.click(ctx, ("option", "speaker-list", 0usize))?,
            69 => {
                ensure!(matches!(self.dialog,Some(Dialog::Correct(ref label)) if label.is_empty()));
                q.click(ctx, "speaker-name")?;
                q.type_text("Reviewer");
                q.index = 18;
            }
            19 => {
                snapshot!("correction");
                q.click(ctx, "confirm")?;
            }
            20 => {
                let saved =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    self.review.rows == saved
                        && self.transcript.rows == saved
                        && saved[..2]
                            .iter()
                            .all(|row| row.speaker.corrected && row.speaker.name == "Reviewer"),
                    "Batch edit mismatch"
                );
                self.toast = None;
                q.click(ctx, "find")?;
            }
            21 => {
                ensure!(self.review.find, "Search action");
                q.click(ctx, "filter")?;
                q.type_text("reviewer");
            }
            22 => {
                ensure!(self.review.query == "reviewer", "Search query");
                snapshot!("search");
                q.click(ctx, "export")?;
            }
            23 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Export(_))),
                    "Export options"
                );
                snapshot!("export");
                q.click(ctx, "cancel")?;
            }
            24 => {
                self.set_page(Page::Studio);
                self.theme_toggle(ctx);
            }
            25 => {
                snapshot!("light-complete");
                if q.profiles {
                    q.click(ctx, "Participants")?;
                } else {
                    q.index = 98;
                }
            }
            26 => {
                ensure!(
                    self.page == Page::People && self.profiles.is_empty() && !self.cfg.recognize,
                    "Expected a new isolated gallery"
                );
                q.click(ctx, "add-person")?;
            }
            27 => {
                ensure!(self.run.is_some(), "Expected an isolated replay preview");
                let Some(face) = self.monitor.faces.first() else {
                    return Ok(());
                };
                ensure!(self.monitor.session.is_none() && !self.monitor.mic_ok);
                q.click(ctx, ("face-box", face.track))?;
            }
            28 => {
                ensure!(matches!(
                    self.dialog,
                    Some(Dialog::Face {
                        consent: false,
                        target: None,
                        ..
                    })
                ));
                q.click(ctx, "new-name")?;
                q.type_text("Fixture");
            }
            29 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Face { consent: false, ref name, .. }) if name == "Fixture")
                );
                q.click(ctx, "enrollment-consent")?;
            }
            30 => {
                ensure!(matches!(
                    self.dialog,
                    Some(Dialog::Face { consent: true, .. })
                ));
                // A changed identity must require a fresh confirmation.
                q.click(ctx, "new-name")?;
                q.type_text(" A");
            }
            31 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Face { consent: false, ref name, .. }) if name == "Fixture A")
                );
                q.click(ctx, "enrollment-consent")?;
            }
            32 => {
                ensure!(matches!(
                    self.dialog,
                    Some(Dialog::Face { consent: true, .. })
                ));
                q.click(ctx, "confirm")?;
            }
            33 => {
                ensure!(self.run.is_some(), "First enrollment did not complete");
                let Some(person) = self.profiles.first() else {
                    return Ok(());
                };
                ensure!(person.samples.len() == 4 && person.name == "Fixture A");
                ensure!(!self.cfg.recognize && self.monitor.saved_profile == Some(person.id));
                self.toast = None;
                q.click(ctx, "end-preview")?;
            }
            34 => {
                if self.run.is_some() {
                    return Ok(());
                }
                q.click(ctx, "Participants")?;
            }
            35 => {
                let person = self.profiles.first().context("New gallery is empty")?;
                ensure!(self.page == Page::People && person.enabled);
                snapshot!("enrolled");
                q.click(ctx, ("rename", person.id))?;
            }
            36 => {
                ensure!(matches!(self.dialog, Some(Dialog::Rename(..))));
                q.click(ctx, "rename")?;
                q.type_text("B");
            }
            37 => {
                ensure!(matches!(self.dialog, Some(Dialog::Rename(_, ref s)) if s == "Fixture AB"));
                q.click(ctx, "confirm")?;
            }
            38 => {
                let person = self.profiles.first().context("Rename lost the profile")?;
                ensure!(person.name == "Fixture AB");
                q.click(ctx, ("enabled", person.id))?;
            }
            39 => {
                let saved = identity_store::Store::open(&self.cfg.storage)?.list()?;
                ensure!(saved.len() == 1 && !saved[0].enabled && saved[0].name == "Fixture AB");
                q.click(ctx, ("enabled", saved[0].id))?;
            }
            40 => {
                ensure!(self.profiles[0].enabled);
                q.click(ctx, "recognize")?;
            }
            41 => {
                ensure!(self.cfg.recognize);
                q.click(ctx, ("samples", self.profiles[0].id))?;
            }
            42 => {
                ensure!(matches!(self.dialog, Some(Dialog::SampleHelp(_))));
                q.click(ctx, "confirm")?;
            }
            43 => {
                ensure!(self.run.is_some(), "No match in a new preview");
                let Some(face) = self
                    .monitor
                    .faces
                    .iter()
                    .find(|f| f.profile == Some(self.profiles[0].id))
                else {
                    return Ok(());
                };
                ensure!(face.name == "Fixture AB" && self.monitor.phase == Phase::Preview);
                q.click(ctx, ("face-box", face.track))?;
            }
            44 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Face { consent: false, target: Some(id), .. }) if id == self.profiles[0].id)
                );
                q.click(ctx, "enrollment-consent")?;
            }
            45 => {
                ensure!(matches!(
                    self.dialog,
                    Some(Dialog::Face { consent: true, .. })
                ));
                q.click(ctx, "enroll-target")?;
                q.index = 69;
            }
            70 => q.click(ctx, ("option", "enroll-target", 0usize))?,
            71 => {
                ensure!(matches!(
                    self.dialog,
                    Some(Dialog::Face {
                        target: None,
                        consent: false,
                        ..
                    })
                ));
                q.click(ctx, "enroll-target")?;
            }
            72 => q.click(ctx, ("option", "enroll-target", 1usize))?,
            73 => {
                ensure!(
                    matches!(self.dialog,Some(Dialog::Face { target:Some(id), consent:false, .. }) if id==self.profiles[0].id)
                );
                q.click(ctx, "enrollment-consent")?;
            }
            74 => {
                ensure!(matches!(
                    self.dialog,
                    Some(Dialog::Face { consent: true, .. })
                ));
                q.click(ctx, "confirm")?;
                q.index = 45;
            }
            46 => {
                ensure!(self.run.is_some(), "Additional enrollment did not complete");
                if self.profiles[0].samples.len() < 8 {
                    return Ok(());
                }
                ensure!(self.profiles.len() == 1 && self.profiles[0].samples.len() == 8);
                self.toast = None;
                q.click(ctx, "configure-inputs")?;
                q.index = 74;
            }
            75 => {
                ensure!(self.page == Page::Settings && self.settings_tab == SettingsTab::Devices);
                ensure!(self.monitor.phase == Phase::Preview && !self.monitor.mic_ok);
                q.click(ctx, "rate")?;
            }
            76 => q.click(ctx, ("option", "rate", 1usize))?,
            77 => {
                ensure!(self.cfg.camera.fps == 24);
                ensure!(
                    self.stopping || self.run.is_none(),
                    "Changing camera mode kept an old preview live"
                );
                q.index = 46;
            }
            47 => {
                if self.run.is_some() {
                    return Ok(());
                }
                q.click(ctx, "Participants")?;
            }
            48 => {
                ensure!(self.page == Page::People);
                q.click(ctx, "recognize")?;
            }
            49 => {
                ensure!(!self.cfg.recognize);
                q.click(ctx, ("delete", self.profiles[0].id))?;
            }
            50 => {
                ensure!(matches!(self.dialog, Some(Dialog::RemoveProfile(_))));
                q.click(ctx, "confirm")?;
            }
            51 => {
                ensure!(
                    self.profiles.is_empty()
                        && identity_store::Store::open(&self.cfg.storage)?
                            .list()?
                            .is_empty(),
                    "Gallery deletion failed"
                );
                ensure!(
                    self.history.len() == 1,
                    "Preview unexpectedly created a new session"
                );
                q.click(ctx, "Studio")?;
            }
            52 => {
                ensure!(self.page == Page::Studio);
                q.click(ctx, "camera-pick")?;
            }
            53 => q.click(ctx, ("option", "camera-pick", self.camera_options().len()))?,
            54 => {
                ensure!(!self.cfg.use_camera);
                q.click(ctx, "language")?;
            }
            55 => q.click(ctx, ("option", "language", 2usize))?,
            56 => {
                ensure!(self.cfg.language == Language::English);
                q.click(ctx, "one-speaker")?;
            }
            57 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Solo(_))) && self.next_speaker.is_none()
                );
                q.click(ctx, "speaker-name")?;
                q.type_text("Presenter");
            }
            58 => {
                ensure!(matches!(self.dialog,Some(Dialog::Solo(ref s)) if s=="Presenter"));
                snapshot!("one-speaker");
                q.click(ctx, "confirm")?;
            }
            59 => {
                ensure!(
                    self.dialog.is_none()
                        && self.next_speaker.as_deref() == Some("Presenter")
                        && self.run.is_none()
                );
                snapshot!("armed");
                q.click(ctx, "clear-solo")?;
                q.index = 88;
            }
            89 => {
                ensure!(self.next_speaker.is_none(), "Clear one speaker");
                q.click(ctx, "one-speaker")?;
            }
            90 => {
                ensure!(matches!(self.dialog,Some(Dialog::Solo(ref s)) if s.is_empty()));
                q.click(ctx, "speaker-name")?;
                q.type_text("Narrator");
            }
            91 => q.click(ctx, "confirm")?,
            92 => {
                ensure!(self.next_speaker.as_deref() == Some("Narrator") && self.run.is_none());
                q.click(ctx, "record")?;
            }
            93 => {
                ensure!(
                    self.next_speaker.is_none()
                        && self.run.as_ref().and_then(Engine::single_speaker) == Some("Narrator"),
                    "One speaker was not transferred to the recording"
                );
                if self.transcript.rows.is_empty() {
                    return Ok(());
                }
                ensure!(!self.monitor.camera_ok && self.monitor.metrics.attribution.manual > 0);
                snapshot!("one-speaker-live");
            }
            94 => {
                if self.run.is_some() {
                    return Ok(());
                }
                ensure!(
                    self.history.len() == 2
                        && self.next_speaker.is_none()
                        && self.profiles.is_empty()
                );
                let saved =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    !saved.is_empty()
                        && saved == self.transcript.rows
                        && saved.iter().all(|r| r.speaker.corrected
                            && r.speaker.name == "Narrator"
                            && r.speaker.profile.is_none()
                            && r.speaker.track.is_none()),
                    "Saved solo session mismatch"
                );
                let settings = fs::read_to_string(&self.cfg_path)?;
                ensure!(
                    !settings.contains("Narrator") && !settings.contains("Presenter"),
                    "Label persisted in preferences"
                );
                snapshot!("one-speaker-finished");
                q.before_batch = saved;
                q.click(ctx, "History")?;
            }
            95 => q.click(ctx, ("history", self.history[0].id))?,
            96 => {
                if self.page != Page::Review {
                    return Ok(());
                }
                ensure!(
                    self.review.rows == q.before_batch && self.review.rows.len() >= 2,
                    "Reopening the labeled session failed"
                );
                q.click(ctx, ("who", 0usize))?;
            }
            97 => q.click(ctx, "speaker-list")?,
            98 => {
                q.click(ctx, ("option", "speaker-list", 1usize))?;
                // Step 99 is the normal exit for the shorter checks.
                q.index = 99;
            }
            100 => {
                ensure!(matches!(self.dialog,Some(Dialog::Correct(ref value)) if value=="Unknown"));
                q.click(ctx, "confirm")?;
            }
            101 => {
                ensure!(self.review.rows[0].speaker.name == "Unknown" && self.dialog.is_none());
                q.click(ctx, "fix-unknown")?;
            }
            102 => {
                ensure!(
                    self.review.selected == BTreeSet::from([0])
                        && matches!(self.dialog,Some(Dialog::Correct(ref value)) if value=="Narrator"),
                    "Single existing name was not offered"
                );
                let stored =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    stored == self.review.rows && stored[0].speaker.name == "Unknown",
                    "Offering a label must not modify the transcript"
                );
                snapshot!("speaker-suggestion");
                q.click(ctx, "confirm")?;
            }
            103 => {
                let stored =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    stored == q.before_batch
                        && stored == self.review.rows
                        && stored == self.transcript.rows,
                    "The confirmed correction did not restore the original lines and timings"
                );
                q.suggestion_verified = true;
                q.click(ctx, "Studio")?;
            }
            104 => {
                ensure!(
                    self.page == Page::Studio
                        && self.next_speaker.is_none()
                        && !self.cfg.use_camera
                        && q.replay.is_some(),
                    "Expected the next isolated audio-only replay"
                );
                q.click(ctx, "record")?;
            }
            105 => {
                if self.run.is_some() {
                    ensure!(
                        self.run.as_ref().and_then(Engine::single_speaker).is_none(),
                        "The solo label leaked into a later session"
                    );
                    return Ok(());
                }
                ensure!(self.history.len() == 3 && !self.transcript.rows.is_empty());
                let saved =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    saved == self.transcript.rows
                        && saved.iter().all(|r| r.speaker
                            == Speaker::unassigned(common::UnassignedReason::AudioOnly)),
                    "Expected an explanation for every automatic audio-only line"
                );
                snapshot!("audio-only-reasons");
                q.click(ctx, "fix-unknown")?;
            }
            106 => {
                ensure!(
                    matches!(self.dialog,Some(Dialog::Correct(ref value)) if value.is_empty())
                        && self.transcript.selected.len() == self.transcript.rows.len()
                        && self.transcript.selected_explanation().is_some(),
                    "Check the audio-only correction and the empty suggestion"
                );
                snapshot!("audio-only-explanation");
                q.click(ctx, "cancel")?;
            }
            107 => {
                ensure!(self.dialog.is_none());
                let saved =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    saved == self.transcript.rows
                        && saved.iter().all(|r| r.speaker.unassigned_reason
                            == Some(common::UnassignedReason::AudioOnly))
                );
                q.reasons_verified = true;
                q.index = 98;
            }
            _ => {
                let mut dts = q.frames.clone();
                dts.sort_unstable_by(f32::total_cmp);
                let mut data = serde_json::json!({"frames":dts.len(),"lines":self.transcript.rows.len(),"gallery_verified":q.profiles,"selectors_verified":q.selectors,"restart_verified":q.reopen});
                data["batch_unknown_verified"] = serde_json::json!(!q.static_only);
                data["one_speaker_verified"] = serde_json::json!(q.profiles);
                data["suggestion_verified"] = serde_json::json!(q.suggestion_verified);
                data["reasons_verified"] = serde_json::json!(q.reasons_verified);
                if !dts.is_empty() {
                    data["mean_fps"] =
                        serde_json::json!(dts.len() as f32 / dts.iter().sum::<f32>());
                    data["p95_ms"] = serde_json::json!(1000. * dts[dts.len() * 95 / 100]);
                }
                fs::write(q.dir.join("result.json"), serde_json::to_vec_pretty(&data)?)?;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        q.captured = false;
        q.index += 1;
        q.due = Instant::now() + Duration::from_millis(220);
        Ok(())
    }
}
