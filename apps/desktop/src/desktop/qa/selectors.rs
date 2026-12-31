//! Native input checks for popup selection. No device scan or live capture.
use super::*;

fn check_choices(saved: &Settings) -> Result<()> {
    ensure!(
        saved.mic == "fixture-mic"
            && saved.camera.id == "fixture-camera"
            && saved.use_camera
            && saved.model == "base"
            && saved.language == Language::English
            && saved.quality == Quality::Fast,
        "Settings did not persist"
    );
    Ok(())
}

fn check_preferences(saved: &Settings) -> Result<()> {
    check_choices(saved)?;
    ensure!(
        (saved.camera.width, saved.camera.height, saved.camera.fps) == (1920, 1080, 24),
        "Video mode did not persist"
    );
    ensure!(
        saved.detection_hz == 15
            && saved.speaker_hz == 4
            && saved.retention_days == 7
            && !saved.keep_audio,
        "Recognition or retention preferences did not persist"
    );
    if cfg!(feature = "vulkan") && !crate::startup::cpu_safe() {
        ensure!(saved.speech == Backend::Cpu);
    }
    if cfg!(windows) && !crate::startup::cpu_safe() {
        ensure!(saved.vision == Backend::Cpu);
    }
    Ok(())
}

impl Desktop {
    pub(super) fn exercise_selectors(&mut self, ctx: &Context, q: &mut Review) -> Result<()> {
        macro_rules! snapshot {
            ($label:expr) => {
                if !q.captured {
                    q.captured = true;
                    q.capture(ctx, $label);
                    return Ok(());
                }
            };
        }
        let pick = |q: &mut Review, name: &str, choice: usize| -> Result<()> {
            ensure!(
                egui::Popup::is_any_open(ctx),
                "Menu for {name} did not stay open"
            );
            q.click(ctx, ("option", name, choice))
        };
        let shortcut = |q: &mut Review, key: egui::Key| {
            let modifiers = egui::Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            };
            q.events.push_back(egui::Event::ModifiersChanged(modifiers));
            for pressed in [true, false] {
                q.events.push_back(egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers,
                });
            }
            q.events
                .push_back(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        };
        match q.index {
            0 => {
                ensure!(self.run.is_none() && self.storage_error.is_none());
                self.devices.cameras = vec![video_capture::Camera {
                    id: "fixture-camera".into(),
                    name: "USB camera · Wide angle".into(),
                }];
                self.devices.mics = vec![audio_capture::Microphone {
                    id: "fixture-mic".into(),
                    name: "External microphone (USB audio interface)".into(),
                }];
                ensure!(self.storage_lock.is_some());
                if q.reopen {
                    check_preferences(&self.cfg)?;
                    q.capture(ctx, "reopened");
                    q.index = 99;
                    return Ok(());
                }
                q.click(ctx, "language")?;
            }
            1 => {
                snapshot!("language-menu");
                pick(q, "language", 1)?;
            }
            2 => {
                ensure!(
                    self.cfg.language == Language::German,
                    "Studio language unchanged"
                );
                q.click(ctx, "camera-pick")?;
            }
            3 => {
                snapshot!("camera-menu");
                pick(q, "camera-pick", 1)?;
            }
            4 => {
                ensure!(
                    self.cfg.camera.id == "fixture-camera",
                    "Studio camera unchanged"
                );
                q.click(ctx, "input-device")?;
            }
            5 => {
                snapshot!("input-menu");
                // Exercise a real press and release with modest trackpad drift.
                pick(q, "input-device", 1)?;
                if let Some(egui::Event::PointerButton { pos, .. }) = q.events.back_mut() {
                    *pos += vec2(12., 2.);
                    let end = *pos;
                    q.events
                        .insert(q.events.len() - 1, egui::Event::PointerMoved(end));
                } else {
                    anyhow::bail!("Expected pointer release")
                }
            }
            6 => {
                ensure!(self.cfg.mic == "fixture-mic", "Studio microphone unchanged");
                q.click(ctx, "settings")?;
            }
            7 => {
                ensure!(self.page == Page::Settings);
                // Deliver a late result while a different model is being selected.
                self.transfer = Some(Transfer {
                    activate: true,
                    progress: Default::default(),
                    cancel: Default::default(),
                });
                q.click(ctx, "model")?;
            }
            8 => {
                snapshot!("settings-model-menu");
                let base = CATALOG
                    .iter()
                    .filter(|e| e.role == "Speech")
                    .position(|e| e.id == "base")
                    .context("Missing Base entry")?;
                pick(q, "model", base)?;
            }
            9 => {
                ensure!(self.cfg.model == "base", "Model unchanged");
                self.tx
                    .try_send(Message::Installed(Ok(vec!["tiny".into()])))?;
                q.click(ctx, "language-setting")?;
            }
            10 => {
                ensure!(
                    self.cfg.model == "base" && self.transfer.is_none(),
                    "Background completion replaced the model"
                );
                self.toast = None;
                pick(q, "language-setting", 2)?;
            }
            11 => {
                ensure!(
                    self.cfg.language == Language::English,
                    "Settings language unchanged"
                );
                q.click(ctx, "mode")?;
            }
            12 => pick(q, "mode", 0)?,
            13 => {
                ensure!(self.cfg.quality == Quality::Fast, "Mode unchanged");
                q.click(ctx, "Studio")?;
            }
            14 => {
                ensure!(self.page == Page::Studio);
                snapshot!("choices");
                check_choices(&Settings::load(&self.cfg_path)?)?;
                self.dialog = Some(Dialog::Export(Format::Text));
            }
            15 => q.click(ctx, "format")?,
            16 => {
                snapshot!("format-menu");
                pick(q, "format", 4)?;
            }
            17 => {
                ensure!(
                    matches!(self.dialog, Some(Dialog::Export(Format::Srt))),
                    "Export format unchanged"
                );
                q.click(ctx, "cancel")?;
            }
            18 => {
                ensure!(self.dialog.is_none() && self.run.is_none() && self.history.is_empty());
                q.click(ctx, "camera-pick")?;
            }
            19 => pick(q, "camera-pick", 2)?,
            20 => {
                ensure!(
                    !self.cfg.use_camera && self.cfg.camera.id == "fixture-camera",
                    "Audio only lost the camera choice"
                );
                q.click(ctx, "camera-pick")?;
            }
            21 => pick(q, "camera-pick", 1)?,
            22 => {
                ensure!(self.cfg.use_camera && self.cfg.camera.id == "fixture-camera");
                q.click(ctx, "studio-model")?;
            }
            23 => {
                let idx = CATALOG
                    .iter()
                    .filter(|e| e.role == "Speech")
                    .position(|e| e.id == "small")
                    .context("Missing Small")?;
                pick(q, "studio-model", idx)?;
            }
            24 => {
                ensure!(self.cfg.model == "small");
                q.click(ctx, "studio-model")?;
            }
            25 => {
                let idx = CATALOG
                    .iter()
                    .filter(|e| e.role == "Speech")
                    .position(|e| e.id == "base")
                    .context("Missing Base")?;
                pick(q, "studio-model", idx)?;
            }
            26 => {
                ensure!(self.cfg.model == "base");
                // Refuse the next write with a regular file as the parent path.
                let saved_path = self.cfg_path.clone();
                self.cfg_path = saved_path.join("forbidden");
                self.dirty();
                self.persist();
                self.cfg_path = saved_path;
                ensure!(self.save_failed && self.config_dirty.is_some());
            }
            27 => q.click(ctx, "retry-settings")?,
            28 => {
                ensure!(!self.save_failed && self.config_dirty.is_none());
                check_choices(&Settings::load(&self.cfg_path)?)?;
                self.toast = None;
                q.click(ctx, "configure-inputs")?;
            }
            29 => {
                self.toast = None;
                ensure!(self.settings_tab == SettingsTab::Devices);
                snapshot!("devices");
                q.click(ctx, "pref-mic")?;
            }
            30 => pick(q, "pref-mic", 0)?,
            31 => {
                ensure!(self.cfg.mic.is_empty());
                q.click(ctx, "pref-mic")?;
            }
            32 => pick(q, "pref-mic", 1)?,
            33 => {
                ensure!(self.cfg.mic == "fixture-mic");
                q.click(ctx, "pref-video")?;
            }
            34 => pick(q, "pref-video", 0)?,
            35 => {
                ensure!(self.cfg.camera.id.is_empty());
                q.click(ctx, "pref-video")?;
            }
            36 => pick(q, "pref-video", 1)?,
            37 => {
                ensure!(self.cfg.camera.id == "fixture-camera");
                q.click(ctx, "size")?;
            }
            38 => pick(q, "size", 2)?,
            39 => {
                ensure!((self.cfg.camera.width, self.cfg.camera.height) == (1920, 1080));
                q.click(ctx, "rate")?;
            }
            40 => pick(q, "rate", 1)?,
            41 => {
                ensure!(self.cfg.camera.fps == 24);
                q.click(ctx, "tab-recognition")?;
            }
            42 => {
                ensure!(self.settings_tab == SettingsTab::Recognition);
                snapshot!("recognition");
                if cfg!(windows) && !crate::startup::cpu_safe() {
                    q.click(ctx, "vision")?;
                } else {
                    q.index = 43;
                }
            }
            43 => pick(q, "vision", 1)?,
            44 => {
                if cfg!(windows) && !crate::startup::cpu_safe() {
                    ensure!(self.cfg.vision == Backend::Cpu);
                }
                q.click(ctx, "detect-hz")?;
            }
            45 => pick(q, "detect-hz", 3)?,
            46 => {
                ensure!(self.cfg.detection_hz == 15);
                q.click(ctx, "asd-hz")?;
            }
            47 => pick(q, "asd-hz", 1)?,
            48 => {
                ensure!(self.cfg.speaker_hz == 4);
                q.click(ctx, "tab-storage")?;
            }
            49 => {
                ensure!(self.settings_tab == SettingsTab::Storage && !self.cfg.keep_audio);
                snapshot!("storage");
                q.click(ctx, "retention")?;
            }
            50 => pick(q, "retention", 1)?,
            51 => {
                ensure!(self.cfg.retention_days == 7 && !self.cfg.keep_audio);
                q.click(ctx, "tab-speech")?;
            }
            52 => {
                ensure!(self.settings_tab == SettingsTab::Speech);
                if cfg!(feature = "vulkan") && !crate::startup::cpu_safe() {
                    q.click(ctx, "whisper-backend")?;
                } else {
                    q.index = 53;
                }
            }
            53 => pick(q, "whisper-backend", 1)?,
            54 => {
                if cfg!(feature = "vulkan") && !crate::startup::cpu_safe() {
                    ensure!(self.cfg.speech == Backend::Cpu);
                }
                q.click(ctx, "Studio")?;
            }
            55 => {
                ensure!(self.page == Page::Studio);
                check_preferences(&Settings::load(&self.cfg_path)?)?;
                shortcut(q, egui::Key::Num4);
            }
            56 => {
                ensure!(self.page == Page::Models, "Models shortcut");
                // Pick the middle of the name area, well away from the radio.
                q.click(ctx, ("choose", "tiny"))?;
                if let Some(egui::Event::PointerButton { pos, .. }) = q.events.back_mut() {
                    *pos += vec2(14., 2.);
                    let end = *pos;
                    q.events
                        .insert(q.events.len() - 1, egui::Event::PointerMoved(end));
                }
            }
            57 => {
                ensure!(
                    self.cfg.model == "tiny" && self.transfer.is_none(),
                    "Model row selection"
                );
                shortcut(q, egui::Key::Num1);
            }
            58 => {
                ensure!(self.page == Page::Studio && self.cfg.model == "tiny");
                q.click(ctx, "studio-model")?;
            }
            59 => {
                ensure!(egui::Popup::is_any_open(ctx));
                q.type_text("whisper b");
            }
            60 => {
                for pressed in [true, false] {
                    q.events.push_back(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: Some(egui::Key::Enter),
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            61 => {
                ensure!(
                    self.cfg.model == "base" && !egui::Popup::is_any_open(ctx),
                    "Keyboard model selection"
                );
                shortcut(q, egui::Key::Num3);
            }
            62 => {
                ensure!(self.page == Page::People, "Participants shortcut");
                shortcut(q, egui::Key::Num2);
            }
            63 => {
                ensure!(self.page == Page::History, "History shortcut");
                shortcut(q, egui::Key::Comma);
            }
            64 => {
                ensure!(self.page == Page::Settings, "Settings shortcut");
                check_preferences(&Settings::load(&self.cfg_path)?)?;
                ensure!(self.run.is_none() && self.history.is_empty());
                q.index = 98;
            }
            _ => anyhow::bail!("Unexpected selector step"),
        }
        q.index += 1;
        q.captured = false;
        q.due = Instant::now() + Duration::from_millis(210);
        Ok(())
    }
}
