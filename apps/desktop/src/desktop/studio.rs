use super::*;
use synchronization::SPEAKING;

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
    fn choose_camera(&mut self, ui: &mut Ui, r: Rect) -> bool {
        // Audio only is a mode. Keep the hardware ID for the next preview.
        let mut list = self
            .camera_options()
            .into_iter()
            .map(|(id, name)| (Some(id), name))
            .collect::<Vec<_>>();
        list.push((None, "Audio only".into()));
        let mut current = self.cfg.use_camera.then(|| self.cfg.camera.id.clone());
        if !select(ui, self.theme, r, "camera-pick", "", &mut current, &list) {
            return false;
        }
        self.cfg.use_camera = current.is_some();
        if let Some(id) = current {
            self.cfg.camera.id = id;
        }
        self.dirty();
        true
    }
    pub(super) fn studio(&mut self, ui: &mut Ui, area: Rect) {
        let p = self.theme;
        let busy = self.run.is_some();
        let recording = self.recording();
        let loading = busy && self.monitor.phase == Phase::Loading;
        let ready = self.installed(&self.cfg.model);
        let done = self.transcript.session.is_some() && !recording;
        let title = if self.stopping {
            "Finishing session"
        } else if loading {
            "Preparing session"
        } else if recording {
            "Live session"
        } else if done {
            "Session complete"
        } else {
            "New session"
        };
        let setup = !ready && !recording;
        let h = if area.height() < 540. { 70. } else { 84. };
        let y = area.top() + h / 2.;
        let big = area.width() > 970.;
        let heading = text(
            ui,
            pos2(area.left(), y),
            title,
            strong(if big { 25. } else { 21. }),
            p.fg,
        );
        let mut x = heading.right() + 17.;
        if recording || done {
            if recording {
                ui.painter().circle_filled(pos2(x + 4., y), 5., p.red);
                x += 16.;
            }
            let dur = if recording {
                self.monitor.elapsed
            } else {
                self.transcript
                    .session
                    .as_ref()
                    .map_or(0, |s| s.duration_ms)
            };
            let timer = text(
                ui,
                pos2(x, y),
                timestamp(dur),
                mono(16.),
                if recording { p.red } else { p.dim },
            );
            x = timer.right() + 15.;
        }
        let (glyph, title, kind, width) = if self.stopping {
            (ic::HOURGLASS, "Finishing", Kind::Disabled, 150.)
        } else if loading {
            (ic::X, "Cancel", Kind::Subtle, 124.)
        } else if recording {
            (ic::STOP, "Stop recording", Kind::Stop, 180.)
        } else if setup {
            (ic::DOWNLOAD_SIMPLE, "Set up models", Kind::Primary, 164.)
        } else {
            (ic::RECORD, "Start recording", Kind::Primary, 179.)
        };
        let action = rect(area.right() - width, y - 21., width, 42.);
        if button(ui, p, action, "record", glyph, title, kind)
            .on_hover_text(if self.cfg.keep_audio {
                "Audio and transcript are saved locally."
            } else {
                "Only the transcript is saved."
            })
            .clicked()
        {
            if loading || recording {
                self.stop();
            } else if setup {
                self.set_page(Page::Models);
            } else if busy {
                self.pending_record = true;
                self.stop();
            } else {
                self.start(true);
            }
        }
        let locked = busy && self.monitor.phase != Phase::Preview;
        let lang_width = if big { 157. } else { 132. };
        let lang = rect(action.left() - lang_width - 10., y - 18., lang_width, 36.);
        let width = (lang.left() - x - 18.).min(235.);
        if locked {
            let name = if self.cfg.language == Language::Auto && !self.monitor.language.is_empty() {
                format!("Auto · {}", self.monitor.language.to_uppercase())
            } else {
                language_options()
                    .into_iter()
                    .find(|(k, _)| *k == self.cfg.language)
                    .map(|(_, label)| label)
                    .unwrap_or_default()
            };
            single(ui, lang, &name, regular(13.5), p.dim);
            if width > 105.
                && let Ok(entry) = catalog::entry(&self.cfg.model)
            {
                single(
                    ui,
                    rect(lang.left() - width - 10., lang.top(), width, lang.height()),
                    &entry.title,
                    regular(13.5),
                    p.dim,
                );
            }
        } else {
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
            if width > 100. {
                let b = rect(lang.left() - width - 10., lang.top(), width, lang.height());
                let entries = self.model_options(false);
                if select(
                    ui,
                    p,
                    b,
                    "studio-model",
                    if width > 190. { ic::CUBE } else { "" },
                    &mut self.cfg.model,
                    &entries,
                ) {
                    self.model_changed();
                }
            }
        }
        let body = rect(area.left(), area.top() + h, area.width(), area.height() - h);
        let gap = if big { 20. } else { 13. };
        let width = (body.width() - gap) * if big { 0.51 } else { 0.49 };
        let camera = at(body, 0., 0., width, body.height());
        let transcript = at(
            body,
            width + gap,
            0.,
            body.width() - width - gap,
            body.height(),
        );
        self.camera_panel(ui, camera);
        self.transcript_panel(ui, transcript, false);
    }

    pub(super) fn camera_panel(&mut self, ui: &mut Ui, area: Rect) {
        let p = self.theme;
        let busy = self.run.is_some();
        let small = area.width() < 480.;
        panel(ui, area, p);
        let pad = if small { 12. } else { 18. };
        let r = area.shrink2(vec2(pad, 0.));
        let header = at(r, 0., 0., r.width(), 60.);
        let y = header.center().y;
        icon(ui, pos2(r.left() + 10., y), ic::VIDEO_CAMERA, 20., p.dim);
        text(ui, pos2(r.left() + 29., y), "Camera", strong(15.), p.fg);
        let col = rect(
            r.left() + 111.,
            y - 16.,
            r.width() - if busy { 160. } else { 111. },
            33.,
        );
        let options = self.camera_options();
        let current = options
            .iter()
            .find(|(id, _)| id == &self.cfg.camera.id)
            .map_or("Unavailable", |(_, name)| name);
        if busy {
            single(ui, col, current, regular(13.), p.dim);
            let stop = rect(r.right() - 34., y - 17., 34., 34.);
            if self.monitor.phase == Phase::Preview && !self.stopping {
                if glyph(
                    ui,
                    p,
                    stop,
                    "end-preview",
                    ic::VIDEO_CAMERA_SLASH,
                    "Turn camera off",
                ) {
                    self.stop();
                }
            } else if self.monitor.camera_ok {
                ui.painter().circle_filled(stop.center(), 4., p.mint);
            }
        } else {
            self.choose_camera(ui, col);
        }
        let reserved = if area.height() < 460. { 137. } else { 165. };
        let preview = at(
            r,
            0.,
            60.,
            r.width(),
            (r.height() - reserved - 60.).max(142.),
        );
        self.preview(ui, preview);
        let y = preview.bottom() + (if reserved < 150. { 27. } else { 33. });
        icon(ui, pos2(r.left() + 10., y), ic::MICROPHONE, 19., p.dim);
        let label = if small { "Input" } else { "Microphone" };
        text(ui, pos2(r.left() + 29., y), label, strong(14.), p.fg);
        let offset = if small { 85. } else { 135. };
        let field = rect(r.left() + offset, y - 16., r.width() - offset, 33.);
        let choices = self.mic_options();
        if self.recording() || (busy && self.monitor.phase == Phase::Loading) {
            let name = choices
                .iter()
                .find(|(id, _)| id == &self.cfg.mic)
                .map_or("Unavailable", |(_, name)| name);
            single(ui, field, name, regular(13.), p.dim);
        } else if select(
            ui,
            p,
            field,
            "input-device",
            "",
            &mut self.cfg.mic,
            &choices,
        ) {
            self.dirty();
        }
        let meter_y = y + if reserved < 150. { 30. } else { 39. };
        let db = 20. * self.monitor.level.max(0.00001).log10();
        let cells = ((r.width() - 68.) / 8.).floor() as usize;
        let pitch = (r.width() - 68.) / cells as f32;
        for i in 0..cells {
            let t = i as f32 / cells as f32;
            let active = self.monitor.mic_ok && t < (db + 60.) / 60.;
            let color = if !active {
                p.high
            } else if t > 0.91 {
                p.red
            } else if t > 0.78 {
                p.orange
            } else {
                p.mint
            };
            ui.painter().rect_filled(
                rect(r.left() + i as f32 * pitch, meter_y - 5., pitch - 2., 10.),
                2,
                color,
            );
        }
        ui.painter().text(
            pos2(r.right(), meter_y),
            Align2::RIGHT_CENTER,
            if !self.monitor.mic_ok {
                "— dB".into()
            } else if db < -65. {
                "< -65 dB".into()
            } else {
                format!("{db:.0} dB")
            },
            mono(12.),
            p.dim,
        );
        let footer_height = if reserved < 150. { 53. } else { 64. };
        let foot = rect(
            area.left(),
            area.bottom() - footer_height,
            area.width(),
            footer_height,
        );
        hline(ui, foot, foot.top(), p.line);
        let cy = foot.center().y;
        let active: Vec<_> = self
            .monitor
            .faces
            .iter()
            .filter(|f| f.probability >= SPEAKING && !f.uncertain)
            .map(|f| f.name.as_str())
            .collect();
        let speaker = if !active.is_empty() {
            active.join(" + ")
        } else if self.recording() && self.monitor.voice {
            "Unknown".into()
        } else {
            "—".into()
        };
        let fg = if active.is_empty() { p.dim } else { p.mint };
        icon(ui, pos2(r.left() + 10., cy), ic::WAVEFORM, 20., fg);
        let s = text(
            ui,
            pos2(r.left() + 29., cy),
            "Active speaker",
            regular(13.),
            p.dim,
        );
        let amount = self.monitor.faces.len();
        let label = if amount == 1 {
            "1 face".to_owned()
        } else {
            format!("{amount} faces")
        };
        let button_rect = rect(r.right() - 100., cy - 16., 100., 32.);
        single(
            ui,
            rect(
                s.right() + 11.,
                cy - 15.,
                button_rect.left() - s.right() - 12.,
                30.,
            ),
            &speaker,
            strong(13.),
            fg,
        );
        if button(
            ui,
            p,
            button_rect,
            "faces-list",
            ic::USERS,
            &label,
            Kind::Plain,
        )
        .on_hover_text("Manage participants")
        .clicked()
        {
            self.set_page(Page::People);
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
                let label = if self.recording() && f.scored_at.is_some() {
                    format!("{}  {:.0}%", f.name, 100. * f.probability)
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
                if button
                    .on_hover_text("Name this face or correct a match")
                    .clicked()
                    || hit(ui, tag, ("face-tag", f.track)).clicked()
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
            let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            let mid = r.center();
            for iy in 0..=(r.height() / 18.) as i32 {
                for ix in 0..=(r.width() / 18.) as i32 {
                    let pos = r.min + vec2(10. + ix as f32 * 18., 10. + iy as f32 * 18.);
                    let t = ((pos - mid).length() / 180.).min(1.);
                    paint.circle_filled(pos, 0.85, tint(color(0x8db7cf), (t * 38.) as u8));
                }
            }
            let inset = 15.;
            for (p0, sx, sy) in [
                (r.left_top(), 1., 1.),
                (r.right_top(), -1., 1.),
                (r.left_bottom(), 1., -1.),
                (r.right_bottom(), -1., -1.),
            ] {
                let point = p0 + vec2(sx * inset, sy * inset);
                for delta in [vec2(17. * sx, 0.), vec2(0., 17. * sy)] {
                    line(ui, point, point + delta, color(0x39505c));
                }
            }
            let short = r.height() < 205.;
            let can = self.cfg.use_camera && self.run.is_none();
            let center = mid + vec2(0., if can { -23. } else { 0. });
            if !short {
                let badge = center - vec2(0., 33.);
                paint.circle_filled(badge, 31., color(0x172b33));
                paint.circle_stroke(badge, 31., Stroke::new(1., color(0x26414b)));
                icon(
                    ui,
                    badge,
                    if can {
                        ic::VIDEO_CAMERA
                    } else {
                        ic::VIDEO_CAMERA_SLASH
                    },
                    28.,
                    color(0x9bd5cd),
                );
            }
            let title = if !self.cfg.use_camera {
                "Audio-only session"
            } else if self.stopping {
                "Closing camera"
            } else if self.run.is_some() {
                "Opening camera…"
            } else {
                "Camera is off"
            };
            centered(
                ui,
                center + vec2(0., if short { 0. } else { 23. }),
                title,
                strong(16.),
                color(0xe4edf4),
            );
            if can {
                let b = Rect::from_center_size(
                    center + vec2(0., if short { 43. } else { 65. }),
                    vec2(159., 36.),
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
                .clicked()
                {
                    self.start(false);
                }
            }
        }
    }
}
pub(super) fn language_options() -> Vec<(Language, String)> {
    vec![
        (Language::Auto, "Auto-detect".into()),
        (Language::German, "German".into()),
        (Language::English, "English".into()),
    ]
}
