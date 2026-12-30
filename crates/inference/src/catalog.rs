//! All network access is behind an explicit installation call.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub role: String,
    pub license: String,
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
    pub url: Option<String>,
}
pub static CATALOG: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../models/catalog.json"))
        .expect("embedded model catalog")
});
const LIGHT_ASD: &[u8] = include_bytes!("../../../models/light-asd.onnx");

pub fn entry(id: &str) -> Result<&'static Entry> {
    CATALOG
        .iter()
        .find(|e| e.id == id)
        .context("Unknown model identifier")
}
#[derive(Clone, Debug)]
pub struct Library {
    root: PathBuf,
}
impl Library {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn path(&self, id: &str) -> Result<PathBuf> {
        Ok(self.root.join(&entry(id)?.file))
    }
    pub fn present(&self, id: &str) -> bool {
        entry(id).is_ok_and(|e| {
            fs::symlink_metadata(self.root.join(&e.file))
                .is_ok_and(|m| m.is_file() && m.len() == e.bytes)
        })
    }
    /// Verify before loading. Presence checks in the UI inspect only lengths.
    pub fn verified(&self, id: &str) -> Result<PathBuf> {
        let e = entry(id)?;
        let p = self.path(id)?;
        ensure!(
            self.present(id),
            "{} is missing or incomplete. Install it in Models.",
            e.title
        );
        copy_checked(File::open(&p)?, std::io::sink(), e, |_, _| true)?;
        Ok(p)
    }
    pub fn install(
        &self,
        id: &str,
        local: Option<&Path>,
        progress: impl FnMut(u64, u64) -> bool,
    ) -> Result<PathBuf> {
        let e = entry(id)?;
        fs::create_dir_all(&self.root)?;
        let target = self.path(id)?;
        let mut tmp = NamedTempFile::new_in(&self.root)?;
        if let Some(p) = local {
            // A directory import must never fall back to the network. The one
            // embedded graph can be restored even if absent from the source folder.
            let folder = p.is_dir();
            let input = if folder {
                p.join(&e.file)
            } else {
                p.to_owned()
            };
            if folder && id == "light-asd" && !input.try_exists()? {
                copy_checked(LIGHT_ASD, tmp.as_file_mut(), e, progress)?;
            } else {
                let file = File::open(input)
                    .with_context(|| format!("Select the exact local file {}", e.file))?;
                copy_checked(file, tmp.as_file_mut(), e, progress)?;
            }
        } else if let Some(url) = &e.url {
            let config = ureq::Agent::config_builder()
                .https_only(true)
                .timeout_global(Some(Duration::from_secs(3600)))
                .timeout_connect(Some(Duration::from_secs(20)))
                .timeout_recv_body(Some(Duration::from_secs(90)))
                .build();
            let agent = ureq::Agent::new_with_config(config);
            let response = agent
                .get(url)
                .call()
                .context("Download failed. You can import the verified file locally.")?;
            copy_checked(
                response.into_body().into_reader(),
                tmp.as_file_mut(),
                e,
                progress,
            )?;
        } else {
            ensure!(id == "light-asd", "No bundled source");
            copy_checked(LIGHT_ASD, tmp.as_file_mut(), e, progress)?;
        }
        tmp.as_file_mut().sync_all()?;
        tmp.persist(&target)
            .context("Could not install verified model")?;
        Ok(target)
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        let path = self.path(id)?;
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

fn copy_checked(
    mut input: impl Read,
    mut out: impl Write,
    e: &Entry,
    mut progress: impl FnMut(u64, u64) -> bool,
) -> Result<()> {
    let mut buffer = vec![0; 128 * 1024];
    let mut hash = Sha256::new();
    let mut total = 0;
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(
            total <= e.bytes,
            "File exceeds the expected size for {}",
            e.title
        );
        hash.update(&buffer[..n]);
        out.write_all(&buffer[..n])?;
        ensure!(progress(total, e.bytes), "Installation cancelled");
    }
    ensure!(
        total == e.bytes && format!("{:x}", hash.finalize()) == e.sha256,
        "Integrity check failed for {}. Select the exact file {}.",
        e.title,
        e.file
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_install_and_atomic_rejection() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::new(d.path());
        let installed = lib.install("light-asd", None, |_, _| true).unwrap();
        assert_eq!(lib.verified("light-asd").unwrap(), installed);
        let fake = d.path().join("bad");
        fs::write(&fake, vec![0; LIGHT_ASD.len()]).unwrap();
        assert!(lib.install("light-asd", Some(&fake), |_, _| true).is_err());
        assert!(lib.install("light-asd", None, |_, _| false).is_err());
        assert!(lib.verified("light-asd").is_ok());
        assert!(lib.remove("../other").is_err());
        lib.remove("light-asd").unwrap();
        assert!(!lib.present("light-asd"));
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }
    #[test]
    fn offline_folder_import_only_consults_exact_files_or_embedded_graph() {
        let d = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let lib = Library::new(d.path());
        let source = Some(other.path());
        assert!(lib.install("tiny", source, |_, _| true).is_err());
        assert!(lib.install("light-asd", source, |_, _| true).is_ok());
        fs::write(other.path().join("light-asd.onnx"), [0u8; 20]).unwrap();
        assert!(lib.install("light-asd", source, |_, _| true).is_err());
        assert!(lib.verified("light-asd").is_ok());
    }
    #[test]
    fn catalog_is_pinned() {
        let mut files = std::collections::HashSet::new();
        for m in CATALOG.iter() {
            assert!(files.insert(&m.file));
            assert_eq!(Path::new(&m.file).components().count(), 1);
            assert_eq!(m.sha256.len(), 64);
            assert!(
                m.url
                    .as_ref()
                    .is_none_or(|url| url.starts_with("https://") && !url.contains("/main/"))
            );
        }
    }
}
