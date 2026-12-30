#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use eframe::egui;
mod desktop;
mod kit;
mod startup;

const LOGO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/voxtrack.png"));

fn main() {
    #[cfg(all(windows, not(feature = "vulkan"), not(feature = "qa")))]
    if let Some(code) = startup::companion() {
        std::process::exit(code);
    }
    if let Some(code) = startup::self_check() {
        std::process::exit(code);
    }
    if let Err(e) = launch() {
        let message = format!("{e:#}");
        eprintln!("{message}");
        #[cfg(feature = "qa")]
        if let Some(dir) = std::env::var_os("VOXTRACK_QA") {
            let _ = std::fs::write(
                std::path::PathBuf::from(dir).join("launch-error.txt"),
                message,
            );
            std::process::exit(1)
        }
        rfd::MessageDialog::new()
            .set_title("VoxTrack could not start")
            .set_description(message)
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }
}
fn launch() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    transcription::init_logging();
    let image = image::load_from_memory(LOGO)?.into_rgba8();
    let icon = egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title("VoxTrack")
        .with_app_id("VoxTrack")
        .with_inner_size([1260., 806.])
        .with_min_inner_size([800., 590.])
        .with_icon(icon);
    #[cfg(feature = "qa")]
    let viewport = if std::env::var_os("VOXTRACK_QA").is_some() {
        let size = if std::env::var_os("VOXTRACK_QA_COMPACT").is_some() {
            [800., 590.]
        } else {
            [1260., 806.]
        };
        viewport.with_active(false).with_inner_size(size)
    } else {
        viewport
    };
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "VoxTrack",
        options,
        Box::new(|cc| Ok(Box::new(desktop::Desktop::new(cc)?))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
