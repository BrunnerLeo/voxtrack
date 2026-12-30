use anyhow::{Context, Result, ensure};
use common::{Backend, Language, Quality};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use video_capture::Request;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub storage: PathBuf,
    pub model: String,
    pub language: Language,
    pub quality: Quality,
    pub speech: Backend,
    pub vision: Backend,
    pub mic: String,
    pub camera: Request,
    pub use_camera: bool,
    pub recognize: bool,
    pub threshold: f32,
    pub detection_hz: u32,
    pub speaker_hz: u32,
    pub keep_audio: bool,
    pub retention_days: u32,
    pub light: bool,
}
pub fn default_dir() -> PathBuf {
    ProjectDirs::from("", "", "VoxTrack")
        .expect("user data folder")
        .data_local_dir()
        .to_owned()
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            storage: default_dir(),
            model: "small".into(),
            language: Language::Auto,
            quality: Quality::Balanced,
            speech: Backend::Auto,
            vision: Backend::Auto,
            mic: String::new(),
            camera: Request::default(),
            use_camera: true,
            recognize: false,
            threshold: face_recognition::DEFAULT_THRESHOLD,
            detection_hz: 12,
            speaker_hz: 5,
            keep_audio: false,
            retention_days: 30,
            light: false,
        }
    }
}
impl Settings {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let settings: Self =
            serde_json::from_slice(&std::fs::read(path)?).context("Read settings")?;
        settings.validate()?;
        Ok(settings)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let root = path.parent().context("Missing settings folder")?;
        std::fs::create_dir_all(root)?;
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file_mut().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
    pub fn library(&self) -> inference::catalog::Library {
        inference::catalog::Library::new(self.storage.join("models"))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.storage.is_absolute(),
            "Choose an absolute data directory"
        );
        ensure!(
            inference::catalog::entry(&self.model)?.role == "Speech",
            "Select a speech model"
        );
        ensure!(
            (4..=30).contains(&self.detection_hz) && (1..=12).contains(&self.speaker_hz),
            "Invalid inference cadence"
        );
        ensure!(
            (0.38..=0.95).contains(&self.threshold),
            "Invalid recognition threshold"
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_by_default_and_persisted() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        let s = Settings::load(&p).unwrap();
        assert!(!s.keep_audio && !s.recognize);
        s.save(&p).unwrap();
        let mut s = Settings::load(&p).unwrap();
        assert_eq!(s.camera.fps, 30);
        s.speaker_hz = 0;
        assert!(s.validate().is_err());
    }
}
