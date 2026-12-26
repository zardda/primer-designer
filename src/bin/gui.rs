#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use primer_designer::config::Config;
use primer_designer::desktop::run_desktop_app;
use primer_designer::registry::GenomeRegistry;
use primer_designer::thermo::{ThermoBackend, ThermoCalc};
use std::path::PathBuf;
use std::sync::Arc;

fn resolve_app_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.join("data").is_dir() {
                return parent.to_path_buf();
            }
            // macOS .app bundle: Contents/MacOS/<exe> -> Contents/Resources/data
            if let Some(contents) = parent.parent() {
                let resources = contents.join("Resources");
                if resources.join("data").is_dir() {
                    return resources;
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("data").is_dir() || cwd.join("config.json").is_file() {
            return cwd;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.to_path_buf();
        }
    }
    PathBuf::from(".")
}

fn launch() -> Result<()> {
    let app_dir = resolve_app_dir();
    let cfg = Arc::new(Config::load_from_dir(&app_dir)?);
    let thermo = Arc::new(ThermoCalc::new(ThermoBackend::Primer3));
    let reg = GenomeRegistry::open(&app_dir)?;
    run_desktop_app(app_dir, cfg, thermo, reg)
}

fn main() {
    if let Err(e) = launch() {
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("敲除引物设计工具 - 启动失败")
            .set_description(format!("启动桌面窗口失败：\n\n{}", e))
            .show();
        std::process::exit(1);
    }
}
