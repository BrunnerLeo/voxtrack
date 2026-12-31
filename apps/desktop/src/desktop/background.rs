use super::*;
use audio_capture::Microphone;
use video_capture::Camera;

#[derive(Default)]
pub(super) struct Devices {
    pub cameras: Vec<Camera>,
    pub mics: Vec<Microphone>,
}
pub(super) enum Message {
    Scanned(Devices, Vec<String>),
    Installed(Result<Vec<String>>),
    History(u64, i64, Result<Vec<Segment>>),
    Exported(Result<PathBuf>),
}
#[derive(Default)]
pub(super) struct Progress {
    pub label: String,
    pub bytes: u64,
    pub total: u64,
    pub completed: usize,
    pub count: usize,
}
pub(super) struct Transfer {
    pub activate: bool,
    pub progress: Arc<Mutex<Progress>>,
    pub cancel: Arc<AtomicBool>,
}

impl Desktop {
    pub(super) fn scan(&mut self, ctx: &Context) {
        #[cfg(feature = "qa")]
        if self.qa.is_some() {
            return;
        }
        if self.scanning {
            return;
        }
        self.scanning = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let mut problems = Vec::new();
            let cameras = video_capture::cameras().unwrap_or_else(|e| {
                problems.push(format!("Camera list unavailable. {e}"));
                vec![]
            });
            let mics = audio_capture::microphones().unwrap_or_else(|e| {
                problems.push(format!("Microphones unavailable. {e}"));
                vec![]
            });
            let _ = tx.send(Message::Scanned(Devices { cameras, mics }, problems));
            ctx.request_repaint();
        });
    }
    pub(super) fn events(&mut self, _ctx: &Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Message::Scanned(devices, errors) => {
                    self.scanning = false;
                    self.devices = devices;
                    if !errors.is_empty() {
                        self.error(errors.join(" "));
                    }
                }
                Message::Installed(result) => {
                    let activate = self.transfer.take().is_some_and(|t| t.activate);
                    self.refresh_models();
                    match result {
                        Ok(ids) => {
                            if activate
                                && let Some(id) = ids
                                    .iter()
                                    .find(|id| catalog::entry(id).is_ok_and(|e| e.role == "Speech"))
                            {
                                self.cfg.model = id.clone();
                                self.model_changed();
                            }
                            self.notify("Installation complete. Files verified.");
                        }
                        Err(e) => self.error(e),
                    }
                }
                Message::History(request, id, result) => {
                    // Ignore late loads after navigation, another click or a folder switch.
                    if request != self.history_request || self.page != Page::History {
                        continue;
                    }
                    if let Some(info) = self.history.iter().find(|s| s.id == id).cloned() {
                        match result {
                            Ok(rows) => {
                                self.review = Transcript::loaded(info, rows);
                                self.set_page(Page::Review);
                            }
                            Err(e) => self.error(e),
                        }
                    }
                }
                Message::Exported(result) => match result {
                    Ok(path) => self.notify(format!("Exported {}", path.display())),
                    Err(e) => self.error(e),
                },
            }
        }
    }
    pub(super) fn install(&mut self, ctx: &Context, ids: Vec<String>, file: Option<PathBuf>) {
        if self.transfer.is_some() || ids.is_empty() {
            return;
        }
        let lib = self.cfg.library();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(Progress {
            count: ids.len(),
            ..Default::default()
        }));
        self.transfer = Some(Transfer {
            activate: true,
            progress: progress.clone(),
            cancel: cancel.clone(),
        });
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let result = (|| -> Result<_> {
                for (i, id) in ids.iter().enumerate() {
                    let e = catalog::entry(id)?;
                    if cancel.load(Ordering::Relaxed) {
                        anyhow::bail!("Installation cancelled");
                    }
                    {
                        let mut p = progress.lock();
                        p.label = e.title.clone();
                        p.bytes = 0;
                        p.total = e.bytes;
                        p.completed = i;
                    }
                    lib.install(id, file.as_deref(), |done, _| {
                        progress.lock().bytes = done;
                        !cancel.load(Ordering::Relaxed)
                    })
                    .with_context(|| format!("Could not install {}", e.title))?;
                }
                Ok(ids)
            })();
            let _ = tx.send(Message::Installed(result));
            ctx.request_repaint();
        });
    }
    pub(super) fn open_session(&mut self, ctx: &Context, id: i64) {
        if self.recording() && self.monitor.session == Some(id) {
            self.set_page(Page::Studio);
            return;
        }
        self.history_request = self.history_request.wrapping_add(1);
        let request = self.history_request;
        let root = self.cfg.storage.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let rows = session_store::Store::open(&root).and_then(|s| s.load(id));
            let _ = tx.try_send(Message::History(request, id, rows));
            ctx.request_repaint();
        });
    }
    pub(super) fn export(&mut self, ctx: &Context, format: Format) {
        let doc = self.current();
        let Some(info) = doc.session.clone() else {
            return;
        };
        let Some(mut path) = rfd::FileDialog::new()
            .set_title("Export transcript")
            .add_filter(format.name(), &[format.extension()])
            .set_file_name(format!("{}.{}", info.file_stem(), format.extension()))
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(format.extension());
        }
        let rows = doc.rows.clone();
        let ctx = ctx.clone();
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let result = export::write(&path, format, &info, &rows).map(|_| path);
            let _ = tx.send(Message::Exported(result));
            ctx.request_repaint();
        });
    }
}
