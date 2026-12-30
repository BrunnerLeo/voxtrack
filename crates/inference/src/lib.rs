//! Shared local model catalog and ONNX execution provider selection.
pub mod catalog;
use anyhow::{Context, Result, ensure};
use common::Backend;
pub use ort;
use ort::{environment::Environment, logging::LogLevel, session::Session};
use std::path::{Path, PathBuf};

pub fn runtime_path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("ORT_DYLIB_PATH") {
        let path = PathBuf::from(p);
        ensure!(path.is_absolute(), "ORT_DYLIB_PATH must be absolute");
        return Ok(path);
    }
    let file = if cfg!(windows) {
        "onnxruntime.dll"
    } else {
        "libonnxruntime.so"
    };
    Ok(std::env::current_exe()?.with_file_name(file))
}
/// ORT 1.24 permits exactly one environment per process. Keep a strong reference
/// across preview, recording, and subsequent meetings. Serialize first use and
/// leave the slot empty on setup failure so a repaired DLL can be retried.
pub fn environment() -> Result<Environment> {
    static ENV: std::sync::Mutex<Option<Environment>> = std::sync::Mutex::new(None);
    let mut slot = ENV
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(env) = slot.as_ref() {
        return Ok(env.clone());
    }
    let path = runtime_path()?;
    ensure!(
        path.is_file(),
        "ONNX Runtime is missing. Restore the application DLLs or set ORT_DYLIB_PATH."
    );
    let env = ort::init_from(&path)?
        .with_name("VoxTrack")
        .with_telemetry(false)
        .build()?;
    env.set_log_level(LogLevel::Error);
    *slot = Some(env.clone());
    Ok(env)
}

/// DirectML device IDs use IDXGIFactory::EnumAdapters order, independently of Vulkan.
#[cfg(windows)]
fn directml_adapter() -> (i32, Option<String>) {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory, IDXGIFactory};
    let mut names = Vec::new();
    // SAFETY: all DXGI COM objects remain on this thread. The bindings own
    // references to the factory and each adapter and release them on drop.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory::<IDXGIFactory>() {
            while let Ok(adapter) = factory.EnumAdapters(names.len() as u32) {
                let name = adapter
                    .GetDesc()
                    .map(|d| {
                        let end = d
                            .Description
                            .iter()
                            .position(|c| *c == 0)
                            .unwrap_or(d.Description.len());
                        String::from_utf16_lossy(&d.Description[..end])
                    })
                    .unwrap_or_default();
                names.push(name);
            }
        }
    }
    let id = common::preferred_adapter(&names).unwrap_or(0);
    (id as i32, names.get(id).cloned().filter(|s| !s.is_empty()))
}
#[cfg(not(windows))]
fn directml_adapter() -> (i32, Option<String>) {
    (0, None)
}

pub struct Model {
    env: Environment,
    path: PathBuf,
    session: Session,
    provider: Backend,
    adapter: Option<String>,
}
impl Model {
    pub fn load(env: &Environment, path: &Path, preference: Backend) -> Result<Self> {
        ensure!(path.is_file(), "Install the selected ONNX model");
        if cfg!(windows) && preference != Backend::Cpu {
            match Self::open(env, path, true) {
                Ok(m) => return Ok(m),
                Err(e) => tracing::warn!(error=%e,"DirectML setup failed, using CPU"),
            }
        }
        Self::open(env, path, false)
    }
    fn open(env: &Environment, path: &Path, dml: bool) -> Result<Self> {
        let mut builder = Session::builder(env)?
            .with_intra_threads(if dml { 1 } else { 3 })
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_inter_threads(1)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_config_entry("session.intra_op.allow_spinning", "0")
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_parallel_execution(false)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_memory_pattern(!dml)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_log_level(LogLevel::Error)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let (index, adapter) = if dml { directml_adapter() } else { (0, None) };
        if dml {
            builder = builder
                .with_execution_providers([ort::ep::DirectML::default()
                    .with_device_id(index)
                    .build()
                    .error_on_failure()])
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        let session = builder.commit_from_file(path).context("Load ONNX graph")?;
        Ok(Self {
            env: env.clone(),
            path: path.to_owned(),
            session,
            adapter,
            provider: if dml {
                Backend::Accelerated
            } else {
                Backend::Cpu
            },
        })
    }
    pub fn adapter(&self) -> Option<&str> {
        self.adapter.as_deref()
    }
    pub fn provider(&self) -> Backend {
        self.provider
    }
    pub fn label(&self) -> &'static str {
        if self.provider == Backend::Accelerated {
            "DirectML"
        } else {
            "CPU"
        }
    }
    /// Each worker owns a warm session. If a provider fails at execution time,
    /// reopen the same graph with CPU kernels and replay exactly these inputs.
    pub fn run<T>(&mut self, mut compute: impl FnMut(&mut Session) -> Result<T>) -> Result<T> {
        match compute(&mut self.session) {
            Err(e) if self.provider == Backend::Accelerated => {
                tracing::warn!(error=%e,"DirectML execution failed, retrying on CPU");
                *self = Self::open(&self.env, &self.path, false)?;
                compute(&mut self.session)
            }
            result => result,
        }
    }
}
