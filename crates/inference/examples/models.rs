//! Explicit, scriptable model selection. No default download.
use anyhow::{Context, Result, bail, ensure};
use inference::catalog::{self, CATALOG, Library};
use rayon::prelude::*;
use std::path::PathBuf;
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().unwrap_or_default();
    if command == "list" {
        for m in CATALOG.iter() {
            println!(
                "{:12} {:34} {:>12} bytes   {}",
                m.id, m.file, m.bytes, m.license
            );
        }
        return Ok(());
    }
    let usage = "Usage: models list | models <install|verify|remove> <models-dir> <id> ... | models import <models-dir> <source-dir> <id> ...";
    let library = Library::new(PathBuf::from(args.next().context(usage)?));
    let source = if command == "import" {
        Some(PathBuf::from(args.next().context(usage)?))
    } else {
        None
    };
    let entries = args
        .map(|arg| catalog::entry(arg.to_str().context("Expected a model ID")?))
        .collect::<Result<Vec<_>>>()?;
    ensure!(!entries.is_empty(), "Choose model IDs explicitly. {usage}");
    if command == "verify" {
        // Hash large independent model files in a bounded pool, off the capture path.
        let pool = rayon::ThreadPoolBuilder::new().num_threads(3).build()?;
        pool.install(|| {
            entries.par_iter().try_for_each(|e| -> Result<()> {
                library.verified(&e.id)?;
                println!("Verified {}", e.file);
                Ok(())
            })
        })?;
        return Ok(());
    }
    for e in entries {
        if command == "remove" {
            library.remove(&e.id)?;
            println!("Removed {}", e.file);
        } else if command == "install" || command == "import" {
            let mut last = 0;
            library.install(&e.id, source.as_deref(), |done, total| {
                let pct = done * 100 / total;
                if pct >= last + 10 || pct == 100 {
                    eprintln!("{}   {pct}%", e.title);
                    last = pct;
                }
                true
            })?;
            println!("Installed and verified {}", e.file);
        } else {
            bail!(usage);
        }
    }
    Ok(())
}
