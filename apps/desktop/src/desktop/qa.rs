//! Native-render smoke test. Compiled only with the explicit "qa" feature.
//! Every session uses a licensed replay and an isolated, newly created folder.
use super::*;
use anyhow::ensure;
use std::{env, fs};
pub(super) struct Review {
    pub replay: Option<engine::Replay>,
    dir: PathBuf,
    index: usize,
    deadline: Instant,
    due: Instant,
    done: Arc<AtomicBool>,
    static_only: bool,
    frames: Vec<f32>,
    captured: bool,
}
impl Review {
    pub(super) fn from_env(path: &mut PathBuf) -> Result<Option<Self>> {
        let Some(dir) = env::var_os("VOXTRACK_QA") else {
            return Ok(None);
        };
        let dir = PathBuf::from(dir);
        ensure!(dir.is_absolute(), "Use an absolute QA path");
        fs::create_dir(&dir).context("Use an unused QA output folder")?;
        *path = dir.join("settings.json");
        Settings {
            storage: dir.join("data"),
            ..Default::default()
        }
        .save(path)?;
        let stem =
            PathBuf::from(env::var_os("VOXTRACK_FIXTURES").context("Set VOXTRACK_FIXTURES")?)
                .join("en");
        let replay = engine::Replay {
            stem,
            width: 640,
            height: 360,
            repeats: 1,
        };
        let static_only = env::var_os("VOXTRACK_QA_STATIC").is_some();
        if !static_only {
            replay.validate(true)?;
        }
        Ok(Some(Self {
            replay: Some(replay),
            dir,
            index: 0,
            deadline: Instant::now() + Duration::from_secs(90),
            due: Instant::now() + Duration::from_millis(450),
            done: Arc::new(AtomicBool::new(true)),
            static_only,
            frames: vec![],
            captured: false,
        }))
    }
    fn capture(&mut self, ctx: &Context, label: &str) {
        let dir = self.dir.clone();
        let filename = dir.join(format!("{label}.png"));
        let done = self.done.clone();
        done.store(false, Ordering::Release);
        ctx.request_screenshot(move |img| {
            let pixels: Vec<_> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            if let Err(e) = image::save_buffer(
                filename,
                &pixels,
                img.width() as u32,
                img.height() as u32,
                image::ColorType::Rgba8,
            ) {
                let _ = fs::write(dir.join("error.txt"), e.to_string());
            }
            done.store(true, Ordering::Release);
        });
    }
}
impl Desktop {
    pub(super) fn check_render(&mut self, ctx: &Context) {
        let Some(mut qa) = self.qa.take() else { return };
        if self.recording() && self.monitor.elapsed > 2000 {
            qa.frames.push(ctx.input(|i| i.unstable_dt));
        }
        ctx.request_repaint();
        let now = Instant::now();
        if now >= qa.deadline || self.monitor.phase == Phase::Failed {
            let _ = fs::write(
                qa.dir.join("error.txt"),
                format!("Step {}. {}", qa.index, self.monitor.message),
            );
            self.stop();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if now >= qa.due && qa.done.load(Ordering::Acquire) {
            let mut start = false;
            let result = self.render_step(ctx, &mut qa, &mut start);
            if let Err(e) = result {
                let _ = fs::write(
                    qa.dir.join("error.txt"),
                    format!("Step {}. {e:#}", qa.index),
                );
                self.stop();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.qa = Some(qa);
            if start {
                self.start(true);
            }
            return;
        }
        self.qa = Some(qa);
    }
    fn render_step(&mut self, ctx: &Context, q: &mut Review, start: &mut bool) -> Result<()> {
        // eframe delivers screenshot requests on the following swap. Keep the
        // current view unchanged until the PNG has been written.
        macro_rules! snapshot {
            ($label:expr) => {
                if !q.captured {
                    q.captured = true;
                    q.capture(ctx, $label);
                    return Ok(());
                }
            };
        }
        match q.index {
            0 => {
                snapshot!("initial");
                self.set_page(Page::Models);
            }
            1 => {
                snapshot!("models");
                self.dialog = Some(Dialog::Setup(
                    ["small", "yunet", "light-asd", "sface"]
                        .map(String::from)
                        .to_vec(),
                ));
            }
            2 => {
                snapshot!("setup");
                self.dialog = None;
                self.set_page(Page::People);
            }
            3 => {
                snapshot!("participants");
                self.set_page(Page::Settings);
            }
            4 => {
                snapshot!("settings");
                self.theme_toggle(ctx);
                self.set_page(Page::Studio);
            }
            5 => {
                snapshot!("light");
                self.theme_toggle(ctx);
                if q.static_only {
                    q.index = 16;
                } else {
                    let lib = self.cfg.library();
                    fs::create_dir_all(lib.root())?;
                    let source = PathBuf::from(
                        env::var_os("VOXTRACK_MODELS").context("Set VOXTRACK_MODELS")?,
                    );
                    for id in ["small", "yunet", "light-asd", "sface"] {
                        let origin = source.join(&catalog::entry(id)?.file);
                        let dest = lib.path(id)?;
                        if fs::hard_link(&origin, &dest).is_err() {
                            fs::copy(origin, dest)?;
                        }
                    }
                    self.refresh_models();
                }
            }
            6 => {
                snapshot!("ready");
                *start = true;
            }
            7 => {
                if self.monitor.elapsed < 5400
                    || self.monitor.faces.is_empty()
                    || self.transcript.rows.is_empty()
                {
                    ensure!(self.run.is_some(), "No face or final transcript in replay");
                    return Ok(());
                }
                snapshot!("live");
                self.open_face(self.monitor.faces[0].track);
            }
            8 => {
                snapshot!("face");
                self.dialog = Some(Dialog::Metrics);
            }
            9 => {
                snapshot!("performance");
                self.dialog = None;
            }
            10 => {
                if self.run.is_some() {
                    return Ok(());
                }
                snapshot!("finished");
                let session = self.transcript.session.as_ref().context("No session")?;
                let rows = session_store::Store::open(&self.cfg.storage)?.load(session.id)?;
                ensure!(
                    rows == self.transcript.rows && rows.len() >= 2,
                    "Session persistence mismatch"
                );
                self.set_page(Page::History);
            }
            11 => {
                snapshot!("history");
                self.open_session(ctx, self.history[0].id);
            }
            12 => {
                if self.page != Page::Review {
                    return Ok(());
                }
                snapshot!("review");
                self.review.selected.extend([0, 1]);
                self.dialog = Some(Dialog::Correct("Reviewer".to_owned()));
            }
            13 => {
                snapshot!("correction");
                self.dialog = None;
                let updates = self
                    .review
                    .selected
                    .iter()
                    .map(|&i| {
                        let mut row = self.review.rows[i].clone();
                        row.speaker = Speaker {
                            name: "Reviewer".into(),
                            corrected: true,
                            confidence: 1.,
                            ..Default::default()
                        };
                        (i, row)
                    })
                    .collect();
                self.apply_edits(updates)?;
                let saved =
                    session_store::Store::open(&self.cfg.storage)?.load(self.history[0].id)?;
                ensure!(
                    self.review.rows == saved
                        && self.transcript.rows == saved
                        && saved[1].speaker.corrected,
                    "Batch edit mismatch"
                );
                self.toast = None;
                self.review.selected.clear();
                self.review.query = "reviewer".into();
                self.review.find = true;
            }
            14 => {
                snapshot!("search");
                self.dialog = Some(Dialog::Export(Format::Vtt));
            }
            15 => {
                snapshot!("export");
                self.dialog = None;
                self.set_page(Page::Studio);
                self.theme_toggle(ctx);
            }
            16 => snapshot!("light-complete"),
            _ => {
                let mut dts = q.frames.clone();
                dts.sort_unstable_by(f32::total_cmp);
                let mut data =
                    serde_json::json!({"frames":dts.len(),"lines":self.transcript.rows.len()});
                if !dts.is_empty() {
                    data["mean_fps"] =
                        serde_json::json!(dts.len() as f32 / dts.iter().sum::<f32>());
                    data["p95_ms"] = serde_json::json!(1000. * dts[dts.len() * 95 / 100]);
                }
                fs::write(q.dir.join("result.json"), serde_json::to_vec_pretty(&data)?)?;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        q.captured = false;
        q.index += 1;
        q.due = Instant::now() + Duration::from_millis(220);
        Ok(())
    }
}
