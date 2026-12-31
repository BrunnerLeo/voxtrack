use super::*;
use anyhow::ensure;

pub(super) enum Dialog {
    Metrics,
    Privacy,
    Setup(Vec<String>),
    RemoveModel(String),
    ClearProfiles,
    Storage(PathBuf),
    SampleHelp(ProfileId),
    Rename(ProfileId, String),
    RemoveProfile(ProfileId),
    RemoveSession(i64),
    Export(Format),
    Edit(usize, String),
    Correct(String),
    Solo(String),
    Jump(String),
    Face {
        track: TrackId,
        since: Ms,
        name: String,
        target: Option<ProfileId>,
        consent: bool,
    },
}

fn title(ui: &mut Ui, p: Theme, glyph: &str, s: &str) {
    let r = section(ui, 36.);
    icon(ui, r.left_center() + vec2(11., 0.), glyph, 23., p.mint);
    text(ui, r.left_center() + vec2(35., 0.), s, strong(20.), p.fg);
}
fn body(ui: &mut Ui, p: Theme, s: &str) {
    ui.label(egui::RichText::new(s).font(regular(14.)).color(p.dim));
}
fn caption(ui: &mut Ui, p: Theme, s: &str) {
    ui.label(egui::RichText::new(s).font(strong(13.)).color(p.fg));
}
fn actions(ui: &mut Ui, p: Theme, close: &mut bool, label: &str, kind: Kind) -> bool {
    ui.add_space(7.);
    let r = section(ui, 39.);
    let w = measure(ui, label, strong(13.)) + 42.;
    if label != "Close"
        && button(
            ui,
            p,
            rect(r.right() - w - 103., r.top(), 92., 39.),
            "cancel",
            "",
            "Cancel",
            Kind::Plain,
        )
        .clicked()
    {
        *close = true;
    }
    button(
        ui,
        p,
        rect(r.right() - w, r.top(), w, 39.),
        "confirm",
        "",
        label,
        kind,
    )
    .clicked()
}
fn label_choices(
    profiles: &[Profile],
    rows: &[Segment],
    include_status: bool,
) -> Vec<(String, String)> {
    let mut list = vec![(String::new(), "Enter a new label".into())];
    let mut used = BTreeSet::new();
    if include_status {
        for name in ["Unknown", "Off-camera"] {
            list.push((name.into(), name.into()));
            used.insert(name);
        }
    }
    for label in profiles.iter().map(|pr| &pr.name).chain(
        rows.iter()
            .filter(|s| s.speaker.profile.is_some() || s.speaker.corrected)
            .map(|s| &s.speaker.name),
    ) {
        if used.insert(label.as_str()) && Engine::recording_label(label).is_ok() {
            list.push((label.clone(), label.clone()));
        }
    }
    list
}

fn label_field(ui: &mut Ui, p: Theme, value: &mut String, opts: &[(String, String)]) {
    let mut field = section(ui, 38.);
    let mut start_typing = false;
    if opts.len() > 1 {
        let picker = rect(field.right() - 112., field.top(), 112., field.height());
        field.set_right(picker.left() - 8.);
        start_typing =
            select_button(ui, p, picker, "speaker-list", "Choose", value, opts) && value.is_empty();
    }
    let input = edit(ui, p, field, "speaker-name", value, "Speaker label");
    if start_typing {
        input.request_focus();
    }
}

fn details(ui: &mut Ui, p: Theme, a: &str, b: &str) {
    let r = section(ui, 22.);
    single(
        ui,
        at(r, 0., 0., r.width() * 0.5, 22.),
        a,
        regular(13.),
        p.dim,
    );
    single(
        ui,
        at(r, r.width() * 0.5, 0., r.width() * 0.5, 22.),
        b,
        strong(13.),
        p.fg,
    );
}
fn parse_time(input: &str) -> Option<Ms> {
    let s = input
        .trim()
        .split(':')
        .map(|s| s.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let (hr, min, sec) = match *s.as_slice() {
        [h, m, s] if m < 60 && s < 60 => (h, m, s),
        [m, s] if s < 60 => (0, m, s),
        [s] => (0, 0, s),
        _ => return None,
    };
    hr.checked_mul(3600)?
        .checked_add(min.checked_mul(60)?)?
        .checked_add(sec)?
        .checked_mul(1000)
}
fn setting(enabled: bool) -> Kind {
    if enabled {
        Kind::Primary
    } else {
        Kind::Disabled
    }
}

impl Desktop {
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let Some(mut item) = self.dialog.take() else {
            return;
        };
        let p = self.theme;
        let mut close = false;
        let output = egui::Modal::new(Id::unique(("dialog", std::mem::discriminant(&item))))
            .frame(
                egui::Frame::new()
                    .fill(p.panel)
                    .corner_radius(16)
                    .stroke(Stroke::new(1., p.line))
                    .inner_margin(24),
            )
            .backdrop_color(egui::Color32::from_black_alpha(162))
            .show(ctx, |ui| {
                ui.set_width(444.);
                self.dialog_content(ui, &mut item, &mut close)
            });
        if let Err(e) = &output.inner {
            self.error(e);
            close = true;
        }
        if !close && !output.should_close() {
            self.dialog = Some(item);
        }
    }
    fn metrics(&self, ui: &mut Ui) {
        let p = self.theme;
        let m = &self.monitor.metrics;
        let name = |s: &String| {
            if s.is_empty() {
                "—".to_owned()
            } else {
                s.clone()
            }
        };
        let first =
            |ms: Option<Ms>| ms.map_or("—".to_owned(), |v| format!("{:.2} s", v as f32 / 1000.));
        ui.spacing_mut().item_spacing.y = 3.;
        details(
            ui,
            p,
            "Desktop · system CPU",
            &format!("{:.0} fps   ·   {:.0}%", self.fps.2, m.cpu),
        );
        details(ui, p, "Speech backend", &name(&m.engine));
        details(
            ui,
            p,
            "Detection · recognition",
            &format!("{}   ·   {}", name(&m.detector), name(&m.encoder)),
        );
        if m.face_checks > 0 {
            details(
                ui,
                p,
                "Name checks · quick / total",
                &format!("{}   /   {}", m.fast_face_checks, m.face_checks),
            );
            if m.exposure_matches > 0 || m.motion_matches > 0 {
                details(
                    ui,
                    p,
                    "Matches kept · light / motion",
                    &format!("{}   /   {}", m.exposure_matches, m.motion_matches),
                );
            }
        }
        let a = m.attribution;
        let solo = a.manual > 0 || self.run.as_ref().and_then(Engine::single_speaker).is_some();
        if solo {
            details(
                ui,
                p,
                "One speaker",
                &format!("{} labeled by you", a.manual),
            );
        } else {
            details(ui, p, "Active speaker", &name(&m.speaker));
            if m.leveled_asd_windows > 0 {
                details(
                    ui,
                    p,
                    "Quiet voice adjustment",
                    &format!("{} of {} face checks", m.leveled_asd_windows, m.asd_windows),
                );
            }
            if a.total() > 0 {
                details(
                    ui,
                    p,
                    "Words · visible / off / unknown",
                    &format!("{}   ·   {}   ·   {}", a.visible, a.off_camera, a.unknown()),
                );
                if a.unknown() > 0 {
                    details(
                        ui,
                        p,
                        "Missing · competing · weak",
                        &format!("{}   ·   {}   ·   {}", a.missing, a.competing, a.weak),
                    );
                }
                if a.contextual > 0 {
                    details(
                        ui,
                        p,
                        "Nearby speech evidence",
                        &format!("{} of {} visible words", a.contextual, a.visible),
                    );
                }
            }
        }
        if m.speech_adapter.is_some() && m.speech_adapter == m.vision_adapter {
            details(
                ui,
                p,
                "Speech · detection GPU",
                m.speech_adapter.as_deref().unwrap_or_default(),
            );
        } else {
            if let Some(adapter) = &m.speech_adapter {
                details(ui, p, "Speech GPU", adapter);
            }
            if let Some(adapter) = &m.vision_adapter {
                details(ui, p, "Detection GPU", adapter);
            }
        }
        details(
            ui,
            p,
            "Preview · tracking",
            &format!("{:.1} fps   ·   {:.1} fps", m.camera_fps, m.tracking_fps),
        );
        details(
            ui,
            p,
            "Audio age · peak",
            &format!("{} ms   ·   {} ms", m.audio_ms, m.max_audio_ms),
        );
        details(
            ui,
            p,
            "First partial · first final",
            &format!(
                "{}   ·   {}",
                first(m.first_partial_ms),
                first(m.first_final_ms)
            ),
        );
        details(
            ui,
            p,
            "Saved word lag · p50 / p95",
            &format!(
                "{}   ·   {}",
                first(m.word_lag_p50_ms),
                first(m.word_lag_p95_ms)
            ),
        );
        details(
            ui,
            p,
            "Window lag · real-time factor",
            &format!("{} ms   ·   {:.2}×", m.transcript_ms, m.rtf),
        );
        details(
            ui,
            p,
            "Detection · active speaker",
            &format!("{:.1} ms   ·   {:.1} ms", m.detector_ms, m.speaker_ms),
        );
        details(
            ui,
            p,
            "Queue · peak · merged",
            &format!(
                "{}   ·   {}   ·   {}",
                m.depth, m.peak_depth, m.merged_windows
            ),
        );
        details(
            ui,
            p,
            "Dropped audio · video · speech",
            &format!(
                "{}   ·   {}   ·   {}",
                m.dropped_audio, m.dropped_video, m.dropped_windows
            ),
        );
        ui.add_space(9.);
        body(
            ui,
            p,
            if m.dropped_windows > 0 {
                "Speech was lost when the queue filled. Review the saved lines for gaps. Select a smaller model for the next recording."
            } else if m.depth >= 2 || m.peak_depth >= 3 || m.merged_windows > 0 || m.rtf >= 1. {
                "The decoder has fallen behind. Stop normally to save queued speech. For the next session, try Base or Tiny and lower vision frequency."
            } else if m.dropped_audio > 0 {
                "The audio device reported missing data or a timing problem. Check the recording for gaps and review the microphone connection."
            } else {
                "Word lag measures time from speech to autosave. A real-time factor over 1 means decoding took longer than the audio."
            },
        );
    }
    fn dialog_content(&mut self, ui: &mut Ui, item: &mut Dialog, close: &mut bool) -> Result<()> {
        use Dialog::*;
        let p = self.theme;
        let ctx = ui.ctx().clone();
        match item {
            Metrics => {
                title(ui, p, ic::CHART_BAR, "Performance");
                egui::ScrollArea::vertical()
                    .id_salt("metrics-scroll")
                    .auto_shrink([false, true])
                    .max_height((ctx.content_rect().height() - 170.).max(200.))
                    .show(ui, |ui| self.metrics(ui));
                *close = actions(ui, p, close, "Close", Kind::Subtle);
            }
            Privacy => {
                title(ui, p, ic::SHIELD_CHECK, "Your data on this device");
                caption(ui, p, "Microphone and camera");
                body(
                    ui,
                    p,
                    "Preview opens the camera. Start recording opens the microphone and the selected camera. Video stays in memory. Keeping microphone audio creates an unencrypted WAV file.",
                );
                caption(ui, p, "Transcripts and participants");
                body(
                    ui,
                    p,
                    "Final text and consented face embeddings are protected in local databases. Each saved transcript keeps its speaker labels after a participant is removed. Exports are readable files.",
                );
                caption(ui, p, "Network");
                body(
                    ui,
                    p,
                    "Model downloads contact their publishers. Audio, video, names and transcripts stay local. Keep your data folder outside cloud sync.",
                );
                *close = actions(ui, p, close, "Close", Kind::Subtle);
            }
            Setup(ids) => {
                title(ui, p, ic::DOWNLOAD_SIMPLE, "Set up selected models");
                body(
                    ui,
                    p,
                    "VoxTrack will verify each file and save it in your models folder. Only the files shown here will be installed.",
                );
                let mut total = 0;
                for id in ids.iter() {
                    let e = catalog::entry(id)?;
                    let amount = if e.url.is_none() {
                        "Bundled".into()
                    } else {
                        total += e.bytes;
                        format!("{:.1} MB", e.bytes as f32 / 1e6)
                    };
                    details(ui, p, &e.title, &format!("{}   ·   {amount}", e.license));
                }
                body(
                    ui,
                    p,
                    &format!(
                        "Download size {:.1} MB. This selection can run offline once installed.",
                        total as f32 / 1e6
                    ),
                );
                let r = section(ui, 40.);
                if button(
                    ui,
                    p,
                    at(r, 0., 1., 154., 38.),
                    "folder-import",
                    ic::FOLDER_OPEN,
                    "Import folder",
                    Kind::Subtle,
                )
                .on_hover_text(
                    "Install these models from one local folder without accessing the network",
                )
                .clicked()
                    && let Some(dir) = rfd::FileDialog::new()
                        .set_title("Choose a folder with the selected model files")
                        .pick_folder()
                {
                    self.install(&ctx, ids.clone(), Some(dir));
                    *close = true;
                }
                if button(
                    ui,
                    p,
                    at(r, 169., 1., 88., 38.),
                    "cancel",
                    "",
                    "Cancel",
                    Kind::Plain,
                )
                .clicked()
                {
                    *close = true;
                }
                let confirm = if total > 0 {
                    "Download models"
                } else {
                    "Install bundled file"
                };
                if button(
                    ui,
                    p,
                    at(r, 268., 1., 176., 38.),
                    "confirm",
                    "",
                    confirm,
                    Kind::Primary,
                )
                .clicked()
                {
                    self.install(&ctx, ids.clone(), None);
                    *close = true;
                }
            }
            RemoveModel(id) => {
                title(ui, p, ic::TRASH, "Remove model");
                body(
                    ui,
                    p,
                    &format!(
                        "Remove {} from local storage? You can import or install it again later. Your transcripts will stay here.",
                        catalog::entry(id)?.title
                    ),
                );
                if actions(ui, p, close, "Remove model", Kind::Danger) {
                    ensure!(
                        self.run.is_none() && self.transfer.is_none(),
                        "Finish the current operation first"
                    );
                    self.cache.clear();
                    self.cfg.library().remove(id)?;
                    self.refresh_models();
                    *close = true;
                }
            }
            ClearProfiles | RemoveProfile(_) => {
                let id = if let RemoveProfile(id) = item {
                    Some(*id)
                } else {
                    None
                };
                let question = match id {
                    Some(id) => format!(
                        "Delete {} and all their face embeddings?",
                        self.profile(id)?.name
                    ),
                    None => {
                        "Permanently remove every saved participant and all face embeddings?".into()
                    }
                };
                title(
                    ui,
                    p,
                    ic::TRASH,
                    if id.is_some() {
                        "Delete participant"
                    } else {
                        "Delete all participants"
                    },
                );
                body(ui, p, &question);
                body(
                    ui,
                    p,
                    "You cannot undo this. Speaker labels already saved in transcripts will stay unchanged.",
                );
                if actions(ui, p, close, "Delete permanently", Kind::Danger) {
                    if let Some(run) = &self.run {
                        run.cancel_enrollment();
                    }
                    let store = identity_store::Store::open(&self.cfg.storage)?;
                    if let Some(id) = id {
                        store.remove(id)?;
                    } else {
                        store.clear()?;
                    }
                    self.sample_target = None;
                    self.refresh_profiles()?;
                    *close = true;
                }
            }
            Storage(folder) => {
                title(ui, p, ic::FOLDER_OPEN, "Change storage folder");
                body(
                    ui,
                    p,
                    "VoxTrack will open models, participants and sessions here. Your current files will remain in their original folder.",
                );
                caption(ui, p, &folder.display().to_string());
                body(ui, p, "Choose a private local folder outside cloud sync.");
                if actions(ui, p, close, "Use folder", Kind::Primary) {
                    self.switch_storage(folder)?;
                    *close = true;
                }
            }
            SampleHelp(id) => {
                title(ui, p, ic::USER_FOCUS, "Add enrollment samples");
                body(
                    ui,
                    p,
                    &format!(
                        "Select {} in the camera preview. Confirm consent on the next screen to add four local samples.",
                        self.profile(*id)?.name
                    ),
                );
                if actions(ui, p, close, "Go to camera", Kind::Primary) {
                    if !self.installed("sface") || !self.installed("yunet") {
                        self.set_page(Page::Models);
                        self.notify("Install YuNet and SFace first.");
                    } else {
                        ensure!(
                            self.run.is_none() || self.monitor.camera_ok,
                            "Finish the current session or reconnect the camera first"
                        );
                        self.sample_target = Some(*id);
                        self.set_page(Page::Studio);
                        if self.run.is_none() {
                            self.cfg.use_camera = true;
                            self.dirty();
                            self.start(false);
                        }
                    }
                    *close = true;
                }
            }
            Rename(id, name) => {
                title(ui, p, ic::PENCIL_SIMPLE, "Rename participant");
                let r = section(ui, 39.);
                edit(ui, p, r, "rename", name, "Participant name");
                body(
                    ui,
                    p,
                    "New matches will use this name. To change previous lines, select them in the transcript and choose Speaker.",
                );
                if actions(
                    ui,
                    p,
                    close,
                    "Save name",
                    setting(identity_store::valid_name(name).is_ok()),
                ) {
                    self.edit_profile(*id, name, self.profile(*id)?.enabled)?;
                    *close = true;
                }
            }
            RemoveSession(id) => {
                title(ui, p, ic::TRASH, "Delete session");
                body(
                    ui,
                    p,
                    "Permanently remove this transcript and its local audio recording, if any? Exported copies stay in place.",
                );
                if actions(ui, p, close, "Delete session", Kind::Danger) {
                    ensure!(
                        !self.recording() || self.monitor.session != Some(*id),
                        "Stop recording first"
                    );
                    for doc in [&mut self.review, &mut self.transcript] {
                        if doc.session.as_ref().is_some_and(|s| s.id == *id) {
                            doc.stop_playback();
                        }
                    }
                    session_store::Store::open(&self.cfg.storage)?.remove(*id)?;
                    for doc in [&mut self.review, &mut self.transcript] {
                        if doc.session.as_ref().is_some_and(|s| s.id == *id) {
                            *doc = Transcript::default();
                        }
                    }
                    self.refresh_history()?;
                    *close = true;
                }
            }
            Export(fmt) => {
                title(ui, p, ic::EXPORT, "Export transcript");
                body(
                    ui,
                    p,
                    "All finalized lines will include their timestamps and speaker labels. JSON also preserves available word timings.",
                );
                let opts: Vec<_> = Format::ALL
                    .iter()
                    .map(|f| (*f, format!("{}  (.{})", f.name(), f.extension())))
                    .collect();
                let r = section(ui, 39.);
                select(ui, p, r, "format", "", fmt, &opts);
                body(ui, p, "The exported file is unencrypted.");
                if actions(ui, p, close, "Choose location", Kind::Primary) {
                    self.export(&ctx, *fmt);
                    *close = true;
                }
            }
            Edit(index, value) => {
                title(ui, p, ic::PENCIL_SIMPLE, "Edit transcript line");
                let r = section(ui, 120.);
                let mut region = child(ui, r, "edit-text");
                egui::ScrollArea::vertical().show(&mut region, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(value)
                            .desired_rows(5)
                            .desired_width(f32::INFINITY)
                            .font(regular(15.)),
                    );
                });
                body(
                    ui,
                    p,
                    "Editing keeps the line’s time range and clears word timings for the changed text.",
                );
                if actions(ui, p, close, "Save text", setting(!value.trim().is_empty())) {
                    let mut row = self
                        .current()
                        .rows
                        .get(*index)
                        .context("Line unavailable")?
                        .clone();
                    if row.text != value.trim() {
                        row.text = value.trim().to_owned();
                        row.words.clear();
                        self.apply_edits(vec![(*index, row)])?;
                    }
                    *close = true;
                }
            }
            Solo(value) => {
                title(ui, p, ic::USER_FOCUS, "One speaker");
                body(
                    ui,
                    p,
                    "Every word in the next recording will use this name, even if someone else speaks. The name clears after one recording.",
                );
                ui.add_space(6.);
                let opts = label_choices(&self.profiles, &[], false);
                label_field(ui, p, value, &opts);
                let label = Engine::recording_label(value);
                if let Err(e) = &label
                    && !value.is_empty()
                {
                    body(ui, p, &e.to_string());
                } else {
                    body(
                        ui,
                        p,
                        "This edits the transcript only. Camera and face recognition settings stay as selected.",
                    );
                }
                if self.next_speaker.is_some() {
                    let r = section(ui, 36.);
                    if button(
                        ui,
                        p,
                        r,
                        "auto-speaker",
                        ic::USERS,
                        "Return to automatic speakers",
                        Kind::Subtle,
                    )
                    .clicked()
                    {
                        self.next_speaker = None;
                        *close = true;
                    }
                }
                if actions(
                    ui,
                    p,
                    close,
                    "Use for next recording",
                    setting(label.is_ok() && !self.inputs_locked()),
                ) {
                    self.next_speaker = Some(label?);
                    *close = true;
                }
            }
            Correct(value) => {
                title(ui, p, ic::USER_SWITCH, "Change speaker");
                let doc = self.current();
                let count = doc.selected.len();
                if doc.selected_unknown() {
                    let noun = if count == 1 { "line" } else { "lines" };
                    body(
                        ui,
                        p,
                        &format!(
                            "{count} {noun} marked Unknown. Confirm that the label fits the entire selection."
                        ),
                    );
                    if let Some(explanation) = doc.selected_explanation() {
                        body(ui, p, explanation);
                    }
                } else {
                    body(
                        ui,
                        p,
                        &format!(
                            "Apply one label to {count} selected {}. This only changes your transcript.",
                            if count == 1 { "line" } else { "lines" }
                        ),
                    );
                }
                let rows = if self.page == Page::Review {
                    &self.review.rows
                } else {
                    &self.transcript.rows
                };
                let opts = label_choices(&self.profiles, rows, true);
                label_field(ui, p, value, &opts);
                if actions(
                    ui,
                    p,
                    close,
                    "Apply to selection",
                    setting(identity_store::valid_name(value).is_ok() && count > 0),
                ) {
                    let name = identity_store::valid_name(value)?;
                    let mut matching = self.profiles.iter().filter(|pr| pr.name == name);
                    let profile = matching.next().map(|pr| pr.id).filter(|_| {
                        matching.next().is_none() && !matches!(&name[..], "Unknown" | "Off-camera")
                    });
                    let doc = self.current();
                    let edits = doc
                        .selected
                        .iter()
                        .map(|&index| {
                            let mut row = doc.rows[index].clone();
                            row.speaker = Speaker {
                                name: name.clone(),
                                profile,
                                corrected: true,
                                confidence: 1.,
                                track: None,
                                unassigned_reason: None,
                            };
                            (index, row)
                        })
                        .collect();
                    self.apply_edits(edits)?;
                    self.current().clear_selection();
                    *close = true;
                }
            }
            Jump(value) => {
                title(ui, p, ic::CLOCK, "Go to timestamp");
                let r = section(ui, 39.);
                edit(ui, p, r, "time", value, "hh:mm:ss, mm:ss or seconds");
                body(
                    ui,
                    p,
                    "Jump to the line at or immediately before this time.",
                );
                let at = parse_time(value);
                if actions(ui, p, close, "Go to line", setting(at.is_some())) {
                    let root = self.cfg.storage.clone();
                    let doc = self.current();
                    doc.jump_to_time(at.context("Enter a time")?, &root, doc.playing())?;
                    *close = true;
                }
            }
            Face {
                track,
                since,
                name,
                target,
                consent,
            } => {
                let visible = self.monitor.selectable(*track, *since) && self.run.is_some();
                if let Some(face) = self
                    .monitor
                    .faces
                    .iter()
                    .find(|f| f.track == *track && f.since == *since)
                    && let Some(camera) = &self.camera
                {
                    let r = section(ui, 64.);
                    let size = camera.resolution_vec2();
                    let b = face.rect;
                    let side = (b.w.max(b.h) * 1.3).min(size.x.min(size.y));
                    let x = (b.x + (b.w - side) / 2.).clamp(0., size.x - side);
                    let y = (b.y + (b.h - side) / 2.).clamp(0., size.y - side);
                    let region = rect(x / size.x, y / size.y, side / size.x, side / size.y);
                    egui::Image::from_texture((camera.id(), vec2(60., 60.)))
                        .uv(region)
                        .corner_radius(10)
                        .paint_at(ui, at(r, 0., 2., 60., 60.));
                    single(
                        ui,
                        at(r, 75., 5., r.width() - 75., 29.),
                        &face.name,
                        strong(19.),
                        p.fg,
                    );
                    text(
                        ui,
                        r.left_top() + vec2(75., 46.),
                        format!("Selected face  ·  Track {track}"),
                        regular(13.),
                        p.dim,
                    );
                } else {
                    title(ui, p, ic::USER_FOCUS, "Selected face");
                }
                if !visible {
                    body(
                        ui,
                        p,
                        "Face lost or unclear. Close this panel and select it again.",
                    );
                }
                let mut opts = vec![(None, "New participant".to_owned())];
                opts.extend(
                    self.profiles
                        .iter()
                        .map(|pr| (Some(pr.id), format!("{}   ·   #{}", pr.name, pr.id))),
                );
                if opts.len() > 1 {
                    let r = section(ui, 38.);
                    if select(ui, p, r, "enroll-target", "", target, &opts) {
                        name.clear();
                        *consent = false;
                    }
                }
                if let Some(id) = target {
                    *name = self.profile(*id)?.name.clone();
                } else {
                    let r = section(ui, 38.);
                    if edit(ui, p, r, "new-name", name, "Participant name").changed() {
                        *consent = false;
                    }
                }
                let r = section(ui, 36.);
                let can_name = visible
                    && identity_store::valid_name(name).is_ok()
                    && target.is_none_or(|id| self.profile(id).is_ok_and(|pr| pr.enabled));
                if button(ui,p,at(r,0.,0.,242.,36.),"assign",ic::USER_SWITCH,"Use name for this track",if can_name{Kind::Subtle}else{Kind::Disabled})
                    .on_hover_text("Use this name on future lines in the current track. No face embeddings are saved.").clicked(){
                    let assignment=target.map_or_else(||engine::Assignment::Temporary(name.clone()),engine::Assignment::Participant);
                    self.run.as_ref().context("Camera closed")?.correct_face(*track,*since,assignment)?;
                    *close=true;
                }
                if button(
                    ui,
                    p,
                    at(r, 253., 0., 191., 36.),
                    "forget",
                    ic::USER_MINUS,
                    "Keep unnamed",
                    if visible { Kind::Plain } else { Kind::Disabled },
                )
                .clicked()
                {
                    self.run.as_ref().context("Camera closed")?.correct_face(
                        *track,
                        *since,
                        engine::Assignment::Unnamed,
                    )?;
                    *close = true;
                }
                let installed = self.installed("sface") && self.monitor.metrics.encoder != "Off";
                if installed {
                    caption(
                        ui,
                        p,
                        if target.is_some() {
                            "Add four samples to this participant"
                        } else {
                            "Enroll for future sessions"
                        },
                    );
                    body(
                        ui,
                        p,
                        "Store four face embeddings locally. No photos are saved. Turn on recognition in Participants to use saved names.",
                    );
                    let _choice =
                        ui.checkbox(consent, "The participant agrees to local face enrollment.");
                    #[cfg(feature = "qa")]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(Id::unique(("qa-rect", "enrollment-consent")), _choice.rect)
                    });
                } else {
                    body(ui, p, "Install SFace in Models to enable enrollment.");
                }
                let enabled =
                    visible && installed && *consent && identity_store::valid_name(name).is_ok();
                if actions(ui, p, close, "Collect four samples", setting(enabled)) {
                    self.run
                        .as_ref()
                        .context("Camera closed")?
                        .enroll(*track, *since, *target, name, *consent)?;
                    *close = true;
                }
            }
        }
        Ok(())
    }
    pub(super) fn open_face(&mut self, track: TrackId) {
        let initial = self.sample_target.take().or_else(|| {
            self.monitor
                .faces
                .iter()
                .find(|f| f.track == track)
                .and_then(|f| f.profile)
        });
        let Some(since) = self
            .monitor
            .faces
            .iter()
            .find(|f| f.track == track)
            .map(|f| f.since)
        else {
            return;
        };
        self.dialog = Some(Dialog::Face {
            track,
            since,
            name: String::new(),
            target: initial,
            consent: false,
        });
    }
    fn profile(&self, id: ProfileId) -> Result<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .context("Participant unavailable")
    }
    pub(super) fn edit_profile(&mut self, id: ProfileId, name: &str, enabled: bool) -> Result<()> {
        identity_store::Store::open(&self.cfg.storage)?.edit(id, name, enabled)?;
        self.refresh_profiles()
    }
    pub(super) fn apply_edits(&mut self, edits: Vec<(usize, Segment)>) -> Result<()> {
        let id = self
            .current()
            .session
            .as_ref()
            .context("Session unavailable")?
            .id;
        session_store::Store::open(&self.cfg.storage)?.update(id, &edits)?;
        for doc in [&mut self.transcript, &mut self.review] {
            if doc.session.as_ref().is_some_and(|s| s.id == id) {
                for (idx, row) in &edits {
                    if let Some(old) = doc.rows.get_mut(*idx) {
                        old.clone_from(row);
                    }
                }
                doc.invalidate();
            }
        }
        self.notify("Changes saved");
        Ok(())
    }
    fn switch_storage(&mut self, root: &Path) -> Result<()> {
        ensure!(
            self.run.is_none() && self.transfer.is_none(),
            "Finish the current operation first"
        );
        let mut next = self.cfg.clone();
        next.storage = root.to_owned();
        next.validate()?;
        let lease = storage::acquire(root)?;
        let profiles = identity_store::Store::open(root)?.list()?;
        let sessions = session_store::Store::open(root)?;
        let history = sessions.history()?;
        next.save(&self.cfg_path)?;
        self.history_request = self.history_request.wrapping_add(1);
        self.storage_lock = Some(lease);
        self.storage_error = None;
        self.cfg = next;
        self.next_speaker = None;
        self.config_dirty = None;
        self.save_failed = false;
        self.cache.clear();
        self.sample_target = None;
        self.transcript = Transcript::default();
        self.review = Transcript::default();
        self.history = history;
        self.profiles = profiles;
        self.monitor = Monitor::default();
        self.refresh_models();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamps_and_overflow() {
        assert_eq!(parse_time("1:01:02"), Some(3662000));
        assert_eq!(parse_time(" 60:05 "), Some(3605000));
        assert_eq!(parse_time("1:90"), None);
        assert_eq!(parse_time("3:2:1:0"), None);
        assert_eq!(parse_time("18446744073709551615"), None);
    }
}
