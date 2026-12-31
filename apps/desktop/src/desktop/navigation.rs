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
        let compact = area.width() < 1020.;
        let pad = if compact { 18. } else { 28. };
        let nav = at(area, 0., 0., area.width(), 66.);
        let y = nav.center().y;
        ui.painter().rect_filled(nav, 0, p.panel);
        hline(ui, nav, nav.bottom(), p.line);
        ui.painter().image(
            self.logo.id(),
            at(nav, pad, 16., 34., 34.),
            uv(),
            Color32::WHITE,
        );
        text(
            ui,
            pos2(nav.left() + pad + 45., y),
            "VoxTrack",
            strong(21.),
            p.fg,
        );
        let mut left = nav.left() + pad + if compact { 155. } else { 193. };
        let nav_page = if self.page == Page::Review {
            Page::History
        } else {
            self.page
        };
        for (page, label, symbol) in [
            (Page::Studio, "Studio", ic::WAVEFORM),
            (Page::People, "Participants", ic::USERS),
            (Page::History, "History", ic::CLOCK_COUNTER_CLOCKWISE),
            (Page::Models, "Models", ic::CUBE),
        ] {
            let width = measure(ui, label, strong(13.)) + if compact { 26. } else { 58. };
            let r = rect(left, y - 18., width, 36.);
            if button(
                ui,
                p,
                r,
                label,
                if compact { "" } else { symbol },
                label,
                if nav_page == page {
                    Kind::Selected
                } else {
                    Kind::Plain
                },
            )
            .clicked()
            {
                self.set_page(page);
            }
            if page == Page::Models && (!self.installed(&self.cfg.model) || self.transfer.is_some())
            {
                ui.painter()
                    .circle_filled(r.right_top() + vec2(-4., 4.), 3., p.orange);
            }
            if page == Page::Studio && self.recording() && self.page != Page::Studio {
                ui.painter()
                    .circle_filled(r.right_top() + vec2(-3., 4.), 4., p.red);
            }
            left += width + 4.;
        }
        let end = nav.right() - pad;
        let right = end - 86.;
        if right - left > 157. {
            line(
                ui,
                pos2(right - 9., y - 11.),
                pos2(right - 9., y + 11.),
                p.line,
            );
            if self.recording() && self.page != Page::Studio {
                if button(
                    ui,
                    p,
                    rect(right - 155., y - 16., 135., 32.),
                    "return-recording",
                    ic::RECORD,
                    &timestamp(self.monitor.elapsed),
                    Kind::Danger,
                )
                .on_hover_text("Recording in progress")
                .clicked()
                {
                    self.set_page(Page::Studio);
                }
            } else {
                icon(ui, pos2(right - 126., y), ic::SHIELD_CHECK, 17., p.mint);
                text(ui, pos2(right - 111., y), "Local only", regular(13.), p.dim);
            }
        }
        if glyph(
            ui,
            p,
            rect(end - 80., y - 17., 36., 34.),
            "theme",
            if p.light { ic::MOON } else { ic::SUN },
            if p.light {
                "Switch to dark mode"
            } else {
                "Switch to light mode"
            },
        ) {
            self.theme_toggle(ui.ctx());
        }
        if button(
            ui,
            p,
            rect(end - 36., y - 17., 36., 34.),
            "settings",
            ic::GEAR_SIX,
            "",
            if self.page == Page::Settings {
                Kind::Selected
            } else {
                Kind::Plain
            },
        )
        .on_hover_text("Settings")
        .clicked()
        {
            self.set_page(Page::Settings);
        }
        let footer = rect(area.left(), area.bottom() - 38., area.width(), 38.);
        ui.painter().rect_filled(footer, 0, p.panel);
        hline(ui, footer, footer.top(), p.line);
        let y = footer.center().y;
        let busy = self.run.is_some();
        let active = busy && matches!(self.monitor.phase, Phase::Recording | Phase::Preview);
        let mut x = footer.left() + pad;
        ui.painter().circle_filled(
            pos2(x + 4., y),
            3.7,
            if self.recording() {
                p.red
            } else if active {
                p.mint
            } else {
                p.muted
            },
        );
        let warning =
            speech_warning(&self.monitor).filter(|_| busy && !self.closing && !self.stopping);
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
        } else if !self.installed(&self.cfg.model) {
            "Setup needed"
        } else {
            "Ready"
        };
        if self.save_failed {
            if button(
                ui,
                p,
                rect(x, y - 14., 171., 28.),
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
        } else {
            single(
                ui,
                rect(x + 17., y - 12., if compact { 156. } else { 193. }, 24.),
                status,
                regular(12.),
                if warning.is_some() { p.orange } else { p.dim },
            );
        }
        x += if compact { 180. } else { 216. };
        let m = &self.monitor.metrics;
        let engine = if m.engine.is_empty() {
            "—"
        } else {
            &m.engine
        };
        let ongoing = |n: f32, unit: &str| {
            if n > 0. && busy {
                format!("{n:.0} {unit}")
            } else {
                format!("— {unit}")
            }
        };
        for (symbol, value, w) in [
            (
                ic::GRAPHICS_CARD,
                if busy && m.engine.is_empty() {
                    "Preview".into()
                } else if self.run.is_none() && m.engine.is_empty() {
                    "On device".into()
                } else {
                    engine.to_owned()
                },
                115.,
            ),
            (
                ic::CPU,
                if active {
                    format!("CPU {:.0}%", m.cpu)
                } else {
                    "CPU —".into()
                },
                104.,
            ),
            (ic::VIDEO_CAMERA, ongoing(m.camera_fps, "FPS"), 101.),
            (ic::TIMER, ongoing(m.transcript_ms as f32, "ms"), 103.),
            (
                ic::PULSE,
                if m.rtf > 0. {
                    format!("{:.2}× RTF", m.rtf)
                } else {
                    "RTF —".into()
                },
                106.,
            ),
        ] {
            if x + w > footer.right() - 148. {
                break;
            }
            icon(ui, pos2(x + 7., y), symbol, 16., p.muted);
            text(ui, pos2(x + 22., y), value, regular(12.), p.dim);
            x += w;
        }
        if button(
            ui,
            p,
            rect(footer.right() - pad - 129., y - 14., 129., 28.),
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
        rect(
            nav.left() + pad,
            nav.bottom(),
            nav.width() - 2. * pad,
            footer.top() - nav.bottom() - pad.min(21.),
        )
    }
    pub(super) fn heading(&self, ui: &Ui, body: Rect, title: &str, subtitle: &str) -> Rect {
        let p = self.theme;
        let top = body.top();
        let h = if body.height() > 560. { 92. } else { 75. };
        text(
            ui,
            pos2(body.left(), top + h * 0.39),
            title,
            strong(if h > 80. { 25. } else { 22. }),
            p.fg,
        );
        text(
            ui,
            pos2(body.left(), top + h * 0.39 + 26.),
            subtitle,
            regular(13.),
            p.muted,
        );
        rect(body.left(), top + h, body.width(), body.height() - h)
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
