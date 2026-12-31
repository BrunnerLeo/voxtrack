use super::*;
use synchronization::SPEAKING;

// Track visibility, saved identity and speaking activity are independent.
// Keep temporary labels visible while explaining a pending or lost match.
fn match_hint(face: &engine::Face) -> Option<(&'static str, &'static str)> {
    use face_recognition::MatchState;
    if face.ambiguous || face.profile.is_some() {
        return None;
    }
    Some(match face.match_state {
        MatchState::Idle | MatchState::Matched => return None,
        MatchState::Checking => (
            "Checking…",
            "Waiting for a second clear view before showing a saved name.",
        ),
        MatchState::NoMatch => (
            "No match",
            "No confident match. Click the face to choose a participant or add samples with consent.",
        ),
        MatchState::Lighting => (
            "Check light",
            "Try soft light in front of you. The camera needs more detail to check your name.",
        ),
        MatchState::TooSmall => (
            "Move closer",
            "Move closer and keep your whole face in view.",
        ),
        MatchState::Unavailable => (
            "Check model",
            "Face recognition is unavailable. Check SFace in Models.",
        ),
    })
}

fn face_tip(face: &engine::Face) -> &'static str {
    if face.ambiguous {
        "Faces overlap. Wait until they separate before choosing a name."
    } else {
        match_hint(face).map_or(
            "Speech measures speaking activity. Click the face to name it or correct a match.",
            |(_, tip)| tip,
        )
    }
}

impl Desktop {
    pub(super) fn camera_options(&self) -> Vec<(String, String)> {
        let mut options = vec![(String::new(), "Automatic camera".into())];
        options.extend(
            self.devices
                .cameras
                .iter()
                .map(|c| (c.id.clone(), c.name.clone())),
        );
        options
    }
    pub(super) fn mic_options(&self) -> Vec<(String, String)> {
        let mut options = vec![(String::new(), "Default microphone".into())];
        options.extend(
            self.devices
                .mics
                .iter()
                .map(|m| (m.id.clone(), m.name.clone())),
        );
        options
    }
    pub(super) fn model_options(&self, detail: bool) -> Vec<(String, String)> {
        CATALOG
            .iter()
            .filter(|m| m.role == "Speech")
            .map(|m| {
                let label = if detail && !self.installed(&m.id) {
                    format!("{}  ·  Not installed", m.title)
                } else {
                    m.title.clone()
                };
                (m.id.clone(), label)
            })
            .collect()
    }
    fn choose_camera(&mut self, ui: &mut Ui, r: Rect) {
        // Audio only is a mode. Keep the hardware ID for the next preview.
        let mut list = self
            .camera_options()
            .into_iter()
            .map(|(id, name)| (Some(id), name))
            .collect::<Vec<_>>();
        list.push((None, "Audio only".into()));
        let mut current = self.cfg.use_camera.then(|| self.cfg.camera.id.clone());
        if !select(
            ui,
            self.theme,
            r,
            "camera-pick",
            ic::VIDEO_CAMERA,
            &mut current,
            &list,
        ) {
            return;
        }
        self.cfg.use_camera = current.is_some();
        if let Some(id) = current {
            self.cfg.camera.id = id;
        }
        self.dirty();
    }
    pub(super) fn studio(&mut self, ui: &mut Ui, area: Rect) {
        let p = self.theme;
        let busy = self.run.is_some();
        let recording = self.recording();
        let loading = busy && self.monitor.phase == Phase::Loading;
        let setup = !self.installed(&self.cfg.model) && !recording;
        let compact = area.width() < 820.;
        let small = area.height() < 615.;
        let h = if small { 82. } else { 102. };
        let y = area.top() + h / 2. + 8.;
        let field_h = if small { 36. } else { 40. };
        let (glyph, title, kind) = if self.stopping {
            (ic::HOURGLASS, "Finishing", Kind::Disabled)
        } else if loading {
            (ic::X, "Cancel", Kind::Subtle)
        } else if recording {
            (ic::STOP, "Stop recording", Kind::Stop)
        } else if setup {
            (ic::DOWNLOAD_SIMPLE, "Set up models", Kind::Primary)
        } else {
            (ic::RECORD, "Start recording", Kind::Primary)
        };
        let w = if compact { 159. } else { 177. };
        let action = rect(area.right() - w, y - field_h / 2., w, field_h);
        let gap = if compact { 8. } else { 12. };
        let lang_width = if compact { 149. } else { 162. };
        let lang = rect(
            action.left() - lang_width - gap,
            action.top(),
            lang_width,
            field_h,
        );
        let width = (area.width() * 0.248).clamp(189., 250.);
        let model = rect(lang.left() - gap - width, lang.top(), width, field_h);
        let head = at(area, 0., 0., model.left() - area.left() - 12., h);
        let done = self.transcript.session.is_some() && !recording && !loading;
        let title_text = if self.stopping {
            "Finishing"
        } else if loading {
            "Preparing"
        } else if recording {
            "Recording"
        } else if done {
            "Last session"
        } else {
            "New session"
        };
        let ty = head.center().y + if recording || done { -6. } else { 3. };
        let indicator = if recording { 18. } else { 0. };
        if recording {
            ui.painter()
                .circle_filled(pos2(head.left() + 5., ty), 5., p.red);
        }
        single(
            ui,
            rect(
                head.left() + indicator,
                ty - 18.,
                head.width() - indicator,
                36.,
            ),
            title_text,
            strong(if compact { 21. } else { 27. }),
            p.fg,
        );
        if recording || done {
            let time = if recording {
                self.monitor.elapsed
            } else {
                self.transcript
                    .session
                    .as_ref()
                    .map_or(0, |s| s.duration_ms)
            };
            text(
                ui,
                pos2(head.left() + indicator, ty + 24.),
                timestamp(time),
                mono(14.),
                if recording { p.red } else { p.dim },
            );
        }
        text(
            ui,
            model.left_top() - vec2(0., 13.),
            "Speech model",
            strong(12.),
            p.dim,
        );
        text(
            ui,
            lang.left_top() - vec2(0., 13.),
            "Language",
            strong(12.),
            p.dim,
        );
        let sym = if model.width() > 209. { ic::CUBE } else { "" };
        if self.inputs_locked() {
            let cfg = self.active_settings();
            let title = catalog::entry(&cfg.model).map_or("Unavailable", |m| m.title.as_str());
            readonly(ui, p, model, sym, title);
            let name = if cfg.language == Language::Auto && !self.monitor.language.is_empty() {
                format!("Auto · {}", self.monitor.language.to_uppercase())
            } else {
                language_options()
                    .into_iter()
                    .find(|(k, _)| *k == cfg.language)
                    .map(|(_, label)| label)
                    .unwrap_or_default()
            };
            readonly(ui, p, lang, ic::TRANSLATE, &name);
        } else {
            let entries = self.model_options(false);
            if select(
                ui,
                p,
                model,
                "studio-model",
                sym,
                &mut self.cfg.model,
                &entries,
            ) {
                self.model_changed();
            }
            if select(
                ui,
                p,
                lang,
                "language",
                ic::TRANSLATE,
                &mut self.cfg.language,
                &language_options(),
            ) {
                self.dirty();
            }
        }
        if button(ui, p, action, "record", glyph, title, kind)
            .on_hover_text(if setup {
                "Choose a local speech model"
            } else if loading || recording {
                "Finish this session and save the transcript"
            } else if self.cfg.keep_audio {
                "Audio and transcript will be saved locally"
            } else {
                "Only the transcript will be saved"
            })
            .clicked()
        {
            if loading || recording {
                self.stop();
            } else if setup {
                if busy {
                    self.stop();
                }
                self.set_page(Page::Models);
            } else if busy {
                self.pending_record = true;
                self.stop();
            } else {
                self.start(true);
            }
        }
        let body = at(area, 0., h, area.width(), area.height() - h);
        let space = if compact { 12. } else { 19. };
        let width = ((body.width() - space) * if compact { 0.455 } else { 0.435 }).min(665.);
        let camera = at(body, 0., 0., width, body.height());
        let transcript = at(
            body,
            width + space,
            0.,
            body.width() - width - space,
            body.height(),
        );
        self.camera_panel(ui, camera);
        self.transcript_panel(ui, transcript, false);
    }

    pub(super) fn inputs_locked(&self) -> bool {
        self.stopping || (self.run.is_some() && self.monitor.phase != Phase::Preview)
    }

    fn camera_panel(&mut self, ui: &mut Ui, area: Rect) {
        let p = self.theme;
        let small = area.width() < 370.;
        let tight = area.height() < 520.;
        panel(ui, area, p);
        let pad = if small { 13. } else { 18. };
        let r = area.shrink2(vec2(pad, 0.));
        let header = if tight { 50. } else { 58. };
        let cy = area.top() + header / 2.;
        icon(ui, pos2(r.left() + 10., cy), ic::VIDEO_CAMERA, 20., p.dim);
        text(ui, pos2(r.left() + 29., cy), "Inputs", strong(16.), p.fg);
        let active = self.run.is_some();
        let preview = active && self.monitor.phase == Phase::Preview && !self.stopping;
        if preview
            && button(
                ui,
                p,
                rect(r.right() - 175., cy - 16., 137., 32.),
                "end-preview",
                ic::VIDEO_CAMERA_SLASH,
                "End preview",
                Kind::Subtle,
            )
            .clicked()
        {
            self.stop();
        }
        if glyph(
            ui,
            p,
            rect(r.right() - 30., cy - 15., 30., 30.),
            "configure-inputs",
            ic::FADERS_HORIZONTAL,
            "Camera and microphone settings",
        ) {
            self.settings_tab = SettingsTab::Devices;
            self.set_page(Page::Settings);
        }
        let row_height = if tight { 59. } else { 72. };
        let field_h = if tight { 34. } else { 39. };
        let foot_h = if tight { 47. } else { 58. };
        let meter_h = if tight { 29. } else { 39. };
        let controls = 2. * row_height + foot_h + meter_h + if tight { 4. } else { 11. };
        let canvas = at(r, 0., header, r.width(), r.height() - header - controls);
        // Use the actual image aspect ratio. When letterboxing would leave a
        // full row of empty space, use it for the clickable list of faces.
        let preview_h = self
            .camera
            .as_ref()
            .map(|t| {
                let dim = t.resolution_vec2();
                canvas.width() * dim.y / dim.x
            })
            .unwrap_or(canvas.height());
        if active
            && canvas.height() - preview_h >= 90.
            && preview_h >= 145.
            && self.monitor.enrollment.is_none()
        {
            self.preview(ui, at(canvas, 0., 0., canvas.width(), preview_h));
            self.people_in_view(
                ui,
                at(
                    canvas,
                    0.,
                    preview_h + 10.,
                    canvas.width(),
                    canvas.height() - preview_h - 10.,
                ),
            );
        } else {
            self.preview(ui, canvas);
        }
        let top = canvas.bottom() + if tight { 6. } else { 11. };
        let camera = rect(r.left(), top + row_height - field_h, r.width(), field_h);
        let mic = camera.translate(vec2(0., row_height));
        for (field, label) in [(camera, "Camera"), (mic, "Microphone")] {
            text(
                ui,
                field.left_top() - vec2(0., 12.),
                label,
                strong(12.),
                p.dim,
            );
        }
        if self.inputs_locked() {
            let cfg = self.active_settings();
            let cameras = self.camera_options();
            let current = if cfg.use_camera {
                cameras
                    .iter()
                    .find(|(id, _)| id == &cfg.camera.id)
                    .map_or("Unavailable", |(_, name)| name.as_str())
            } else {
                "Audio only"
            };
            readonly(ui, p, camera, ic::VIDEO_CAMERA, current);
            let mics = self.mic_options();
            let current = mics
                .iter()
                .find(|(id, _)| id == &cfg.mic)
                .map_or("Unavailable", |(_, name)| name.as_str());
            readonly(ui, p, mic, ic::MICROPHONE, current);
        } else {
            self.choose_camera(ui, camera);
            let choices = self.mic_options();
            if select(
                ui,
                p,
                mic,
                "input-device",
                ic::MICROPHONE,
                &mut self.cfg.mic,
                &choices,
            ) {
                self.dirty();
            }
        }
        let foot = rect(area.left(), area.bottom() - foot_h, area.width(), foot_h);
        let meter = rect(r.left(), mic.bottom(), r.width(), foot.top() - mic.bottom());
        let live = self.recording() && self.monitor.mic_ok;
        draw_meter(ui, p, meter, live.then_some(self.monitor.level));
        hline(ui, foot, foot.top(), p.line);
        let y = foot.center().y;
        let faces = self.monitor.faces.len();
        let button_label = if active {
            format!("{faces} {}", if faces == 1 { "face" } else { "faces" })
        } else {
            String::from("Participants")
        };
        let width = if active { 96. } else { 119. };
        let b = rect(r.right() + 6. - width, y - 16., width, 32.);
        let slot = rect(r.left() - 4., y - 16., b.left() - r.left(), 32.);
        if !self.inputs_locked() {
            if let Some(label) = &self.next_speaker {
                let edit = rect(slot.left(), slot.top(), slot.width() - 30., slot.height());
                let response = hit(ui, edit, "one-speaker");
                ui.painter().rect_filled(
                    edit,
                    8,
                    tint(
                        p.mint,
                        if response.hovered() || response.has_focus() {
                            48
                        } else {
                            28
                        },
                    ),
                );
                icon(
                    ui,
                    edit.left_center() + vec2(16., 0.),
                    ic::USER_FOCUS,
                    17.,
                    p.mint,
                );
                single(
                    ui,
                    at(edit, 30., 0., edit.width() - 37., edit.height()),
                    &format!("Solo · {label}"),
                    strong(13.),
                    p.mint,
                );
                if response
                    .on_hover_text(format!("One speaker for the next recording · {label}"))
                    .clicked()
                {
                    self.dialog = Some(Dialog::Solo(label.clone()));
                }
                if glyph(
                    ui,
                    p,
                    rect(edit.right() + 1., y - 14., 28., 28.),
                    "clear-solo",
                    ic::X,
                    "Return to automatic speakers",
                ) {
                    self.next_speaker = None;
                }
            } else if button(
                ui,
                p,
                rect(
                    slot.left(),
                    slot.top(),
                    slot.width().min(138.),
                    slot.height(),
                ),
                "one-speaker",
                ic::USER_FOCUS,
                "One speaker",
                Kind::Subtle,
            )
            .on_hover_text("Use one name for every word in the next recording")
            .clicked()
            {
                self.dialog = Some(Dialog::Solo(String::new()));
            }
        } else {
            let solo = self.run.as_ref().and_then(Engine::single_speaker);
            let names = self
                .monitor
                .faces
                .iter()
                .filter(|f| f.probability >= SPEAKING && !f.uncertain)
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>();
            let label = if let Some(name) = solo {
                format!("Solo · {name}")
            } else if self.stopping {
                "Finishing…".into()
            } else if !live {
                "Preparing…".into()
            } else if !self.active_settings().use_camera {
                "Audio only".into()
            } else if !self.monitor.camera_ok {
                "Waiting for camera".into()
            } else if self.monitor.metrics.speaker == "Off" {
                "Speaker detection off".into()
            } else if !names.is_empty() {
                names.join(" + ")
            } else if !self.monitor.voice {
                "Listening…".into()
            } else if faces == 0 {
                "No face in view".into()
            } else {
                "Checking speaker…".into()
            };
            let fg = if solo.is_some() || !names.is_empty() {
                p.mint
            } else {
                p.dim
            };
            icon(ui, pos2(r.left() + 9., y), ic::WAVEFORM, 18., fg);
            single(
                ui,
                rect(r.left() + 26., y - 14., b.left() - r.left() - 30., 28.),
                &label,
                strong(13.),
                fg,
            );
        }
        if button(
            ui,
            p,
            b,
            "faces-list",
            ic::USERS,
            &button_label,
            Kind::Plain,
        )
        .on_hover_text("Manage participants")
        .clicked()
        {
            self.set_page(Page::People);
        }
    }
    fn people_in_view(&mut self, ui: &mut Ui, r: Rect) {
        let p = self.theme;
        let y = r.top() + 14.;
        let count = self.monitor.faces.len();
        text(
            ui,
            pos2(r.left(), y),
            format!("In view  ·  {count}"),
            strong(13.),
            p.dim,
        );
        if count == 0 {
            single(
                ui,
                at(r, 0., 28., r.width(), 28.),
                "Select a face in the preview to add a name.",
                regular(13.),
                p.muted,
            );
            return;
        }
        let body = at(r, 0., 30., r.width(), r.height() - 30.);
        let mut list = child(ui, body, "in-view");
        list.spacing_mut().item_spacing.y = 0.;
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt("visible-people")
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                for face in &self.monitor.faces {
                    let row = section(ui, 42.);
                    let hit = hit(ui, row, ("participant-in-view", face.track));
                    let fg = if face.uncertain {
                        p.orange
                    } else if face.probability >= SPEAKING {
                        p.mint
                    } else if face.profile.is_some() {
                        p.blue
                    } else {
                        p.dim
                    };
                    if hit.hovered() || hit.has_focus() {
                        ui.painter().rect_filled(row, 7, p.surface);
                    }
                    badge(
                        ui,
                        pos2(row.left() + 17., row.center().y),
                        14.,
                        &face.name,
                        p.voice(lane(Some(face.track), face.profile)),
                    );
                    let label = if let Some((hint, _)) = match_hint(face) {
                        hint.into()
                    } else if self.recording() && face.scored_at.is_some() {
                        format!("Speech {:.0}%", 100. * face.probability)
                    } else if face.uncertain {
                        "Uncertain".into()
                    } else if face.profile.is_some() {
                        "Recognized".into()
                    } else {
                        "Name".into()
                    };
                    let width = measure(ui, &label, regular(12.5)) + 30.;
                    single(
                        ui,
                        at(row, 41., 0., row.width() - width - 51., row.height()),
                        &face.name,
                        strong(13.5),
                        p.voice(lane(Some(face.track), face.profile)),
                    );
                    text(
                        ui,
                        pos2(row.right() - width, row.center().y),
                        label,
                        regular(12.5),
                        fg,
                    );
                    icon(
                        ui,
                        pos2(row.right() - 12., row.center().y),
                        ic::CARET_RIGHT,
                        14.,
                        p.muted,
                    );
                    if hit.on_hover_text(face_tip(face)).clicked() {
                        action = Some(face.track);
                    }
                }
            });
        if let Some(track) = action {
            self.open_face(track);
        }
    }
    fn preview(&mut self, ui: &mut Ui, r: Rect) {
        let p = self.theme;
        let base = color(0x0b121a);
        ui.painter().rect_filled(r, 10, base);
        if let Some(texture) = self.camera.as_ref() {
            let dim = texture.resolution_vec2();
            let scale = (r.width() / dim.x).min(r.height() / dim.y);
            let image_rect = Rect::from_center_size(r.center(), dim * scale);
            egui::Image::from_texture((texture.id(), image_rect.size()))
                .corner_radius(8)
                .paint_at(ui, image_rect);
            let mut action = None;
            let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            for f in &self.monitor.faces {
                let b = f.rect;
                let b = rect(
                    image_rect.left() + b.x * scale,
                    image_rect.top() + b.y * scale,
                    b.w * scale,
                    b.h * scale,
                )
                .intersect(image_rect);
                if b.width() < 2. || b.height() < 2. {
                    continue;
                }
                let fg = if f.uncertain {
                    color(0xffac55)
                } else if f.probability >= SPEAKING {
                    color(0x57ed98)
                } else if f.profile.is_some() {
                    color(0x68adff)
                } else {
                    color(0xc3cdd8)
                };
                let button = hit(ui, b, ("face-box", f.track));
                painter.rect_stroke(
                    b,
                    6,
                    Stroke::new(if button.hovered() { 3. } else { 2. }, fg),
                    StrokeKind::Inside,
                );
                let label = if let Some((hint, _)) = match_hint(f) {
                    format!("{} · {hint}", f.name)
                } else if self.recording() && f.scored_at.is_some() {
                    format!("{} · Speech {:.0}%", f.name, 100. * f.probability)
                } else {
                    f.name.clone()
                };
                let width = (measure(ui, &label, strong(12.)) + 16.).min(image_rect.width());
                let tag = rect(
                    b.left().min(image_rect.right() - width),
                    (b.top() - 23.).max(image_rect.top() + 1.),
                    width,
                    22.,
                );
                painter.rect_filled(tag, 4, fg);
                single(
                    ui,
                    tag.shrink2(vec2(7., 0.)),
                    &label,
                    strong(12.),
                    color(0x0f1721),
                );
                if button.on_hover_text(face_tip(f)).clicked()
                    || hit(ui, tag, ("face-tag", f.track))
                        .on_hover_text(face_tip(f))
                        .clicked()
                {
                    action = Some(f.track);
                }
            }
            let tag = rect(
                r.left() + 10.,
                r.top() + 10.,
                if self.recording() { 63. } else { 90. },
                25.,
            );
            painter.rect_filled(tag, 6, Color32::from_black_alpha(165));
            painter.circle_filled(
                pos2(tag.left() + 13., tag.center().y),
                4.,
                if self.recording() {
                    color(0xff6a72)
                } else {
                    color(0x63e6c1)
                },
            );
            text(
                ui,
                pos2(tag.left() + 24., tag.center().y),
                if self.recording() { "REC" } else { "Preview" },
                strong(12.),
                Color32::WHITE,
            );
            if let Some(track) = action {
                self.open_face(track);
            }
            if let Some((_, count, tip)) = &self.monitor.enrollment {
                let box_rect = rect(r.left() + 10., r.bottom() - 47., r.width() - 20., 38.);
                painter.rect_filled(box_rect, 8, Color32::from_black_alpha(215));
                single(
                    ui,
                    box_rect.shrink2(vec2(12., 2.)),
                    &format!("{count}/{}   {tip}", face_recognition::MIN_SAMPLES),
                    regular(12.),
                    Color32::WHITE,
                );
                if glyph(
                    ui,
                    p,
                    rect(box_rect.right() - 35., box_rect.top() + 2., 33., 33.),
                    "cancel-enroll",
                    ic::X,
                    "Cancel enrollment",
                ) && let Some(run) = &self.run
                {
                    run.cancel_enrollment();
                }
            }
        } else {
            standby(ui, r, p);
            let short = r.height() < 216.;
            let enabled = self.run.is_none() && self.cfg.use_camera;
            let mid = r.center() - vec2(0., r.height() * 0.045);
            let title = if !self.active_settings().use_camera {
                "Audio only"
            } else if self.stopping {
                "Closing camera…"
            } else if self.run.is_some() {
                if self.monitor.phase == Phase::Loading {
                    "Opening camera…"
                } else {
                    "Camera unavailable"
                }
            } else {
                "Camera is off"
            };
            let center = if enabled {
                mid - vec2(0., if short { 23. } else { 6. })
            } else {
                mid + vec2(0., if short { 0. } else { 27. })
            };
            if !short {
                let badge = center - vec2(0., 47.);
                ui.painter()
                    .circle_filled(badge, 26., tint(color(0x5de8d4), 22));
                ui.painter()
                    .circle_stroke(badge, 26., Stroke::new(1., tint(color(0x5de8d4), 55)));
                icon(
                    ui,
                    badge,
                    if enabled {
                        ic::VIDEO_CAMERA
                    } else {
                        ic::VIDEO_CAMERA_SLASH
                    },
                    25.,
                    color(0x8be8d5),
                );
            }
            centered(ui, center, title, strong(17.), color(0xf1f6fa));
            if enabled {
                let b = Rect::from_center_size(
                    center + vec2(0., if short { 36. } else { 43. }),
                    vec2(157., 36.),
                );
                if button(
                    ui,
                    Theme::new(false),
                    b,
                    "preview",
                    ic::VIDEO_CAMERA,
                    "Start preview",
                    Kind::Subtle,
                )
                .on_hover_text("Check the camera without opening the microphone")
                .clicked()
                {
                    self.start(false);
                }
            } else if !self.cfg.use_camera {
                centered(
                    ui,
                    center + vec2(0., 26.),
                    "Select a camera to use video.",
                    regular(13.),
                    color(0xb3c6d3),
                );
            }
        }
    }
}
fn readonly(ui: &Ui, p: Theme, r: Rect, glyph: &str, label: &str) {
    ui.painter().rect_filled(r, 8, p.surface);
    let offset = if glyph.is_empty() {
        12.
    } else {
        icon(ui, pos2(r.left() + 19., r.center().y), glyph, 17., p.dim);
        36.
    };
    single(
        ui,
        at(r, offset, 0., r.width() - offset - 31., r.height()),
        label,
        regular(13.5),
        p.fg,
    );
    icon(
        ui,
        pos2(r.right() - 16., r.center().y),
        ic::LOCK_SIMPLE,
        14.,
        p.muted,
    );
    ui.interact(
        r,
        ui.make_persistent_id(("current-input", glyph)),
        Sense::hover(),
    )
    .on_hover_text(format!(
        "{label}\nChange preferences for the next recording in Settings."
    ));
}

fn draw_meter(ui: &Ui, p: Theme, r: Rect, level: Option<f32>) {
    let y = r.center().y;
    let db = level.map(|v| 20. * v.max(0.00001).log10());
    let width = r.width() - 67.;
    let n = (width / 6.5).floor().max(1.) as usize;
    let pitch = width / n as f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let active = db.is_some_and(|db| t < (db + 60.) / 60.);
        let fill = if !active {
            p.high
        } else if t > 0.91 {
            p.red
        } else if t > 0.78 {
            p.orange
        } else {
            p.mint
        };
        ui.painter().rect_filled(
            rect(r.left() + pitch * i as f32, y - 4., pitch - 2., 8.),
            2,
            fill,
        );
    }
    let label = match db {
        None => "Mic off".into(),
        Some(n) if n < -65. => "< -65 dB".into(),
        Some(n) => format!("{n:.0} dB"),
    };
    ui.painter().text(
        pos2(r.right(), y),
        Align2::RIGHT_CENTER,
        label,
        if level.is_some() {
            mono(12.)
        } else {
            regular(12.5)
        },
        p.muted,
    );
}

// Static contour lines distinguish the inactive preview from a live frame.
// The live microphone level is drawn separately and never uses these lines.
fn standby(ui: &Ui, r: Rect, p: Theme) {
    let paint = ui
        .painter()
        .with_clip_rect(r.shrink(1.).intersect(ui.clip_rect()));
    let mut mesh = egui::Mesh::default();
    for (point, fg) in [
        (r.left_top(), 0x11232a),
        (r.right_top(), 0x121b28),
        (r.right_bottom(), 0x162637),
        (r.left_bottom(), 0x112f33),
    ] {
        mesh.colored_vertex(point, color(fg));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    paint.add(egui::Shape::mesh(mesh));
    for n in 0..18 {
        let layer = n as f32 / 17.;
        let points = (0..=96)
            .map(|i| {
                let x = i as f32 / 96.;
                let wave =
                    (x * 5.7 + layer * 2.35).sin() * 0.13 + (x * 11. - layer * 2.).cos() * 0.04;
                let y = 0.775 + layer * 0.168 - wave + (std::f32::consts::PI * x).sin() * 0.06;
                pos2(r.left() + x * r.width(), r.top() + y * r.height())
            })
            .collect();
        let ink = if n < 9 {
            color(0x43c9b8)
        } else {
            color(0x619fee)
        };
        paint.add(egui::Shape::line(
            points,
            Stroke::new(1., tint(ink, 62 - (n * 2) as u8)),
        ));
    }
    let inset = 14.;
    for (corner, sx, sy) in [
        (r.left_top(), 1., 1.),
        (r.right_top(), -1., 1.),
        (r.left_bottom(), 1., -1.),
        (r.right_bottom(), -1., -1.),
    ] {
        let point = corner + vec2(inset * sx, inset * sy);
        for d in [vec2(13. * sx, 0.), vec2(0., 13. * sy)] {
            paint.line_segment([point, point + d], Stroke::new(1.4, color(0x49717e)));
        }
    }
    // Mask the rectangular gradient at the corners of the preview.
    ui.painter().rect_stroke(
        r.expand(6.),
        16,
        Stroke::new(6., p.panel),
        StrokeKind::Inside,
    );
}

pub(super) fn language_options() -> Vec<(Language, String)> {
    vec![
        (Language::Auto, "Auto-detect".into()),
        (Language::German, "German".into()),
        (Language::English, "English".into()),
    ]
}
