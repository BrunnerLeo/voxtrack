use super::*;
use egui::ScrollArea;

fn column(area: Rect, width: f32) -> Rect {
    let w = width.min(area.width());
    rect(area.center().x - w / 2., area.top(), w, area.height())
}
fn row(ui: &mut Ui, p: Theme, label: &str, detail: &str) -> Rect {
    let r = section(ui, 66.);
    hline(ui, r, r.bottom(), p.line);
    let w = (r.width() * 0.43).clamp(265., 430.);
    let left = r.width() - w - 24.;
    single(
        ui,
        at(r, 0., if detail.is_empty() { 21. } else { 10. }, left, 23.),
        label,
        strong(14.),
        p.fg,
    );
    if !detail.is_empty() {
        single(ui, at(r, 0., 34., left, 21.), detail, regular(12.), p.muted);
    }
    rect(r.right() - w, r.center().y - 17., w, 34.)
}
fn subheading(ui: &mut Ui, p: Theme, glyph: &str, s: &str) {
    let r = section(ui, 49.);
    icon(
        ui,
        pos2(r.left() + 11., r.center().y + 4.),
        glyph,
        19.,
        p.mint,
    );
    text(
        ui,
        pos2(r.left() + 31., r.center().y + 4.),
        s,
        strong(16.),
        p.fg,
    );
}
fn bool_row(ui: &mut Ui, p: Theme, label: &str, detail: &str, id: &str, value: &mut bool) -> bool {
    let r = row(ui, p, label, detail);
    toggle(
        ui,
        p,
        rect(r.right() - 43., r.center().y - 12., 43., 24.),
        id,
        value,
    )
}
fn opts<T: Copy>(choices: &[(T, &str)]) -> Vec<(T, String)> {
    choices.iter().map(|(v, s)| (*v, (*s).into())).collect()
}
fn inside(ui: &mut Ui, p: Theme, body: Rect, id: &str) -> Ui {
    panel(ui, body, p);
    let mut sub = child(ui, body.shrink2(vec2(21., 10.)), id);
    sub.spacing_mut().item_spacing.y = 0.;
    sub
}
impl Desktop {
    pub(super) fn models(&mut self, ui: &mut Ui, area: Rect) {
        let area = column(area, 1040.);
        let p = self.theme;
        let mut body = self.heading(
            ui,
            area,
            "Models",
            "Install once, then work offline. Every file is checked before use.",
        );
        let busy = self.transfer.is_some() || self.run.is_some();
        let mut missing = Vec::new();
        for id in [&self.cfg.model[..], "yunet", "light-asd", "sface"] {
            if !self.installed(id) {
                missing.push(id.to_owned());
            }
        }
        let call = rect(
            area.right() - 198.,
            (area.top() + body.top()) / 2. - 19.,
            198.,
            39.,
        );
        if missing.is_empty() {
            if button(
                ui,
                p,
                call,
                "open-studio",
                ic::ARROW_LEFT,
                "Back to studio",
                Kind::Subtle,
            )
            .clicked()
            {
                self.set_page(Page::Studio);
            }
        } else if self.transfer.is_none()
            && button(
                ui,
                p,
                call,
                "download-all",
                ic::DOWNLOAD_SIMPLE,
                "Set up selected kit",
                if busy { Kind::Disabled } else { Kind::Primary },
            )
            .on_hover_text("Review the selected speech model and three vision models")
            .clicked()
        {
            self.dialog = Some(Dialog::Setup(missing));
        }
        if let Some(t) = &self.transfer {
            let progress = t.progress.lock();
            let r = at(body, 0., 0., body.width(), 64.);
            panel(ui, r, p);
            let f = progress.bytes as f32 / progress.total.max(1) as f32;
            text(
                ui,
                r.left_top() + vec2(17., 22.),
                format!(
                    "{}   {}/{}     {:.1} / {:.1} MB",
                    progress.label,
                    progress.completed + 1,
                    progress.count,
                    progress.bytes as f32 / 1e6,
                    progress.total as f32 / 1e6
                ),
                strong(13.),
                p.fg,
            );
            let bar = at(r, 18., 42., r.width() - 146., 5.);
            ui.painter().rect_filled(bar, 3, p.high);
            ui.painter()
                .rect_filled(at(bar, 0., 0., bar.width() * f, bar.height()), 3, p.mint);
            if button(
                ui,
                p,
                rect(r.right() - 110., r.center().y - 16., 95., 32.),
                "cancel",
                "",
                if t.cancel.load(Ordering::Relaxed) {
                    "Cancelling"
                } else {
                    "Cancel"
                },
                Kind::Subtle,
            )
            .clicked()
            {
                t.cancel.store(true, Ordering::Relaxed);
            }
            body.min.y += 77.;
        }
        let mut list = inside(ui, p, body, "models-list");
        ScrollArea::vertical()
            .id_salt("models-scroll")
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                for (idx, entry) in CATALOG.iter().enumerate() {
                    if idx == 0 {
                        subheading(ui, p, ic::WAVEFORM, "Speech recognition");
                    }
                    if idx == 5 {
                        subheading(ui, p, ic::USER_FOCUS, "Camera and speakers");
                    }
                    let id = &entry.id;
                    let installed = self.installed(id);
                    let current = self.cfg.model == *id;
                    let r = section(ui, 70.);
                    hline(ui, r, r.bottom(), p.line);
                    let y = r.center().y;
                    let select_model = entry.role == "Speech";
                    let symbol = if select_model {
                        if current {
                            ic::RADIO_BUTTON
                        } else {
                            ic::CIRCLE
                        }
                    } else if installed {
                        ic::CHECK_CIRCLE
                    } else {
                        ic::CUBE
                    };
                    icon(
                        ui,
                        pos2(r.left() + 13., y),
                        symbol,
                        20.,
                        if current || installed {
                            p.mint
                        } else {
                            p.muted
                        },
                    );
                    let title = text(
                        ui,
                        pos2(r.left() + 39., y - 10.),
                        &entry.title,
                        strong(14.),
                        p.fg,
                    );
                    if current {
                        pill(
                            ui,
                            rect(title.right() + 10., y - 20., 64., 21.),
                            p.mint,
                            "Selected",
                        );
                    }
                    let size = if entry.bytes < 1000000 {
                        format!("{:.0} KB", entry.bytes as f64 / 1000.)
                    } else {
                        format!("{:.1} MB", entry.bytes as f64 / 1e6)
                    };
                    let desc = if select_model {
                        format!("Multilingual · Q5 · {size} · {}", entry.license)
                    } else {
                        format!("{} · {size} · {}", entry.role, entry.license)
                    };
                    single(
                        ui,
                        at(r, 39., 35., r.width() - 345., 22.),
                        &desc,
                        regular(12.),
                        p.muted,
                    );
                    if select_model
                        && !busy
                        && hit(ui, at(r, 0., 4., r.width() - 315., 62.), ("choose", id))
                            .on_hover_text("Select as speech model")
                            .clicked()
                    {
                        self.cfg.model = id.clone();
                        self.cache.clear();
                        self.dirty();
                    }
                    let end = r.right() - 4.;
                    if installed {
                        let x = end - 175.;
                        if select_model && !current {
                            if button(
                                ui,
                                p,
                                rect(x, y - 16., 87., 32.),
                                ("use", id),
                                "",
                                "Select",
                                if busy { Kind::Disabled } else { Kind::Subtle },
                            )
                            .clicked()
                            {
                                self.cfg.model = id.clone();
                                self.cache.clear();
                                self.dirty();
                            }
                        } else {
                            icon(ui, pos2(x + 8., y), ic::CHECK_CIRCLE, 17., p.mint);
                            text(ui, pos2(x + 24., y), "Installed", regular(12.), p.dim);
                        }
                        if !busy
                            && glyph(
                                ui,
                                p,
                                rect(end - 35., y - 17., 35., 34.),
                                ("remove", id),
                                ic::TRASH,
                                "Uninstall model",
                            )
                        {
                            self.dialog = Some(Dialog::RemoveModel(id.clone()));
                        }
                    } else {
                        if button(
                            ui,
                            p,
                            rect(end - 210., y - 16., 83., 32.),
                            ("import", id),
                            ic::FOLDER_OPEN,
                            "Import",
                            if busy { Kind::Disabled } else { Kind::Plain },
                        )
                        .on_hover_text(format!("Use an existing {}", entry.file))
                        .clicked()
                            && let Some(file) = rfd::FileDialog::new()
                                .set_title(format!("Choose {}", entry.file))
                                .pick_file()
                        {
                            self.install(ui.ctx(), vec![id.clone()], Some(file));
                        }
                        let (symbol, label) = if entry.url.is_some() {
                            (ic::DOWNLOAD_SIMPLE, "Download")
                        } else {
                            (ic::PLUS, "Install")
                        };
                        if button(
                            ui,
                            p,
                            rect(end - 119., y - 17., 119., 34.),
                            ("install", id),
                            symbol,
                            label,
                            if busy { Kind::Disabled } else { Kind::Subtle },
                        )
                        .on_hover_text(entry.url.as_deref().unwrap_or("Bundled Light-ASD graph"))
                        .clicked()
                        {
                            self.install(ui.ctx(), vec![id.clone()], None);
                        }
                    }
                }
                let r = section(ui, 51.);
                let s = if self.run.is_some() {
                    "Stop the session or preview to change installed files.".to_owned()
                } else {
                    format!("Model folder     {}", self.cfg.library().root().display())
                };
                single(ui, r, &s, regular(12.), p.muted);
            });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, area: Rect) {
        let p = self.theme;
        let area = column(area, 1000.);
        let live = self.run.is_some();
        let safe = crate::startup::cpu_safe();
        let body = self.heading(
            ui,
            area,
            "Settings",
            if live {
                "Device and inference changes apply to your next session."
            } else {
                "Preferences are saved on this computer."
            },
        );
        if button(
            ui,
            p,
            rect(
                area.right() - 160.,
                (area.top() + body.top()) / 2. - 17.,
                160.,
                34.,
            ),
            "rescan",
            ic::ARROWS_CLOCKWISE,
            "Refresh devices",
            if self.scanning {
                Kind::Disabled
            } else {
                Kind::Subtle
            },
        )
        .clicked()
        {
            self.scan(ui.ctx());
        }
        let mut list = inside(ui, p, body, "preferences");
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt("settings-scroll")
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                subheading(ui, p, ic::WAVEFORM, "Transcription");
                let r = row(
                    ui,
                    p,
                    "Speech model",
                    "Choose a model to install or use in Studio.",
                );
                let entries = CATALOG
                    .iter()
                    .filter(|e| e.role == "Speech")
                    .map(|m| {
                        (
                            m.id.clone(),
                            format!(
                                "{}{}",
                                m.title,
                                if self.installed(&m.id) {
                                    ""
                                } else {
                                    "  ·  Not installed"
                                }
                            ),
                        )
                    })
                    .collect::<Vec<_>>();
                if select(ui, p, r, "model", "", &mut self.cfg.model, &entries) {
                    self.cache.clear();
                    changed = true;
                }
                let r = row(
                    ui,
                    p,
                    "Language",
                    "Automatic detection uses multilingual Whisper.",
                );
                changed |= select(
                    ui,
                    p,
                    r,
                    "language-setting",
                    "",
                    &mut self.cfg.language,
                    &super::studio::language_options(),
                );
                let r = row(
                    ui,
                    p,
                    "Transcription mode",
                    "Higher accuracy uses more context and beam search.",
                );
                changed |= select(
                    ui,
                    p,
                    r,
                    "mode",
                    "",
                    &mut self.cfg.quality,
                    &opts(&[
                        (Quality::Fast, "Low latency"),
                        (Quality::Balanced, "Balanced"),
                        (Quality::Accurate, "Higher accuracy"),
                    ]),
                );
                let r = row(
                    ui,
                    p,
                    "Speech backend",
                    if safe {
                        "Restart normally to use the saved backend."
                    } else if cfg!(feature = "vulkan") {
                        "Automatic uses Vulkan when supported, then CPU."
                    } else {
                        "This build uses CPU speech inference."
                    },
                );
                if safe || !cfg!(feature = "vulkan") {
                    let label = if safe { "CPU · Safe mode" } else { "CPU" };
                    button(ui, p, r, "fixed-speech", ic::CPU, label, Kind::Disabled);
                } else if select(
                    ui,
                    p,
                    r,
                    "whisper-backend",
                    "",
                    &mut self.cfg.speech,
                    &opts(&[
                        (Backend::Auto, "Automatic"),
                        (Backend::Cpu, "CPU"),
                        (Backend::Accelerated, "Vulkan"),
                    ]),
                ) {
                    self.cache.clear();
                    changed = true;
                }
                subheading(ui, p, ic::VIDEO_CAMERA, "Capture");
                let r = row(
                    ui,
                    p,
                    "Microphone",
                    "Reopens this device if the stream disconnects.",
                );
                let opts_mic = self.mic_options();
                changed |= select(
                    ui,
                    p,
                    r,
                    "pref-mic",
                    ic::MICROPHONE,
                    &mut self.cfg.mic,
                    &opts_mic,
                );
                changed |= bool_row(
                    ui,
                    p,
                    "Use camera",
                    "Turn off for audio-only transcription.",
                    "pref-camera",
                    &mut self.cfg.use_camera,
                );
                if self.cfg.use_camera {
                    let r = row(ui, p, "Camera", "Color cameras only.");
                    let list = self.camera_options();
                    changed |= select(
                        ui,
                        p,
                        r,
                        "pref-video",
                        ic::VIDEO_CAMERA,
                        &mut self.cfg.camera.id,
                        &list,
                    );
                    let r = row(
                        ui,
                        p,
                        "Resolution and frame rate",
                        "The nearest supported camera mode is used.",
                    );
                    let mut mode = (self.cfg.camera.width, self.cfg.camera.height);
                    let res = opts(&[
                        ((640, 480), "640 × 480"),
                        ((1280, 720), "1280 × 720"),
                        ((1920, 1080), "1920 × 1080"),
                    ]);
                    if select(
                        ui,
                        p,
                        at(r, 0., 0., r.width() * 0.57, r.height()),
                        "size",
                        "",
                        &mut mode,
                        &res,
                    ) {
                        (self.cfg.camera.width, self.cfg.camera.height) = mode;
                        changed = true;
                    }
                    changed |= select(
                        ui,
                        p,
                        at(
                            r,
                            r.width() * 0.57 + 9.,
                            0.,
                            r.width() * 0.43 - 9.,
                            r.height(),
                        ),
                        "rate",
                        "",
                        &mut self.cfg.camera.fps,
                        &opts(&[
                            (15, "15 FPS"),
                            (24, "24 FPS"),
                            (25, "25 FPS"),
                            (30, "30 FPS"),
                            (60, "60 FPS"),
                        ]),
                    );
                }
                subheading(ui, p, ic::USER_FOCUS, "Vision and identity");
                let r = row(
                    ui,
                    p,
                    "Vision backend",
                    if safe {
                        "Restart normally to use the saved backend."
                    } else if cfg!(windows) {
                        "ONNX models can fall back to CPU kernels."
                    } else {
                        "This build uses CPU vision inference."
                    },
                );
                if safe || !cfg!(windows) {
                    let label = if safe { "CPU · Safe mode" } else { "CPU" };
                    button(ui, p, r, "fixed-vision", ic::CPU, label, Kind::Disabled);
                } else {
                    changed |= select(
                        ui,
                        p,
                        r,
                        "vision",
                        "",
                        &mut self.cfg.vision,
                        &opts(&[
                            (Backend::Auto, "Automatic"),
                            (Backend::Cpu, "CPU"),
                            (Backend::Accelerated, "DirectML"),
                        ]),
                    );
                }
                let r = row(
                    ui,
                    p,
                    "Face detection frequency",
                    "Skipped frames use short-range motion prediction.",
                );
                changed |= select(
                    ui,
                    p,
                    r,
                    "detect-hz",
                    "",
                    &mut self.cfg.detection_hz,
                    &opts(&[
                        (5, "5 Hz"),
                        (10, "10 Hz"),
                        (12, "12 Hz"),
                        (15, "15 Hz"),
                        (20, "20 Hz"),
                        (25, "25 Hz"),
                    ]),
                );
                let r = row(
                    ui,
                    p,
                    "Active speaker frequency",
                    "Each pass evaluates the preceding second.",
                );
                changed |= select(
                    ui,
                    p,
                    r,
                    "asd-hz",
                    "",
                    &mut self.cfg.speaker_hz,
                    &opts(&[
                        (2, "2 Hz"),
                        (4, "4 Hz"),
                        (5, "5 Hz"),
                        (8, "8 Hz"),
                        (10, "10 Hz"),
                    ]),
                );
                if bool_row(
                    ui,
                    p,
                    "Recognize saved participants",
                    "Compare visible faces with enabled local profiles.",
                    "pref-recognize",
                    &mut self.cfg.recognize,
                ) {
                    changed = true;
                    if let Some(e) = &self.run {
                        e.update_profiles(self.profiles.clone(), self.cfg.recognize);
                    }
                }
                let r = row(
                    ui,
                    p,
                    "Match threshold",
                    "Higher cosine similarity rejects more uncertain matches.",
                );
                let mut slider = child(ui, r, "threshold");
                slider.spacing_mut().slider_width = r.width() - 74.;
                changed |= slider
                    .add(
                        egui::Slider::new(&mut self.cfg.threshold, 0.38..=0.90)
                            .fixed_decimals(2)
                            .step_by(0.01),
                    )
                    .changed();
                subheading(ui, p, ic::HARD_DRIVE, "Storage and privacy");
                changed |= bool_row(
                    ui,
                    p,
                    "Keep microphone recording",
                    "Saves a separate, unencrypted WAV alongside sessions.",
                    "pref-keep",
                    &mut self.cfg.keep_audio,
                );
                let r = row(
                    ui,
                    p,
                    "Keep recordings for",
                    "Expired WAVs are removed at startup. Transcripts stay.",
                );
                changed |= select(
                    ui,
                    p,
                    r,
                    "retention",
                    "",
                    &mut self.cfg.retention_days,
                    &opts(&[
                        (1, "1 day"),
                        (7, "7 days"),
                        (30, "30 days"),
                        (90, "90 days"),
                        (0, "Until deleted"),
                    ]),
                );
                let r = row(
                    ui,
                    p,
                    "Local storage",
                    &self.cfg.storage.display().to_string(),
                );
                if button(
                    ui,
                    p,
                    rect(r.right() - 163., r.top(), 163., r.height()),
                    "choose-folder",
                    ic::FOLDER_OPEN,
                    "Change folder",
                    if live || self.transfer.is_some() {
                        Kind::Disabled
                    } else {
                        Kind::Subtle
                    },
                )
                .clicked()
                    && let Some(folder) = rfd::FileDialog::new()
                        .set_directory(&self.cfg.storage)
                        .pick_folder()
                    && folder != self.cfg.storage
                {
                    self.dialog = Some(Dialog::Storage(folder));
                }
                let r = row(
                    ui,
                    p,
                    "Clear all participants",
                    "Removes saved names and face embeddings.",
                );
                if button(
                    ui,
                    p,
                    rect(r.right() - 163., r.top(), 163., r.height()),
                    "clear-profiles",
                    ic::TRASH,
                    "Delete profiles",
                    if self.profiles.is_empty() {
                        Kind::Disabled
                    } else {
                        Kind::Danger
                    },
                )
                .clicked()
                {
                    self.dialog = Some(Dialog::ClearProfiles);
                }
                let r = row(ui, p, "VoxTrack", "Native desktop · version 0.1.0");
                if button(
                    ui,
                    p,
                    rect(r.right() - 163., r.top(), 163., r.height()),
                    "privacy",
                    ic::SHIELD_CHECK,
                    "Privacy details",
                    Kind::Subtle,
                )
                .clicked()
                {
                    self.dialog = Some(Dialog::Privacy);
                }
                ui.add_space(12.);
            });
        if changed {
            self.dirty();
        }
    }

    pub(super) fn people(&mut self, ui: &mut Ui, area: Rect) {
        let p = self.theme;
        let area = column(area, 995.);
        let body = self.heading(
            ui,
            area,
            "Participants",
            "Enroll consenting participants for local recognition.",
        );
        let can = self.installed("sface") && self.installed("yunet");
        let add = rect(
            area.right() - 185.,
            (area.top() + body.top()) / 2. - 19.,
            185.,
            39.,
        );
        if button(
            ui,
            p,
            add,
            "add-person",
            ic::USER_PLUS,
            "Add participant",
            Kind::Primary,
        )
        .clicked()
        {
            if !can {
                self.set_page(Page::Models);
                self.notify("Install YuNet and SFace to enroll a participant.");
            } else if self.run.is_some() && self.camera.is_none() {
                self.error("A visible face is required. Start the camera first.");
            } else {
                if !self.cfg.use_camera {
                    self.cfg.use_camera = true;
                    self.dirty();
                }
                self.set_page(Page::Studio);
                if self.run.is_none() {
                    self.start(false);
                }
                self.notify("Select a face in the camera preview to begin enrollment.");
            }
        }
        let gate = at(body, 0., 0., body.width(), 76.);
        panel(ui, gate, p);
        icon(
            ui,
            gate.left_center() + vec2(31., 0.),
            ic::USER_FOCUS,
            25.,
            p.mint,
        );
        text(
            ui,
            gate.left_center() + vec2(60., -11.),
            "Recognize saved participants",
            strong(15.),
            p.fg,
        );
        text(
            ui,
            gate.left_center() + vec2(60., 13.),
            "Names appear only when repeated matches meet the confidence threshold.",
            regular(12.5),
            p.muted,
        );
        if toggle(
            ui,
            p,
            rect(gate.right() - 67., gate.center().y - 12., 43., 24.),
            "recognize",
            &mut self.cfg.recognize,
        ) {
            self.dirty();
            if let Some(e) = &self.run {
                e.update_profiles(self.profiles.clone(), self.cfg.recognize);
            }
        }
        let r = at(body, 0., 91., body.width(), body.height() - 91.);
        let mut list = inside(ui, p, r, "people");
        if self.profiles.is_empty() {
            let c = r.center();
            icon(ui, c - vec2(0., 38.), ic::USERS_THREE, 42., p.mint);
            centered(
                ui,
                c + vec2(0., 10.),
                "No saved participants",
                strong(18.),
                p.fg,
            );
            centered(
                ui,
                c + vec2(0., 39.),
                "Temporary face labels work without enrollment.",
                regular(14.),
                p.muted,
            );
            return;
        }
        let mut change = None;
        ScrollArea::vertical()
            .id_salt("people-scroll")
            .show(&mut list, |ui| {
                for profile in &self.profiles {
                    let id = profile.id;
                    let row = section(ui, 87.);
                    let y = row.center().y;
                    let end = row.right();
                    hline(ui, row, row.bottom(), p.line);
                    badge(ui, pos2(row.left() + 28., y), 22., &profile.name, p.blue);
                    single(
                        ui,
                        at(row, 66., 19., row.width() - 442., 24.),
                        &profile.name,
                        strong(15.),
                        p.fg,
                    );
                    text(
                        ui,
                        pos2(row.left() + 66., y + 13.),
                        format!("{} samples  ·  Enrolled", profile.samples.len()),
                        regular(12.5),
                        p.muted,
                    );
                    let mut enabled = profile.enabled;
                    if toggle(
                        ui,
                        p,
                        rect(end - 338., y - 11., 40., 22.),
                        ("enabled", id),
                        &mut enabled,
                    ) {
                        change = Some((id, profile.name.clone(), enabled));
                    }
                    text(
                        ui,
                        pos2(end - 288., y),
                        if enabled { "Enabled" } else { "Disabled" },
                        regular(12.5),
                        p.dim,
                    );
                    if button(
                        ui,
                        p,
                        rect(end - 214., y - 16., 126., 32.),
                        ("samples", id),
                        ic::PLUS,
                        "Add samples",
                        Kind::Subtle,
                    )
                    .clicked()
                    {
                        self.dialog = Some(Dialog::SampleHelp(profile.id));
                    }
                    if glyph(
                        ui,
                        p,
                        rect(end - 78., y - 17., 34., 34.),
                        ("rename", id),
                        ic::PENCIL_SIMPLE,
                        "Rename participant",
                    ) {
                        self.dialog = Some(Dialog::Rename(id, profile.name.clone()));
                    }
                    if glyph(
                        ui,
                        p,
                        rect(end - 38., y - 17., 34., 34.),
                        ("delete", id),
                        ic::TRASH,
                        "Delete participant",
                    ) {
                        self.dialog = Some(Dialog::RemoveProfile(id));
                    }
                }
            });
        if let Some((id, name, enabled)) = change
            && let Err(e) = self.edit_profile(id, &name, enabled)
        {
            self.error(e);
        }
    }

    pub(super) fn history(&mut self, ui: &mut Ui, area: Rect) {
        let p = self.theme;
        let area = column(area, 996.);
        let body = self.heading(
            ui,
            area,
            "Session history",
            "Open a local transcript to review speakers, edit text or export.",
        );
        let mut list = inside(ui, p, body, "history");
        if self.history.is_empty() {
            let c = body.center();
            icon(
                ui,
                c - vec2(0., 47.),
                ic::CLOCK_COUNTER_CLOCKWISE,
                44.,
                p.mint,
            );
            centered(ui, c, "No previous sessions", strong(18.), p.fg);
            centered(
                ui,
                c + vec2(0., 27.),
                "Record a session in Studio to see it here.",
                regular(14.),
                p.muted,
            );
            return;
        }
        let mut open = None;
        ScrollArea::vertical()
            .id_salt("sessions")
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                for s in &self.history {
                    let r = section(ui, 84.);
                    let y = r.center().y;
                    let live = self.monitor.session == Some(s.id) && self.run.is_some();
                    let open_area = rect(r.left(), r.top() + 2., r.width() - 64., r.height() - 5.);
                    let response = hit(ui, open_area, ("history", s.id));
                    if response.hovered() {
                        ui.painter().rect_filled(open_area, 10, p.surface);
                    }
                    if response.clicked() {
                        open = Some(s.id);
                    }
                    hline(ui, r, r.bottom(), p.line);
                    let badge = rect(r.left() + 10., y - 21., 42., 42.);
                    ui.painter().rect_filled(badge, 10, tint(p.mint, 24));
                    icon(ui, badge.center(), ic::FILE_TEXT, 22., p.mint);
                    text(
                        ui,
                        pos2(r.left() + 70., y - 11.),
                        s.label(),
                        strong(15.),
                        p.fg,
                    );
                    text(
                        ui,
                        pos2(r.left() + 70., y + 12.),
                        format!(
                            "{} segments   ·   {}",
                            s.count,
                            if s.recorded {
                                "With audio"
                            } else {
                                "Transcript only"
                            }
                        ),
                        regular(12.5),
                        p.muted,
                    );
                    text(
                        ui,
                        pos2(r.right() - 212., y),
                        timestamp(s.duration_ms),
                        mono(14.),
                        p.dim,
                    );
                    if live {
                        pill(
                            ui,
                            rect(r.right() - 337., y - 12., 87., 24.),
                            p.red,
                            "Recording",
                        );
                    } else if !s.finished {
                        pill(
                            ui,
                            rect(r.right() - 337., y - 12., 87., 24.),
                            p.orange,
                            "Interrupted",
                        );
                    } else if s.capture.is_some_and(|report| report.needs_review()) {
                        pill(
                            ui,
                            rect(r.right() - 337., y - 12., 87., 24.),
                            p.orange,
                            "Check audio",
                        );
                    }
                    icon(ui, pos2(r.right() - 86., y), ic::CARET_RIGHT, 18., p.dim);
                    if !live
                        && glyph(
                            ui,
                            p,
                            rect(r.right() - 42., y - 17., 36., 34.),
                            ("delete-session", s.id),
                            ic::TRASH,
                            "Delete session",
                        )
                    {
                        self.dialog = Some(Dialog::RemoveSession(s.id));
                    }
                }
            });
        if let Some(id) = open {
            self.open_session(ui.ctx(), id);
        }
    }
    pub(super) fn review_page(&mut self, ui: &mut Ui, area: Rect) {
        let area = column(area, 985.);
        let s = self
            .review
            .session
            .as_ref()
            .map(Session::label)
            .unwrap_or_default();
        let note = match self.review.session.as_ref() {
            Some(info) if !info.finished => {
                "Interrupted session. Check the last saved line before sharing.".to_string()
            }
            Some(info)
                if let Some(report) = info.capture
                    && report.needs_review() =>
            {
                format!(
                    "Check for gaps   ·   {} mic outages   ·   {} audio events   ·   {} lost speech windows{}",
                    report.microphone_outages,
                    report.audio_events,
                    report.dropped_windows,
                    if report.incomplete_wav {
                        "   ·   Incomplete WAV"
                    } else {
                        ""
                    },
                )
            }
            _ => "Select rows to change speakers. Double-click a segment to edit its text.".into(),
        };
        let body = self.heading(ui, area, &s, &note);
        if button(
            ui,
            self.theme,
            rect(
                area.right() - 124.,
                (area.top() + body.top()) / 2. - 18.,
                124.,
                36.,
            ),
            "back",
            ic::ARROW_LEFT,
            "History",
            Kind::Subtle,
        )
        .clicked()
        {
            self.set_page(Page::History);
        }
        self.transcript_panel(ui, body, true);
    }
}
