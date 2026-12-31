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
                    check_choices(&self.cfg)?;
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
