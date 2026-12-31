use super::*;

/// A queued job by itself is normal between capture and the decoder's next
/// read. A full input window of compute plus waiting work is different.
fn speech_warning(s: &Monitor) -> Option<&'static str> {
    let m = &s.metrics;
    if s.phase != Phase::Recording || !s.mic_ok {
        return None;
    }
    if m.dropped_windows > 0 {
        Some("Speech window lost")
    } else if m.depth >= 2 || (m.depth > 0 && m.rtf >= 1.) {
        Some("Transcript catching up")
    } else {
        None
    }
}

impl Desktop {
    pub(super) fn navigation(&mut self, ui: &mut Ui, area: Rect) -> Rect {
        let p = self.theme;
        let wide = area.width() >= 1160.;
        let nav = at(area, 0., 0., if wide { 196. } else { 80. }, area.height());
        ui.painter().rect_filled(nav, 0, p.panel);
        line(ui, nav.right_top(), nav.right_bottom(), p.line);
        let x = if wide {
            nav.left() + 22.
        } else {
            nav.center().x - 17.
        };
        let brand = rect(x, nav.top() + 24., 34., 34.);
        ui.painter()
            .image(self.logo.id(), brand, uv(), Color32::WHITE);
        if wide {
            text(
                ui,
                pos2(brand.right() + 11., brand.center().y),
                "VoxTrack",
                strong(21.),
                p.fg,
            );
        }
        let inset = if wide { 13. } else { 8. };
        let left = nav.left() + inset;
        let button_width = nav.width() - 2. * inset;
        let size = if wide { 43. } else { 54. };
        let current = if self.page == Page::Review {
            Page::History
        } else {
            self.page
        };
        let pressed = ui.input(|i| i.modifiers.command && !i.modifiers.shift && !i.modifiers.alt)
            && self.dialog.is_none()
            && !egui::Popup::is_any_open(ui.ctx());
        let keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Comma,
        ];
        for (index, (page, id, label, small, glyph_id)) in [
            (Page::Studio, "Studio", "Studio", "Studio", ic::WAVEFORM),
            (
                Page::History,
                "History",
                "History",
                "History",
                ic::CLOCK_COUNTER_CLOCKWISE,
            ),
            (
                Page::People,
                "Participants",
                "Participants",
                "People",
                ic::USERS,
            ),
            (Page::Models, "Models", "Models", "Models", ic::CUBE),
            (
                Page::Settings,
                "settings",
                "Settings",
                "Settings",
                ic::GEAR_SIX,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = if page == Page::Settings {
                nav.bottom() - if wide { 159. } else { 169. }
            } else {
                nav.top() + 85. + index as f32 * (size + 5.)
            };
            let r = rect(left, y, button_width, size);
            let selected = page == current;
            let response = hit(ui, r, id);
            let hovered = response.hovered() || response.has_focus();
            let fg = if selected {
                p.mint
            } else if hovered {
                p.fg
            } else {
                p.dim
            };
            let bg = if selected {
                tint(p.mint, if p.light { 25 } else { 30 })
            } else if hovered {
                p.surface
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(r, 9, bg);
            if response.has_focus() {
                ui.painter()
                    .rect_stroke(r, 9, Stroke::new(1., p.mint), StrokeKind::Inside);
            }
            if wide {
                icon(ui, pos2(r.left() + 23., r.center().y), glyph_id, 20., fg);
                text(
                    ui,
                    pos2(r.left() + 44., r.center().y),
                    label,
                    if selected { strong(14.) } else { regular(14.) },
                    fg,
                );
            } else {
                icon(ui, pos2(r.center().x, r.top() + 17.), glyph_id, 21., fg);
                centered(
                    ui,
                    pos2(r.center().x, r.bottom() - 14.),
                    small,
                    strong(11.),
                    fg,
                );
            }
            let dot = if page == Page::Models
                && (!self.installed(&self.cfg.model) || self.transfer.is_some())
            {
                Some(p.orange)
            } else if page == Page::Studio && self.recording() {
                Some(p.red)
            } else {
                None
            };
            if let Some(color) = dot {
                ui.painter().circle_filled(
                    r.right_top()
                        + if wide {
                            vec2(-15., size / 2.)
                        } else {
                            vec2(-12., 10.)
                        },
                    3.5,
                    color,
                );
            }
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
            let shortcut = if page == Page::Settings {
                ",".into()
            } else {
                (index + 1).to_string()
            };
            if response
                .on_hover_text(format!("{label}  ·  Ctrl+{shortcut}"))
                .clicked()
                || (pressed
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, keys[index])))
            {
                egui::Popup::close_all(ui.ctx());
                self.set_page(page);
            }
        }
        let y = nav.bottom() - 95.;
        let theme = rect(left, y - 19., button_width, 38.);
        let dark = if p.light { "Dark mode" } else { "Light mode" };
        let theme_hit = hit(ui, theme, "theme");
        if theme_hit.hovered() || theme_hit.has_focus() {
            ui.painter().rect_filled(theme, 8, p.surface);
        }
        icon(
            ui,
            pos2(if wide { left + 23. } else { theme.center().x }, y),
            if p.light { ic::MOON } else { ic::SUN },
            20.,
            p.dim,
        );
        if wide {
            text(ui, pos2(left + 44., y), dark, regular(14.), p.dim);
        }
        if theme_hit.on_hover_text(dark).clicked() {
            self.theme_toggle(ui.ctx());
        }
        let privacy = rect(left, nav.bottom() - 60., button_width, 60.);
        hline(ui, privacy, privacy.top(), p.line);
        icon(
            ui,
            pos2(
                if wide { left + 23. } else { privacy.center().x },
                privacy.center().y,
            ),
            ic::SHIELD_CHECK,
            19.,
            p.mint,
        );
        if wide {
            text(
                ui,
                pos2(left + 44., privacy.center().y),
                "Local only",
                regular(13.),
                p.dim,
            );
        }
        ui.interact(
            privacy,
            ui.make_persistent_id("privacy-note"),
            Sense::hover(),
        )
        .on_hover_text("Speech and video are processed on this computer.");
        let pad = if wide {
            26.
        } else if area.width() > 940. {
            20.
        } else {
            14.
        };
        let left = nav.right() + pad;
        let body = rect(
            left,
            area.top(),
            area.right() - left - pad,
            area.height() - 48.,
        );
        self.status_bar(ui, rect(left, body.bottom(), body.width(), 48.));
        body
    }

    fn status_bar(&mut self, ui: &Ui, footer: Rect) {
        let p = self.theme;
        let y = footer.center().y;
        let busy = self.run.is_some();
        let recording = self.recording();
        let warning =
            speech_warning(&self.monitor).filter(|_| busy && !self.closing && !self.stopping);
        let gear = rect(footer.right() - 136., y - 16., 136., 32.);
        if button(
            ui,
            p,
            gear,
            "stats",
            ic::CHART_BAR,
            "Performance",
            if warning.is_some() {
                Kind::Selected
            } else {
                Kind::Plain
            },
        )
        .clicked()
        {
            self.dialog = Some(Dialog::Metrics);
        }
        let mut x = footer.left();
        if self.page != Page::Studio
            && busy
            && !self.stopping
            && !self.closing
            && (recording || self.monitor.phase == Phase::Preview)
        {
            let (label, glyph, kind) = if recording {
                (
                    format!("Recording  {}", timestamp(self.monitor.elapsed)),
                    ic::RECORD,
                    Kind::Danger,
                )
            } else {
                (
                    "Camera preview".to_owned(),
                    ic::VIDEO_CAMERA,
                    Kind::Selected,
                )
            };
            let width = measure(ui, &label, strong(14.)) + 54.;
            if button(
                ui,
                p,
                rect(x, y - 16., width, 32.),
                "return-to-studio",
                glyph,
                &label,
                kind,
            )
            .on_hover_text("Return to Studio")
            .clicked()
            {
                egui::Popup::close_all(ui.ctx());
                self.set_page(Page::Studio);
            }
            x += width + 16.;
        }
        if self.save_failed {
            if button(
                ui,
                p,
                rect(x, y - 15., 195., 30.),
                "retry-settings",
                ic::ARROWS_CLOCKWISE,
                "Retry saving settings",
                Kind::Danger,
            )
            .clicked()
            {
                self.persist();
                if !self.save_failed {
                    self.notify("Settings saved");
                }
            }
            x += 212.;
        }
        if self.notice(
            ui,
            rect(x, footer.top(), gear.left() - x - 8., footer.height()),
        ) {
            return;
        }
        if !self.save_failed {
            let status = if self.closing {
                "Closing safely"
            } else if self.stopping {
                "Finishing session"
            } else if let Some(message) = warning {
                message
            } else if busy {
                &self.monitor.message
            } else if self.transfer.is_some() {
                "Installing models"
            } else if self.config_dirty.is_some() {
                "Saving settings…"
            } else if self.page == Page::Settings {
                "Settings saved locally"
            } else if !self.installed(&self.cfg.model) {
                "Speech model required"
            } else if crate::startup::cpu_safe() {
                "CPU safe mode"
            } else {
                "Ready to record"
            };
            let color = if warning.is_some() {
                p.orange
            } else if recording {
                p.red
            } else if !busy && !self.installed(&self.cfg.model) && self.page != Page::Settings {
                p.orange
            } else {
                p.mint
            };
            ui.painter().circle_filled(pos2(x + 5., y), 3.7, color);
            let width = (measure(ui, status, regular(12.5)) + 3.)
                .clamp(65., if busy { 202. } else { 298. });
            single(
                ui,
                rect(x + 17., y - 13., width, 26.),
                status,
                regular(12.5),
                if warning.is_some() { p.orange } else { p.dim },
            );
            x += width + 37.;
        }
        if !busy {
            return;
        }
        let m = &self.monitor.metrics;
        for (symbol, value) in [
            (ic::GRAPHICS_CARD, m.engine.clone()),
            (ic::CPU, format!("CPU {:.0}%", m.cpu)),
            (
                ic::VIDEO_CAMERA,
                if m.camera_fps > 0. {
                    format!("{:.0} fps", m.camera_fps)
                } else {
                    String::new()
                },
            ),
            (
                ic::TIMER,
                if m.transcript_ms > 0 {
                    format!("{} ms", m.transcript_ms)
                } else {
                    String::new()
                },
            ),
            (
                ic::PULSE,
                if m.rtf > 0. {
                    format!("{:.2}× RTF", m.rtf)
                } else {
                    String::new()
                },
            ),
        ] {
            let width = measure(ui, &value, regular(12.5)) + 44.;
            if value.is_empty() || x + width > gear.left() {
                continue;
            }
            line(ui, pos2(x - 12., y - 7.), pos2(x - 12., y + 7.), p.line);
            icon(ui, pos2(x + 8., y), symbol, 16., p.muted);
            text(ui, pos2(x + 23., y), value, regular(12.5), p.dim);
            x += width;
        }
    }

    pub(super) fn heading(&self, ui: &Ui, body: Rect, title: &str, subtitle: &str) -> Rect {
        let p = self.theme;
        let h = if body.height() < 615. { 80. } else { 98. };
        let reserved = match self.page {
            Page::History => 0.,
            Page::Review => 144.,
            _ => 215.,
        };
        let width = body.width() - reserved;
        single(
            ui,
            at(body, 0., h * 0.37 - 18., width, 36.),
            title,
            strong(if h > 80. { 26. } else { 22. }),
            p.fg,
        );
        let hint = at(body, 0., h * 0.37 + 15., width, 24.);
        single(ui, hint, subtitle, regular(13.5), p.dim);
        if measure(ui, subtitle, regular(13.5)) > width {
            ui.interact(hint, ui.make_persistent_id("page-detail"), Sense::hover())
                .on_hover_text(subtitle);
        }
        at(body, 0., h, body.width(), body.height() - h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_pressure_distinguishes_queued_work_from_lost_input() {
        let mut status = Monitor {
            phase: Phase::Recording,
            mic_ok: true,
            ..Default::default()
        };
        status.metrics.depth = 1;
        assert_eq!(speech_warning(&status), None);
        status.metrics.rtf = 1.15;
        assert_eq!(speech_warning(&status), Some("Transcript catching up"));
        status.metrics.rtf = 0.1;
        status.metrics.depth = 2;
        assert_eq!(speech_warning(&status), Some("Transcript catching up"));
        status.metrics.depth = 0;
        assert_eq!(speech_warning(&status), None);
        status.metrics.dropped_windows = 1;
        assert_eq!(speech_warning(&status), Some("Speech window lost"));
        status.mic_ok = false;
        assert_eq!(speech_warning(&status), None);
        status.phase = Phase::Stopped;
        status.mic_ok = true;
        assert_eq!(speech_warning(&status), None);
    }
}
