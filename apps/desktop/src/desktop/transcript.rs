use super::*;
use audio_capture::playback::Playback;
use common::UnassignedReason;
use egui::ScrollArea;

/// Left edge of the text column. The margin before it carries one lane per
/// speaker track, so a glance down the page shows who held the floor.
const GUTTER: f32 = 64.;
/// Right column for timestamps.
const TIMES: f32 = 96.;
/// Reading size of transcript text.
const BODY: f32 = 15.5;
/// Space above a change of speaker, including the line with the name.
const TURN: f32 = 36.;
/// Space above a line that continues the same speaker.
const CONTINUED: f32 = 2.;
const TAIL: f32 = 6.;

fn text_width(width: f32) -> f32 {
    (width - GUTTER - TIMES).max(60.)
}
fn lane_x(left: f32, lane: Option<usize>) -> f32 {
    left + 30. + lane.unwrap_or(LANES) as f32 * 6.
}
fn unknown(speaker: &Speaker) -> bool {
    speaker.track.is_none() && speaker.profile.is_none() && speaker.name == "Unknown"
}

// Keep the explanation separate from the editable label and from any
// participant name. Older sessions have no evidence to explain.
fn reason_text(reason: UnassignedReason) -> (&'static str, &'static str) {
    match reason {
        UnassignedReason::AudioOnly => (
            "Audio only",
            "The camera was off. For a solo recording, choose One speaker before you start.",
        ),
        UnassignedReason::InsufficientEvidence => (
            "Limited evidence",
            "There was too little synchronized speech and video. Check the camera view and microphone.",
        ),
        UnassignedReason::CompetingSignals => (
            "Conflicting signals",
            "The evidence did not point to one speaker. Check the voices and faces before labeling.",
        ),
        UnassignedReason::WeakActivity => (
            "Weak match",
            "The visible speech did not match the audio closely enough. Keep your mouth in view and check the mic level.",
        ),
        UnassignedReason::Mixed => (
            "Multiple reasons",
            "Different words lacked a reliable match for different reasons.",
        ),
    }
}

/// A reused color never implies the same person. A filtered-out or uncertain
/// line, a long pause and an explicit correction all start a fresh turn.
fn continues(rows: &[Segment], previous: Option<usize>, index: usize) -> bool {
    let Some(j) = previous.filter(|&j| j + 1 == index) else {
        return false;
    };
    let (a, b) = (&rows[j], &rows[index]);
    let (left, right) = (&a.speaker, &b.speaker);
    b.start.saturating_sub(a.end) < 1300
        && (right.track.is_some() || right.profile.is_some() || manual_label(right))
        && left.track == right.track
        && left.profile == right.profile
        && left.corrected == right.corrected
        && left.name == right.name
}

#[derive(Default)]
struct Layout {
    width: f32,
    query: String,
    next: usize,
    unknown: usize,
    assigned: std::collections::BTreeMap<String, usize>,
    occupied: [bool; LANES],
    entries: Vec<(usize, f32, f32)>,
    height: f32,
}
impl Layout {
    // Match the roster first. Assign spare colors to hand-entered names in
    // order of appearance, independent of the current search.
    fn reserve_lanes(&mut self, added: &[Segment]) {
        for s in added.iter().map(|r| &r.speaker) {
            if let Some(i) = lane(s.track, s.profile) {
                self.occupied[i] = true;
                if s.profile.is_some() || manual_label(s) {
                    self.assigned.entry(s.name.clone()).or_insert(i);
                }
            }
        }
        for s in added.iter().map(|r| &r.speaker).filter(|s| manual_label(s)) {
            if !self.assigned.contains_key(&s.name) {
                let slot = self
                    .occupied
                    .iter()
                    .position(|&used| !used)
                    .unwrap_or(self.assigned.len() % LANES);
                self.assigned.insert(s.name.clone(), slot);
                self.occupied[slot] = true;
            }
        }
    }

    fn speaker_lane(&self, speaker: &Speaker) -> Option<usize> {
        lane(speaker.track, speaker.profile).or_else(|| {
            if manual_label(speaker) {
                self.assigned.get(&speaker.name).copied()
            } else {
                None
            }
        })
    }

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
    // Only offer a name the user can verify against this transcript. Any
    // other named person, unresolved track or off-camera line cancels it.
    fn sole_label(&self) -> Option<String> {
        let mut speakers = self.rows.iter().map(|r| &r.speaker).filter(|s| !unknown(s));
        let first = speakers.next()?;
        let named = |s: &Speaker| s.profile.is_some() || manual_label(s);
        if !named(first)
            || speakers.any(|s| !named(s) || s.name != first.name || s.profile != first.profile)
        {
            return None;
        }
        Engine::recording_label(&first.name).ok()
    }
    pub(super) fn selected_unknown(&self) -> bool {
        !self.selected.is_empty()
            && self
                .selected
                .iter()
                .all(|&i| self.rows.get(i).is_some_and(|r| unknown(&r.speaker)))
    }
    pub(super) fn selected_explanation(&self) -> Option<&'static str> {
        let mut reason = None;
        for &index in &self.selected {
            let speaker = &self.rows.get(index)?.speaker;
            if !unknown(speaker) {
                return None;
            }
            let next = speaker.unassigned_reason?;
            reason = Some(if reason.is_none_or(|old| old == next) {
                next
            } else {
                UnassignedReason::Mixed
            });
        }
        reason.map(|r| reason_text(r).1)
    }
    fn select_unknown(&mut self) {
        self.clear_selection();
        self.selected.extend(
            self.rows
                .iter()
                .enumerate()
                .filter(|(_, r)| unknown(&r.speaker))
                .map(|(i, _)| i),
        );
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
        if self.rows.len() > layout.next {
            layout.reserve_lanes(&self.rows[layout.next..]);
        }
        for (i, s) in self.rows.iter().enumerate().skip(layout.next) {
            layout.unknown += usize::from(unknown(&s.speaker));
            if !query.is_empty()
                && !s.speaker.name.to_lowercase().contains(&query)
                && !s.text.to_lowercase().contains(&query)
                && !timestamp(s.start).contains(&query)
            {
                continue;
            }
            let lead = if continues(&self.rows, layout.entries.last().map(|e| e.0), i) {
                CONTINUED
            } else {
                TURN
            };
            let text = ui.painter().layout(
                s.text.clone(),
                regular(BODY),
                Color32::WHITE,
                text_width(width),
            );
            let h = text.size().y + lead + TAIL;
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
    Unknown,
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
        let ink = p.voice(Some(i));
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
        let width = r.width() - 8.;
        doc.sync_layout(ui, width);
        let mut action = None;
        let y = r.top() + 27.;
        let compact_title = r.width() < 425. && doc.layout.unknown > 0;
        if compact_title {
            text(ui, pos2(r.left() + 15., y), "Transcript", strong(16.), p.fg);
        } else {
            section_title(ui, p, r, ic::TEXT_ALIGN_LEFT, "Transcript");
        }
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
        if doc.layout.unknown > 0 && !doc.find && has_rows {
            let count = doc.layout.unknown;
            let label = format!("{count} Unknown");
            let room = start - r.left() - if compact_title { 114. } else { 154. };
            let needed = measure(ui, &label, strong(13.)) + 18.;
            let (glyph, title, w) = if room >= needed + 26. {
                (ic::USER_SWITCH, label, needed + 26.)
            } else if room >= needed {
                ("", label, needed)
            } else {
                let compact = count.to_string();
                let w = measure(ui, &compact, strong(13.)) + 42.;
                (ic::USER_SWITCH, compact, w)
            };
            start -= w + 6.;
            if button(
                ui,
                p,
                rect(start, y - 16., w, 32.),
                "fix-unknown",
                glyph,
                &title,
                Kind::Subtle,
            )
            .on_hover_text(format!(
                "Choose a speaker for all {count} lines marked Unknown in this transcript"
            ))
            .clicked()
            {
                doc.select_unknown();
                action = Some(Action::Unknown);
            }
        }
        if start - r.left() > 184. && has_rows {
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
        if has_rows && start - r.left() > 184. {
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
        // A search edit may have changed the filter since drawing the header.
        if doc.query != doc.layout.query {
            doc.sync_layout(ui, width);
        }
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
                        .layout(partial, regular(BODY), p.dim, text_width(width)),
                )
            };
            scroll.show_viewport(&mut list, |ui, view| {
                let base = ui.max_rect().min;
                let layout = &doc.layout;
                let total = layout.height + part.as_ref().map_or(0., |g| g.size().y + TURN + TAIL);
                ui.set_min_size(vec2(width, total.max(0.)));
                let clip = ui.clip_rect();
                for i in 0..=LANES {
                    let x = lane_x(base.x, Some(i)) + 2.;
                    line(
                        ui,
                        pos2(x, clip.top()),
                        pos2(x, clip.bottom()),
                        tint(p.line, 130),
                    );
                }
                let first = layout
                    .entries
                    .partition_point(|(_, y, h)| y + h < view.top());
                for (k, &(idx, offset, h)) in layout.entries.iter().enumerate().skip(first) {
                    if offset > view.bottom() {
                        break;
                    }
                    let s = &doc.rows[idx];
                    let turn = !continues(
                        &doc.rows,
                        k.checked_sub(1).map(|j| layout.entries[j].0),
                        idx,
                    );
                    let ends = layout
                        .entries
                        .get(k + 1)
                        .is_none_or(|e| !continues(&doc.rows, Some(idx), e.0));
                    let row = rect(base.x, base.y + offset, width, h);
                    let text_top = row.top() + if turn { TURN } else { CONTINUED };
                    let selected = doc.selected.contains(&idx);
                    let playing =
                        doc.position >= s.start && doc.position < s.end && doc.player.is_some();
                    let strip = Rect::from_min_max(
                        pos2(row.left() + 6., row.top() + if turn { 10. } else { 0. }),
                        pos2(row.right() - 4., row.bottom() - 1.),
                    );
                    let hover = ui.rect_contains_pointer(strip);
                    if selected || playing || hover {
                        ui.painter().rect_filled(
                            strip,
                            7,
                            if selected || playing {
                                tint(p.mint, 28)
                            } else {
                                p.surface
                            },
                        );
                    }
                    let track = layout.speaker_lane(&s.speaker);
                    let hue = p.voice(track);
                    let lane_left = lane_x(base.x, track);
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            pos2(lane_left, row.top() + if turn { 14. } else { -3. }),
                            pos2(
                                lane_left + 4.,
                                row.bottom() - if ends { TAIL - 2. } else { 0. },
                            ),
                        ),
                        2,
                        hue,
                    );
                    let x = base.x + GUTTER;
                    if hover || selected {
                        icon(
                            ui,
                            pos2(row.left() + 18., text_top + 11.5),
                            if selected {
                                ic::CHECK_SQUARE
                            } else {
                                ic::SQUARE
                            },
                            18.,
                            if selected { p.mint } else { p.muted },
                        );
                    }
                    let right = row.right() - 18.;
                    let jump = rect(right - 72., text_top, 78., 23.);
                    if turn {
                        let name = rect(x, row.top() + 11., row.right() - x - 16., 24.);
                        let who = hit(ui, name, ("who", idx));
                        let hovered = who.hovered() || who.has_focus();
                        let tag = if track.is_some() { hue } else { p.dim };
                        let pen = if unknown(&s.speaker) {
                            ic::USER_SWITCH
                        } else {
                            ic::PENCIL_SIMPLE
                        };
                        let w = measure(ui, &s.speaker.name, strong(13.5)).min(name.width() - 27.);
                        single(
                            ui,
                            rect(x, name.top(), w + 2., name.height()),
                            &s.speaker.name,
                            strong(13.5),
                            if hovered { p.mint } else { tag },
                        );
                        if hovered || unknown(&s.speaker) {
                            icon(
                                ui,
                                pos2(x + w + 14., name.center().y),
                                pen,
                                15.,
                                if hovered { p.mint } else { p.muted },
                            );
                        }
                        let reason = s
                            .speaker
                            .unassigned_reason
                            .filter(|_| unknown(&s.speaker))
                            .map(reason_text);
                        if let Some((short, _)) = reason {
                            let left = x + w + 34.;
                            if name.right() - left >= measure(ui, short, regular(12.5)) {
                                text(ui, pos2(left, name.center().y), short, regular(12.5), p.dim);
                            }
                        }
                        if who
                            .on_hover_ui(|ui| {
                                if let Some((_, explanation)) = reason {
                                    ui.label(explanation);
                                }
                                ui.label(if unknown(&s.speaker) {
                                    "Click to label this line."
                                } else {
                                    "Change the speaker for this line"
                                });
                            })
                            .clicked()
                        {
                            doc.selected.clear();
                            doc.selected.insert(idx);
                            doc.anchor = Some(idx);
                            action = Some(Action::Correct);
                        }
                    }
                    let clock_hit = hit(ui, jump, ("at", idx));
                    centered(
                        ui,
                        jump.center(),
                        timestamp(s.start),
                        mono(12.),
                        if clock_hit.hovered() || playing {
                            p.mint
                        } else {
                            p.muted
                        },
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
                    let galley =
                        ui.painter()
                            .layout(s.text.clone(), regular(BODY), p.fg, text_width(width));
                    ui.painter().galley(pos2(x, text_top), galley, p.fg);
                    let reach = jump.left() - row.left() - 10.;
                    let body = rect(row.left() + 6., text_top, reach, row.bottom() - text_top);
                    let resp = hit(ui, body, ("row", idx));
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
                }
                if let Some(g) = part {
                    let y = base.y + layout.height;
                    text(
                        ui,
                        pos2(base.x + GUTTER, y + 24.),
                        "Transcribing…",
                        strong(12.5),
                        p.muted,
                    );
                    ui.painter()
                        .galley(pos2(base.x + GUTTER, y + TURN), g, p.dim);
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
            Some(Action::Unknown) => {
                self.dialog = Some(Dialog::Correct(doc.sole_label().unwrap_or_default()));
            }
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
    fn consecutive_lines_of_one_speaker_form_a_turn() {
        let mut doc = Transcript::default();
        for (i, track) in [1, 1, 2, 1].into_iter().enumerate() {
            doc.rows.push(Segment {
                start: i as Ms * 2000,
                end: i as Ms * 2000 + 1700,
                text: "Second item.".into(),
                speaker: Speaker::temporary(track),
                ..Default::default()
            });
        }
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            doc.sync_layout(ui, 490.);
            let heights: Vec<_> = doc.layout.entries.iter().map(|e| e.2).collect();
            let named = heights[0];
            assert_eq!(heights[1], named - TURN + CONTINUED);
            assert_eq!(heights[2], named);
            assert_eq!(heights[3], named);
            // A filtered-out line still separates the two turns.
            doc.query = "person 1".into();
            doc.sync_layout(ui, 490.);
            let heights: Vec<_> = doc.layout.entries.iter().map(|e| e.2).collect();
            assert_eq!(heights, [named, named - TURN + CONTINUED, named]);
        });
    }
    #[test]
    fn separate_tracks_and_ambiguous_intervals_never_merge_by_color() {
        let mut a = Segment {
            speaker: Speaker::temporary(1),
            ..Default::default()
        };
        a.speaker.name = "Person".into();
        let mut rows = [a.clone(), a];
        rows[1].speaker.track = Some(1 + LANES as u64);
        let layout = Layout::default();
        assert_eq!(
            layout.speaker_lane(&rows[0].speaker),
            layout.speaker_lane(&rows[1].speaker)
        );
        assert!(!continues(&rows, Some(0), 1));
        rows[1].speaker.track = Some(1);
        assert!(continues(&rows, Some(0), 1));
        rows[1].start = 1300;
        assert!(!continues(&rows, Some(0), 1));
        rows[1].start = 0;
        rows[1].speaker.corrected = true;
        assert!(!continues(&rows, Some(0), 1));
        rows[1].speaker = Speaker::unknown();
        rows[0].speaker = Speaker::unknown();
        assert!(!continues(&rows, Some(0), 1));
    }

    #[test]
    fn manual_labels_use_free_colors_and_keep_them_across_search() {
        let mut doc = Transcript::default();
        for name in ["Narrator", "Reviewer", "Host", "Narrator"] {
            doc.rows.push(Segment {
                speaker: Speaker {
                    name: name.into(),
                    corrected: true,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        doc.rows.push(Segment {
            speaker: Speaker::temporary(1),
            ..Default::default()
        });
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let colors = |doc: &Transcript| {
                doc.rows
                    .iter()
                    .map(|r| doc.layout.speaker_lane(&r.speaker))
                    .collect::<Vec<_>>()
            };
            doc.sync_layout(ui, 490.);
            let all = colors(&doc);
            assert_eq!(all[0], all[3]);
            assert_eq!(all.iter().flatten().collect::<BTreeSet<_>>().len(), 4);
            doc.query = "host".into();
            doc.sync_layout(ui, 490.);
            assert_eq!(colors(&doc), all);
        });
    }

    #[test]
    fn a_single_existing_label_can_be_suggested_but_requires_confirmation() {
        let mut doc = Transcript::default();
        for speaker in [
            Speaker::unknown(),
            Speaker {
                name: "Host".into(),
                profile: Some(1),
                ..Default::default()
            },
            Speaker::unknown(),
        ] {
            doc.rows.push(Segment {
                speaker,
                ..Default::default()
            });
        }
        assert!(!doc.selected_unknown());
        let before = doc.rows.clone();
        doc.select_unknown();
        assert!(doc.selected_unknown());
        assert_eq!(doc.sole_label().as_deref(), Some("Host"));
        assert!(doc.rows == before);
        for other in [
            Speaker::temporary(8),
            Speaker {
                name: "Off-camera".into(),
                ..Default::default()
            },
            Speaker {
                name: "Host".into(),
                profile: Some(2),
                ..Default::default()
            },
            Speaker {
                name: "Guest".into(),
                corrected: true,
                ..Default::default()
            },
        ] {
            doc.rows[0].speaker = other;
            assert!(doc.sole_label().is_none());
            assert!(!doc.selected_unknown());
        }
        doc.rows[0].speaker = Speaker::unknown();
        doc.rows[1].speaker = Speaker::unknown();
        assert!(doc.sole_label().is_none());
    }

    #[test]
    fn a_correction_never_guesses_why_an_older_or_manual_label_was_unknown() {
        use UnassignedReason::*;
        let mut doc = Transcript::default();
        for speaker in [
            Speaker::unassigned(AudioOnly),
            Speaker::unassigned(AudioOnly),
            Speaker::unassigned(WeakActivity),
            Speaker::unknown(),
            Speaker::temporary(8),
        ] {
            doc.rows.push(Segment {
                speaker,
                ..Default::default()
            });
        }
        assert!(doc.selected_explanation().is_none());
        doc.selected = BTreeSet::from([0, 1]);
        assert_eq!(doc.selected_explanation(), Some(reason_text(AudioOnly).1));
        doc.selected.insert(2);
        assert_eq!(doc.selected_explanation(), Some(reason_text(Mixed).1));
        doc.selected.insert(3);
        assert!(doc.selected_explanation().is_none());
        doc.selected = BTreeSet::from([1, 4]);
        assert!(doc.selected_explanation().is_none());
    }

    #[test]
    fn batch_targets_only_unknown_lines_and_refreshes_after_changes() {
        let mut doc = Transcript::default();
        for speaker in [
            Speaker::temporary(4),
            Speaker::unknown(),
            Speaker {
                name: "Off-camera".into(),
                ..Default::default()
            },
            Speaker {
                name: "Host".into(),
                corrected: true,
                ..Default::default()
            },
            Speaker::unknown(),
            Speaker {
                profile: Some(2),
                ..Speaker::unknown()
            },
        ] {
            doc.rows.push(Segment {
                speaker,
                text: "sample".into(),
                ..Default::default()
            });
        }
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            doc.selected.insert(0);
            doc.sync_layout(ui, 380.);
            assert_eq!(doc.layout.unknown, 2);
            doc.select_unknown();
            assert_eq!(doc.selected, BTreeSet::from([1, 4]));
            doc.rows.push(Segment {
                speaker: Speaker::unknown(),
                ..Default::default()
            });
            doc.sync_layout(ui, 380.);
            assert_eq!(doc.layout.unknown, 3);
            // New words arriving while the confirmation is open stay out.
            assert_eq!(doc.selected, BTreeSet::from([1, 4]));
            for i in [1, 4] {
                doc.rows[i].speaker = Speaker::temporary(3);
            }
            doc.invalidate();
            doc.sync_layout(ui, 380.);
            assert_eq!(doc.layout.unknown, 1);
            doc.select_unknown();
            assert_eq!(doc.selected, BTreeSet::from([6]));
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
