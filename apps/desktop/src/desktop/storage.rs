//! Only one desktop session may mutate a data folder at a time.
//! The operating system releases the lock on exit, including a process crash.
use super::*;
use std::fs::{File, OpenOptions};

pub(super) fn acquire(root: &Path) -> Result<File> {
    std::fs::create_dir_all(root).context("Cannot open the local storage directory")?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".voxtrack.lock"))
        .context("Check write access to this folder")?;
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            anyhow::bail!("Close the other VoxTrack window using this folder, then try again.")
        }
        Err(std::fs::TryLockError::Error(e)) => {
            return Err(e).context("Cannot reserve this folder for local storage");
        }
    }
    Ok(file)
}

impl Desktop {
    pub(super) fn restore_storage(&mut self, ctx: &Context) {
        let result = Settings::load(&self.cfg_path).and_then(|settings| {
            self.cfg = settings;
            self.theme = Theme::new(self.cfg.light);
            self.theme.apply(ctx);
            self.open_storage()
        });
        self.storage_error = result.err().map(|e| format!("{e:#}"));
    }

    pub(super) fn recover_storage(&mut self, ui: &mut Ui) {
        let p = self.theme;
        let width = (ui.max_rect().width() - 72.).min(580.);
        let r = Rect::from_center_size(ui.max_rect().center(), vec2(width, 318.));
        panel(ui, r, p);
        let x = r.left() + 28.;
        let y = r.top();
        icon(ui, pos2(x + 11., y + 40.), ic::FOLDER_OPEN, 24., p.orange);
        text(
            ui,
            pos2(x + 38., y + 40.),
            "Open local storage",
            strong(21.),
            p.fg,
        );
        hline(ui, r, y + 74., p.line);
        let area = rect(x, y + 94., width - 56., 132.);
        let mut content = child(ui, area, "storage-details");
        egui::ScrollArea::vertical().show(&mut content,|ui|{
            ui.label(egui::RichText::new(self.cfg.storage.display().to_string()).font(strong(14.)).color(p.fg));
            ui.add_space(8.);
            ui.label(egui::RichText::new(self.storage_error.as_deref().unwrap_or_default()).font(regular(14.)).color(p.orange));
            ui.add_space(8.);
            ui.label(egui::RichText::new("Reconnect the drive or choose a private local folder. Your existing sessions and profiles will stay in their original location.").font(regular(14.)).color(p.dim));
        });
        hline(ui, r, y + 240., p.line);
        if button(
            ui,
            p,
            rect(r.right() - 346., y + 259., 182., 39.),
            "recover-folder",
            ic::FOLDER_OPEN,
            "Choose folder",
            Kind::Subtle,
        )
        .clicked()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            self.dialog = Some(Dialog::Storage(folder));
        }
        if button(
            ui,
            p,
            rect(r.right() - 152., y + 259., 124., 39.),
            "retry-storage",
            "",
            "Try again",
            Kind::Primary,
        )
        .clicked()
        {
            self.restore_storage(ui.ctx());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_lock_is_exclusive_recoverable_and_scoped_to_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let primary = acquire(&store).unwrap();
        assert!(acquire(&store).is_err());
        assert!(acquire(&tmp.path().join("another")).is_ok());
        drop(primary);
        assert!(acquire(&store).is_ok());
        let file = tmp.path().join("unavailable");
        std::fs::write(&file, b"test").unwrap();
        assert!(acquire(&file).is_err());
        assert_eq!(std::fs::read(file).unwrap(), b"test");
    }
}
