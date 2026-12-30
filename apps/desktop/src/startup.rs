//! Startup paths for a packaged Windows build and non-capturing runtime checks.
use anyhow::{Context, Result, ensure};
use common::Backend;
use inference::{
    Model,
    catalog::Library,
    ort::{self, value::TensorRef},
};
use std::{env, fs::File, path::Path};

pub fn cpu_safe() -> bool {
    env::args_os().skip(1).any(|s| s == "--cpu-safe")
}

/// The primary Windows executable is a complete CPU build. A loader error on a
/// statically imported vulkan-1.dll would otherwise precede Rust's main().
/// Only the exact Vulkan companion selected at package time can be launched.
#[cfg(all(windows, not(feature = "vulkan"), not(feature = "qa")))]
pub fn companion() -> Option<i32> {
    use sha2::{Digest, Sha256};
    use std::{io::Read, path::PathBuf, process::Command};
    let expected = option_env!("VOXTRACK_VULKAN_SHA256")?;
    if cpu_safe() || expected.len() != 64 {
        return None;
    }
    let windows = PathBuf::from(env::var_os("SystemRoot")?);
    if !windows.join("System32/vulkan-1.dll").is_file() {
        return None;
    }
    let path = env::current_exe()
        .ok()?
        .with_file_name("VoxTrack-Vulkan.exe");
    let mut input = File::open(&path).ok()?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 128 * 1024];
    loop {
        let n = input.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        hash.update(&chunk[..n]);
    }
    if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected) {
        return None;
    }
    let status = Command::new(path)
        .args(env::args_os().skip(1))
        .status()
        .ok()?;
    let code = status.code().unwrap_or(1);
    // Missing DLL or entry point. Retry only loader failures, never restart an
    // interrupted recording after an arbitrary runtime fault.
    if matches!(code as u32, 0xc0000135 | 0xc0000139) {
        None
    } else {
        Some(code)
    }
}

pub fn self_check() -> Option<i32> {
    let mut args = env::args_os().skip(1);
    args.find(|a| a == "--self-check")?;
    let Some(output) = args.next() else {
        return Some(2);
    };
    let result = check(Path::new(&output));
    if let Err(e) = result {
        eprintln!("Runtime check failed. {e:#}");
        Some(1)
    } else {
        Some(0)
    }
}

fn check(output: &Path) -> Result<()> {
    // Do not open application storage, enumerate capture devices, or download files.
    let dir = tempfile::tempdir()?;
    let lib = Library::new(dir.path());
    let path = lib.install("light-asd", None, |_, _| true)?;
    let env = inference::environment()?;
    let mut model = Model::load(
        &env,
        &path,
        if cpu_safe() {
            Backend::Cpu
        } else {
            Backend::Auto
        },
    )?;
    let audio = [0f32; 1300];
    let pixels = vec![127f32; 25 * 112 * 112];
    let count = model.run(|session| {
        let a = TensorRef::from_array_view(([1usize, 100, 13], &audio[..]))?;
        let v = TensorRef::from_array_view(([1usize, 25, 112, 112], &pixels[..]))?;
        let out = session.run(ort::inputs![a, v])?;
        let scores = out[0].try_extract_tensor::<f32>()?.1;
        ensure!(
            scores.len() == 25 && scores.iter().all(|n| (0.0..=1.0).contains(n)),
            "Unexpected Light-ASD result"
        );
        Ok(scores.len())
    })?;
    let devices = if cpu_safe() {
        vec![]
    } else {
        transcription::devices()
    };
    let data = serde_json::json!({
        "version":env!("CARGO_PKG_VERSION"),"platform":env::consts::OS,"arch":env::consts::ARCH,
        "cpu_safe":cpu_safe(),"vulkan_build":cfg!(feature="vulkan"),"vulkan_devices":devices,
        "onnx_backend":model.label(),"light_asd_scores":count,
        "preferred_vulkan_device":common::preferred_adapter(&devices).map(|id| &devices[id]),
        "onnx_adapter":model.adapter()
    });
    let file = File::create_new(output).context("Choose a new diagnostics file")?;
    serde_json::to_writer_pretty(file, &data)?;
    Ok(())
}
