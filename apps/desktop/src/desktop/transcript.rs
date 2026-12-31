use super::*;
use audio_capture::playback::Playback;
use egui::ScrollArea;

#[derive(Default)]
struct Layout {
    width: f32,
    query: String,
    next: usize,
    entries: Vec<(usize, f32, f32)>,
    height: f32,
}
impl Layout {
    /// Shift-click operates on consecutive visible search results. The source
    /// row numbers can contain gaps where another speaker was filtered out.
    fn select(
        &self,
        selected: &mut BTreeSet<usize>,
        anchor: &mut Option<usize>,
        index: usize,
        shift: bool,
    ) {
        let find = |target| self.entries.binary_search_by_key(&target, |e| e.0).ok();
        if shift
            && let Some(from) = anchor.and_then(find)
            && let Some(to) = find(index)
        {
            selected.extend(
                self.entries[from.min(to)..=from.max(to)]
                    .iter()
                    .map(|e| e.0),
            );
            *anchor = Some(index);
        } else if selected.remove(&index) {
            *anchor = None;
        } else {
            selected.insert(index);
            *anchor = Some(index);
        }
    }
}
#[derive(Default)]
pub(super) struct Transcript {
    pub session: Option<Session>,
    pub rows: Vec<Segment>,
    pub selected: BTreeSet<usize>,
    pub query: String,
    pub find: bool,
    layout: Layout,
    jump: Option<usize>,
    anchor: Option<usize>,
    player: Option<Playback>,
    position: Ms,
}
impl Transcript {
    pub fn loaded(session: Session, rows: Vec<Segment>) -> Self {
        Self {
            session: Some(session),
            rows,
            ..Default::default()
        }
    }
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }
    pub fn invalidate(&mut self) {
        self.clear_selection();
        self.layout = Layout::default();
    }
    pub fn playing(&self) -> bool {
        self.player.is_some()
    }
    pub fn stop_playback(&mut self) {
        if let Some(player) = self.player.take() {
            self.position = player.position();
        }
    }
    pub fn seek(&mut self, index: usize, root: &Path, play: bool) -> Result<()> {
        if index >= self.rows.len() {
            return Ok(());
        }
        self.stop_playback();
        self.position = self.rows[index].start;
        self.jump = Some(index);
        if play && let Some(s) = self.session.as_ref().filter(|s| s.finished && s.recorded) {
            self.player = Some(Playback::from_time(
                &session_store::Store::open(root)?.audio_path(s.id),
                self.position,
            )?);
        }
        Ok(())
    }
    fn sync_layout(&mut self, ui: &Ui, width: f32) {
        if (self.layout.width - width).abs() > 0.5
            || self.query != self.layout.query
            || self.rows.len() < self.layout.next
        {
            self.layout = Layout {
                width,
                query: self.query.clone(),
                ..Default::default()
            };
        }
        let query = self.query.trim().to_lowercase();
        let layout = &mut self.layout;
        for (i, s) in self.rows.iter().enumerate().skip(layout.next) {
            if !query.is_empty()
                && !s.speaker.name.to_lowercase().contains(&query)
                && !s.text.to_lowercase().contains(&query)
                && !timestamp(s.start).contains(&query)
            {
                continue;
            }
            let h = ui
                .painter()
                .layout(
                    s.text.clone(),
                    regular(15.5),
                    Color32::WHITE,
                    (width - 99.).max(60.),
                )
                .size()
                .y
                + 61.;
            layout.entries.push((i, layout.height, h));
            layout.height += h;
        }
        layout.next = self.rows.len();
    }
    pub fn jump_to_time(&mut self, at: Ms, root: &Path, play: bool) -> Result<()> {
        self.query.clear();
        let idx = self
            .rows
            .partition_point(|s| s.start <= at)
            .saturating_sub(1);
        self.seek(idx, root, play)
    }
}
enum Action {
    Edit,
    Correct,
    Seek(usize),
    Export,
    Jump,
    Audio(bool),
    Settings,
    History,
    Storage,
    Setup,
    UseInstalled(&'static str),
}

enum Blank {
    Setup(Option<&'static catalog::Entry>),
    Ready,
    Listening,
    Loading,
    NoSpeech,
}

impl Blank {
    fn show(
        &self,
        ui: &Ui,
        p: Theme,
        r: Rect,
        model: &str,
        levels: &[f32],
        history: bool,
    ) -> Option<Action> {
        let short = r.height() < 275.;
        let small = r.width() < 425.;
        let middle = r.center();
        let title = match self {
            Self::Loading => "Preparing the microphone…",
            Self::Listening => "Listening for speech…",
            Self::NoSpeech => "No speech captured",
            Self::Ready => "Ready to transcribe",
            Self::Setup(Some(_)) => "Use an installed model",
            Self::Setup(None) => "Install your speech model",
        };
        let details = match self {
            Self::Loading => "Recording starts when the models are ready.".to_owned(),
            Self::Listening => "The first words will appear here as you speak.".to_owned(),
            Self::NoSpeech => "This session has no transcript lines.".to_owned(),
            Self::Ready => {
                "Start recording to see speech, speaker labels and timestamps here.".to_owned()
            }
            Self::Setup(Some(entry)) => format!(
                "{model} needs setup. {} is already installed on this computer.",
                entry.title
            ),
            Self::Setup(None) => {
                format!("{model} is selected. Install it once to transcribe offline.")
            }
        };
        let center_y = middle.y
            - if matches!(self, Self::Setup(Some(_))) {
                27.
            } else if short {
                20.
            } else {
                6.
            };
        let primary = match self {
            Self::Setup(_) => Some((
                "setup-review",
                ic::CUBE,
                "Review model files",
                Action::Setup,
            )),
            Self::Ready if history => Some((
                "past-sessions",
                ic::CLOCK_COUNTER_CLOCKWISE,
                "Open history",
                Action::History,
            )),
            Self::Ready => Some((
                "speech-config",
                ic::FADERS_HORIZONTAL,
                "Speech settings",
                Action::Settings,
            )),
            _ => None,
        };
        let maximum = (r.width() - 46.).clamp(145., 340.);
        let y = if primary.is_none() {
            center_y + 17.
        } else {
            center_y
        };
        if !short {
            let at = pos2(middle.x, y - 69.);
            if matches!(self, Self::Listening) {
                for (i, &sample) in levels.iter().enumerate() {
                    let x = at.x + (i as f32 - (levels.len() as f32 - 1.) * 0.5) * 5.;
                    let h = (sample.sqrt() * 94.).clamp(1.5, 35.);
                    ui.painter()
                        .rect_filled(rect(x - 1.6, at.y - h, 3.2, h * 2.), 3, p.mint);
                }
            } else {
                document_mark(ui, p, at);
            }
        }
        centered(
            ui,
            pos2(middle.x, y),
            title,
            strong(if small { 18. } else { 21. }),
            p.fg,
        );
        let mut job = egui::text::LayoutJob::simple(details, regular(14.), p.dim, maximum);
        job.halign = Align::Center;
        let galley = ui.painter().layout_job(job);
        let next = y + 22. + galley.size().y;
        ui.painter().galley(pos2(middle.x, y + 22.), galley, p.dim);
        if let Some((id, symbol, caption, action)) = primary {
            let target = Rect::from_center_size(
                pos2(middle.x, next + 36.),
                vec2(if small { 181. } else { 197. }, 37.),
            );
            if target.bottom() < r.bottom() - 7.
                && button(ui, p, target, id, symbol, caption, Kind::Subtle).clicked()
            {
                return Some(action);
            }
            if let Self::Setup(Some(entry)) = self {
                let caption = format!("Use {}", entry.title);
                let width = (measure(ui, &caption, strong(14.)) + 50.)
                    .max(target.width())
                    .min(r.width() - 12.);
                let alternative =
                    Rect::from_center_size(target.center() + vec2(0., 44.), vec2(width, 37.));
                if alternative.bottom() < r.bottom() - 7.
                    && button(
                        ui,
                        p,
                        alternative,
                        "use-installed",
                        ic::CHECK_CIRCLE,
                        &caption,
                        Kind::Selected,
                    )
                    .clicked()
                {
                    return Some(Action::UseInstalled(entry.id.as_str()));
                }
            }
        }
        None
    }
}

// A paper-and-sound mark for the empty document. During listening this is
// replaced with the recent microphone levels.
fn document_mark(ui: &Ui, p: Theme, center: Pos2) {
    let paint = ui.painter();
    for i in -22_i32..=22 {
        let n = i.unsigned_abs() as f32;
        let x = center.x + 5. * i as f32;
        let h = 1.6 + (1. - n / 23.) * (8. + (1. + (i as f32 * 1.72).cos()) * 12.);
        paint.rect_filled(
            rect(x - 1.4, center.y - h, 2.8, h * 2.),
            2,
            tint(if i < 0 { p.mint } else { p.blue }, (95. - n * 3.) as u8),
        );
    }
    let sheet = Rect::from_center_size(center, vec2(65., 78.));
    paint.rect(
        sheet.translate(vec2(7., -4.)),
        10,
        p.surface,
        Stroke::new(1., p.line),
        StrokeKind::Inside,
    );
    paint.rect(
        sheet,
        10,
        p.high,
        Stroke::new(1., tint(p.dim, 67)),
        StrokeKind::Inside,
    );
    for i in 0..2 {
        let y = sheet.top() + 19. + i as f32 * 27.;
        let ink = if i == 0 { p.mint } else { p.blue };
        paint.circle_filled(pos2(sheet.left() + 14., y), 3.7, ink);
        for (dy, length, fg) in [
            (0., if i == 0 { 21. } else { 27. }, ink),
            (8., 30., tint(p.dim, 127)),
            (14., 21., tint(p.dim, 95)),
        ] {
            paint.rect_filled(rect(sheet.left() + 24., y + dy - 1.3, length, 2.6), 2, fg);
        }
    }
}

impl Desktop {
    pub(super) fn transcript_panel(&mut self, ui: &mut Ui, r: Rect, review: bool) {
        let p = self.theme;
        panel(ui, r, p);
        let recording = self.recording() && !review;
        // Never feed retained audio back into a live microphone, even from History.
        let allow_playback = !self.recording()
            && !self.pending_record
            && self
                .run
                .as_ref()
                .is_none_or(|_| self.monitor.phase == Phase::Preview);
        let partial = if recording {
            self.monitor.partial.clone()
        } else {
            String::new()
        };
        let has_model = self.installed(&self.cfg.model);
        let name = catalog::entry(&self.cfg.model)
            .map_or("The speech model", |entry| entry.title.as_str());
        let keep_audio = self.active_settings().keep_audio;
        let history = !self.history.is_empty();
        // When exactly one alternative is available, offer a direct way back
        // to it. Never change a model merely because another one is missing.
        let alternative = if !has_model && !review && !self.inputs_locked() {
            let mut available = CATALOG
                .iter()
                .filter(|e| e.role == "Speech" && self.installed(&e.id));
            available.next().filter(|_| available.next().is_none())
        } else {
            None
        };
        let waiting = self.run.is_some() && self.monitor.phase == Phase::Loading && !review;
        let key = if review { "review" } else { "live" };
        let doc = if review {
            &mut self.review
        } else {
            &mut self.transcript
        };
        if let Some(player) = &doc.player {
            doc.position = player.position();
            if player.ended() {
                if player.failed() {
                    self.toast = Some((
                        "Audio playback failed. Check the recording and output device.".into(),
                        true,
                        Instant::now(),
                    ));
                }
                doc.stop_playback();
                doc.position = 0;
            }
        }
        let playable = allow_playback
            && doc
                .session
                .as_ref()
                .is_some_and(|s| s.recorded && s.finished);
        let has_rows = !doc.rows.is_empty();
        let mut action = None;
        section_title(ui, p, r, ic::TEXT_ALIGN_LEFT, "Transcript");
        let y = r.top() + 27.;
        let end = r.right() - 15.;
        let mut start = end - 99.;
        if has_rows
            && button(
                ui,
                p,
                rect(start, y - 16., 99., 32.),
                "export",
                ic::EXPORT,
                "Export",
                Kind::Subtle,
            )
            .clicked()
        {
            action = Some(Action::Export);
        }
        start -= 41.;
        let focus = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        if has_rows
            && (glyph(
                ui,
                p,
                rect(start, y - 16., 32., 32.),
                "find",
                ic::MAGNIFYING_GLASS,
                "Search transcript (Ctrl+F)",
            ) || focus)
        {
            doc.find = focus || !doc.find;
            if !doc.find {
                doc.query.clear();
            } else {
                ui.memory_mut(|m| m.request_focus(ui.make_persistent_id("filter")));
            }
        }
        if r.width() > 445. && has_rows {
            start -= 38.;
            if glyph(
                ui,
                p,
                rect(start, y - 16., 32., 32.),
                "jump-to",
                ic::CLOCK,
                "Go to timestamp",
            ) {
                action = Some(Action::Jump);
            }
        }
        if has_rows && r.width() > 510. {
            start -= 38.;
            if glyph(
                ui,
                p,
                rect(start, y - 16., 32., 32.),
                "copy-full",
                ic::COPY,
                "Copy transcript",
            ) {
                let value = doc
                    .rows
                    .iter()
                    .map(|s| format!("[{}] {}: {}", timestamp(s.start), s.speaker.name, s.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.ctx().copy_text(value);
            }
        }
        if !has_rows && !recording && !review && !waiting {
            let label = if keep_audio {
                "Audio + transcript"
            } else {
                "Transcript only"
            };
            let w = measure(ui, label, regular(12.5)) + 32.;
            let info = rect(end - w, y - 14., w, 28.);
            if button(
                ui,
                p,
                info,
                "recording-storage",
                ic::LOCK_SIMPLE,
                label,
                Kind::Plain,
            )
            .on_hover_text("Change what is saved in Storage settings")
            .clicked()
            {
                action = Some(Action::Storage);
            }
        }
        let mut top = r.top() + 54.;
        if doc.find {
            let field = rect(r.left() + 14., top, r.width() - 71., 34.);
            let response = edit(
                ui,
                p,
                field,
                "filter",
                &mut doc.query,
                "Find text, a speaker or a time",
            );
            if response.changed() {
                doc.clear_selection();
            }
            if glyph(
                ui,
                p,
                rect(field.right() + 5., top, 35., 34.),
                "cancel-search",
                ic::X,
                "Close search",
            ) || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                doc.find = false;
                doc.query.clear();
            }
            top += 45.;
        }
        hline(ui, r, top, p.line);
        if !doc.selected.is_empty() {
            let bar = rect(r.left() + 1., top + 1., r.width() - 2., 43.);
            ui.painter().rect_filled(bar, 0, tint(p.mint, 14));
            let x = bar.left() + 12.;
            if glyph(
                ui,
                p,
                rect(x, bar.top() + 6., 30., 30.),
                "clear-selection",
                ic::X,
                "Clear selection",
            ) {
                doc.clear_selection();
            }
            text(
                ui,
                pos2(x + 36., bar.center().y),
                format!("{} selected", doc.selected.len()),
                strong(12.),
                p.mint,
            );
            if doc.selected.len() == 1
                && r.width() > 353.
                && button(
                    ui,
                    p,
                    rect(bar.right() - 225., bar.top() + 6., 70., 31.),
                    "edit",
                    ic::PENCIL_SIMPLE,
                    "Edit",
                    Kind::Plain,
                )
                .clicked()
            {
                action = Some(Action::Edit);
            }
            if button(
                ui,
                p,
                rect(bar.right() - 152., bar.top() + 6., 141., 31.),
                "correct",
                ic::USER_SWITCH,
                "Set speaker",
                Kind::Selected,
            )
            .clicked()
            {
                action = Some(Action::Correct);
            }
            top += 44.;
        }

        let show_footer = playable || has_rows || recording || review;
        let bottom = r.bottom()
            - if playable {
                58.
            } else if show_footer {
                42.
            } else {
                1.
            };
        let viewport = rect(r.left() + 1., top + 1., r.width() - 2., bottom - top - 2.);
        let width = viewport.width() - 6.;
        doc.sync_layout(ui, width);
        if !has_rows && partial.is_empty() {
            let state = if waiting {
                Blank::Loading
            } else if recording {
                Blank::Listening
            } else if review || doc.session.is_some() {
                Blank::NoSpeech
            } else if !has_model {
                Blank::Setup(alternative)
            } else {
                Blank::Ready
            };
            if let Some(event) = state.show(ui, p, viewport, name, &self.active_input, history) {
                action = Some(event);
            }
        } else if doc.layout.entries.is_empty() && (partial.is_empty() || !doc.query.is_empty()) {
            centered(
                ui,
                viewport.center(),
                "No matching segments",
                regular(14.),
                p.muted,
            );
        } else {
            let mut list = child(ui, viewport, "transcript-viewport");
            list.spacing_mut().item_spacing.y = 0.;
            let mut scroll = ScrollArea::vertical()
                .id_salt((key, doc.session.as_ref().map(|s| s.id)))
                .auto_shrink([false, false])
                .stick_to_bottom(recording && doc.query.is_empty() && doc.jump.is_none());
            if let Some(index) = doc.jump.take()
                && let Some((_, y, h)) = doc.layout.entries.iter().find(|(i, _, _)| *i == index)
            {
                scroll = scroll.vertical_scroll_offset((y - (viewport.height() - h) * 0.4).max(0.));
            }
            let part = if partial.is_empty() || !doc.query.is_empty() {
                None
            } else {
                Some(
                    ui.painter()
                        .layout(partial, regular(15.5), p.dim, (width - 99.).max(60.)),
                )
            };
            scroll.show_viewport(&mut list, |ui, view| {
                let base = ui.max_rect().min;
                let layout = &doc.layout;
                let total = layout.height + part.as_ref().map_or(0., |g| g.size().y + 61.);
                ui.set_min_size(vec2(width, total.max(0.)));
                let first = layout
                    .entries
                    .partition_point(|(_, y, h)| y + h < view.top());
                for &(idx, offset, h) in &layout.entries[first..] {
                    if offset > view.bottom() {
                        break;
                    }
                    let s = &doc.rows[idx];
                    let row = rect(base.x, base.y + offset, width, h);
                    let selected = doc.selected.contains(&idx);
                    let playing =
                        doc.position >= s.start && doc.position < s.end && doc.player.is_some();
                    let strip = rect(row.left() + 4., row.top() + 3., row.width() - 5., h - 6.);
                    let hover = ui.rect_contains_pointer(strip);
                    if selected || playing || hover {
                        ui.painter().rect_filled(
                            strip,
                            8,
                            if selected || playing {
                                tint(p.mint, 21)
                            } else {
                                p.surface
                            },
                        );
                    }
                    if playing {
                        ui.painter().rect_filled(
                            rect(strip.left(), strip.top() + 6., 3., strip.height() - 12.),
                            2,
                            p.mint,
                        );
                    }
                    let tag = match s.speaker.track.or(s.speaker.profile.map(|a| a as u64)) {
                        Some(id) => [p.mint, p.blue, p.purple, p.orange][id as usize % 4],
                        None if s.speaker.corrected => p.mint,
                        None => p.muted,
                    };
                    let at_y = row.top() + 24.;
                    let x = row.left() + 61.;
                    if hover || selected {
                        let check = rect(row.left() + 14., at_y - 14., 32., 32.);
                        icon(
                            ui,
                            check.center(),
                            if selected {
                                ic::CHECK_SQUARE
                            } else {
                                ic::SQUARE
                            },
                            21.,
                            if selected { p.mint } else { p.dim },
                        );
                    } else {
                        badge(
                            ui,
                            pos2(row.left() + 30., at_y + 8.),
                            16.,
                            &s.speaker.name,
                            tag,
                        );
                    }
                    let right = row.right() - 13.;
                    let jump = rect(right - 84., at_y - 12., 82., 24.);
                    let name = rect(x, at_y - 12., jump.left() - x - 4., 24.);
                    single(ui, name, &s.speaker.name, strong(14.), tag);
                    let clock_hit = hit(ui, jump, ("at", idx));
                    centered(
                        ui,
                        jump.center(),
                        timestamp(s.start),
                        mono(12.5),
                        if clock_hit.hovered() { p.mint } else { p.muted },
                    );
                    if clock_hit
                        .on_hover_text(if playable {
                            "Play from here"
                        } else {
                            "Go to this timestamp"
                        })
                        .clicked()
                    {
                        action = Some(Action::Seek(idx));
                    }
                    let galley = ui.painter().layout(
                        s.text.clone(),
                        regular(15.5),
                        p.fg,
                        (width - 99.).max(60.),
                    );
                    ui.painter().galley(pos2(x, row.top() + 41.), galley, p.fg);
                    let body = rect(row.left() + 5., row.top() + 37., width - 7., h - 39.);
                    let lhs = rect(
                        row.left() + 6.,
                        row.top() + 4.,
                        jump.left() - row.left() - 8.,
                        33.,
                    );
                    let resp = hit(ui, body, ("row", idx)).union(hit(ui, lhs, ("who", idx)));
                    if resp.clicked() {
                        let shift = ui.input(|i| i.modifiers.shift);
                        layout.select(&mut doc.selected, &mut doc.anchor, idx, shift);
                    }
                    if resp.double_clicked() {
                        doc.selected.clear();
                        doc.selected.insert(idx);
                        doc.anchor = Some(idx);
                        action = Some(Action::Edit);
                    }
                    if resp.secondary_clicked() {
                        doc.selected.insert(idx);
                        doc.anchor = Some(idx);
                        action = Some(Action::Correct);
                    }
                    hline(ui, strip, row.bottom(), tint(p.line, 165));
                }
                if let Some(g) = part {
                    let y = base.y + layout.height;
                    icon(ui, pos2(base.x + 30., y + 28.), ic::WAVEFORM, 20., p.mint);
                    text(
                        ui,
                        pos2(base.x + 61., y + 23.),
                        "Transcribing…",
                        strong(13.),
                        p.mint,
                    );
                    ui.painter().galley(pos2(base.x + 61., y + 42.), g, p.dim);
                }
            });
        }
        let footer = rect(r.left() + 1., bottom, r.width() - 2., r.bottom() - bottom);
        if show_footer {
            hline(ui, footer, bottom, p.line);
        }
        let cy = footer.center().y;
        if playable {
            let symbol = if doc.playing() { ic::PAUSE } else { ic::PLAY };
            if button(
                ui,
                p,
                rect(r.left() + 14., cy - 17., 36., 34.),
                "audio-play",
                symbol,
                "",
                Kind::Selected,
            )
            .clicked()
            {
                action = Some(Action::Audio(!doc.playing()));
            }
            let duration = doc.session.as_ref().unwrap().duration_ms.max(1);
            let track = rect(r.left() + 64., cy - 9., r.width() - 236., 18.);
            let progress = rect(track.left(), cy - 2., track.width(), 4.);
            ui.painter().rect_filled(progress, 3, p.high);
            let ratio = (doc.position as f32 / duration as f32).min(1.);
            ui.painter().rect_filled(
                rect(
                    progress.left(),
                    progress.top(),
                    ratio * progress.width(),
                    4.,
                ),
                3,
                p.mint,
            );
            let skip = hit(ui, track, "progress");
            if skip.clicked()
                && let Some(pos) = skip.interact_pointer_pos()
            {
                let at = ((pos.x - track.left()) / track.width() * duration as f32) as Ms;
                doc.stop_playback();
                doc.position = at;
                action = Some(Action::Audio(true));
            }
            text(
                ui,
                pos2(track.right() + 13., cy),
                format!("{} / {}", timestamp(doc.position), timestamp(duration)),
                mono(12.),
                p.dim,
            );
        } else if show_footer {
            let message = if !doc.query.is_empty() {
                format!("{} matches", doc.layout.entries.len())
            } else if has_rows {
                format!(
                    "{} {}",
                    doc.rows.len(),
                    if doc.rows.len() == 1 { "line" } else { "lines" }
                )
            } else if recording {
                "Listening".into()
            } else {
                "Local transcript".into()
            };
            text(
                ui,
                pos2(footer.left() + 18., cy),
                message,
                regular(12.),
                p.muted,
            );
            let note = if has_rows && recording {
                "Saving locally"
            } else if has_rows {
                "Saved locally"
            } else if keep_audio {
                "Audio + transcript"
            } else {
                "Transcript only"
            };
            let w = measure(ui, note, regular(12.));
            icon(
                ui,
                pos2(footer.right() - w - 36., cy),
                ic::LOCK_SIMPLE,
                14.,
                p.muted,
            );
            text(
                ui,
                pos2(footer.right() - w - 18., cy),
                note,
                regular(12.),
                p.muted,
            );
        }
        match action {
            Some(Action::Setup) => self.review_setup(),
            Some(Action::UseInstalled(id)) => {
                self.cfg.model = id.to_owned();
                self.model_changed();
                ui.ctx().request_repaint();
            }
            Some(Action::Settings) => {
                self.settings_tab = SettingsTab::Speech;
                self.set_page(Page::Settings);
            }
            Some(Action::Storage) => {
                self.settings_tab = SettingsTab::Storage;
                self.set_page(Page::Settings);
            }
            Some(Action::History) => self.set_page(Page::History),
            Some(Action::Export) => self.dialog = Some(Dialog::Export(Format::Text)),
            Some(Action::Edit) => {
                if let Some(&idx) = doc.selected.first() {
                    self.dialog = Some(Dialog::Edit(idx, doc.rows[idx].text.clone()));
                }
            }
            Some(Action::Correct) => self.dialog = Some(Dialog::Correct(String::new())),
            Some(Action::Seek(i)) => {
                if let Err(e) = doc.seek(i, &self.cfg.storage, playable) {
                    self.error(e);
                }
            }
            Some(Action::Jump) => self.dialog = Some(Dialog::Jump(String::new())),
            Some(Action::Audio(play)) => {
                doc.stop_playback();
                if play
                    && playable
                    && let Some(session) = &doc.session
                {
                    let opened = session_store::Store::open(&self.cfg.storage).and_then(|store| {
                        Playback::from_time(&store.audio_path(session.id), doc.position)
                    });
                    match opened {
                        Ok(player) => doc.player = Some(player),
                        Err(e) => self.error(e),
                    }
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shift_ranges_follow_visible_rows_in_both_directions() {
        let layout = Layout {
            entries: [0, 3, 5, 6, 12]
                .into_iter()
                .map(|id| (id, 0., 20.))
                .collect(),
            ..Default::default()
        };
        for (start, end) in [(3, 12), (12, 3)] {
            let mut selected = BTreeSet::new();
            let mut anchor = None;
            layout.select(&mut selected, &mut anchor, start, false);
            layout.select(&mut selected, &mut anchor, end, true);
            assert_eq!(selected, BTreeSet::from([3, 5, 6, 12]));
            assert_eq!(anchor, Some(end));
            layout.select(&mut selected, &mut anchor, end, false);
            assert!(!selected.contains(&end));
            assert_eq!(anchor, None);
        }
    }
    #[test]
    fn two_hours_of_rows_keep_search_and_time_navigation_consistent() {
        let mut doc = Transcript::default();
        for i in 0..3600 {
            doc.rows.push(Segment {
                start: i * 2000,
                end: i * 2000 + 1700,
                text: if i % 4 == 2 {
                    "Zurück zum ersten Punkt."
                } else {
                    "Second item."
                }
                .into(),
                speaker: Speaker::temporary(i % 2 + 1),
                ..Default::default()
            });
        }
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            doc.sync_layout(ui, 490.);
            assert_eq!(doc.layout.entries.len(), 3600);
            let height = doc.layout.height;
            doc.sync_layout(ui, 490.);
            assert_eq!(doc.layout.height, height);
            doc.query = "ZURÜCK".into();
            doc.sync_layout(ui, 490.);
            assert_eq!(doc.layout.entries.len(), 900);
            doc.query = "person 2".into();
            doc.sync_layout(ui, 330.);
            assert_eq!(doc.layout.entries.len(), 1800);
            doc.query = "01:59:58".into();
            doc.sync_layout(ui, 330.);
            assert_eq!(doc.layout.entries.len(), 1);
            assert_eq!(doc.layout.entries[0].0, 3599);
            doc.jump_to_time(3_602_321, Path::new("."), false).unwrap();
            assert!(doc.query.is_empty() && !doc.playing());
            assert_eq!(doc.jump, Some(1801));
            assert_eq!(doc.position, 3_602_000);
        });
    }
    #[test]
    fn clearing_and_invalidating_forget_previous_range_starts() {
        let mut doc = Transcript::default();
        doc.layout.entries = vec![(2, 0., 20.), (7, 20., 20.), (12, 40., 20.)];
        doc.layout
            .select(&mut doc.selected, &mut doc.anchor, 2, false);
        doc.clear_selection();
        doc.layout
            .select(&mut doc.selected, &mut doc.anchor, 12, true);
        assert_eq!(doc.selected, BTreeSet::from([12]));
        doc.invalidate();
        assert!(doc.selected.is_empty() && doc.anchor.is_none());
    }
}
