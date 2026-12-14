//! Tallystone setup wizard: a small window styled like the app that runs the
//! bundled NSIS installer silently and shows its progress.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const PAYLOAD: &[u8] = include_bytes!("../payload/setup.exe");
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The user's Desktop folder (it may be redirected, e.g. to OneDrive).
fn desktop_dir() -> Option<PathBuf> {
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-Command", "[Environment]::GetFolderPath('Desktop')"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!p.is_empty()).then(|| PathBuf::from(p))
}

fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Tallystone")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    version: String,
    default_dir: String,
    installed: bool,
    size_mb: f64,
}

#[tauri::command]
fn info() -> Info {
    let dir = default_dir();
    Info {
        version: VERSION.into(),
        installed: dir.join("tallystone.exe").exists(),
        default_dir: dir.display().to_string(),
        size_mb: (PAYLOAD.len() as f64 / 1_048_576.0 * 10.0).round() / 10.0,
    }
}

#[derive(Serialize, Clone)]
struct Progress {
    step: &'static str,
    pct: f64,
}

fn emit(app: &AppHandle, step: &'static str, pct: f64) {
    let _ = app.emit("progress", Progress { step, pct });
}

/// Run the bundled installer silently into `dir`.
#[tauri::command]
async fn install(app: AppHandle, dir: String, desktop: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = dir.trim().trim_end_matches(['\\', '/']).to_string();
        if dir.is_empty() || !Path::new(&dir).is_absolute() {
            return Err("Choose a full folder path, like C:\\Users\\you\\AppData\\Local\\Tallystone".to_string());
        }
        emit(&app, "Preparing files", 0.08);
        // Silent NSIS always makes a desktop shortcut; remember whether one was already there.
        let shortcut = desktop_dir().map(|d| d.join("Tallystone.lnk"));
        let had_shortcut = shortcut.as_ref().is_some_and(|p| p.exists());
        let tmp = std::env::temp_dir().join(format!("tallystone-setup-{}.exe", std::process::id()));
        std::fs::write(&tmp, PAYLOAD).map_err(|e| format!("Couldn't unpack the installer: {e}"))?;
        emit(&app, "Installing Tallystone", 0.2);
        let mut cmd = Command::new(&tmp);
        cmd.arg("/S");
        // NSIS requires /D to be last and unquoted.
        cmd.arg(format!("/D={dir}"));
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let mut child = cmd.spawn().map_err(|e| format!("Couldn't start the installer: {e}"))?;
        // NSIS reports nothing in silent mode; ease toward the end while it works.
        let mut pct = 0.2;
        let status = loop {
            if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
                break st;
            }
            pct += (0.94 - pct) * 0.06;
            emit(&app, if pct < 0.6 { "Installing Tallystone" } else { "Creating shortcuts" }, pct);
            std::thread::sleep(Duration::from_millis(120));
        };
        let _ = std::fs::remove_file(&tmp);
        if !status.success() {
            return Err(format!("The installer stopped with code {}. Close Tallystone if it's running and try again.", status.code().unwrap_or(-1)));
        }
        if !Path::new(&dir).join("tallystone.exe").exists() {
            return Err("Installation finished but Tallystone wasn't found in that folder.".into());
        }
        if !desktop && !had_shortcut {
            if let Some(p) = &shortcut {
                let _ = std::fs::remove_file(p);
            }
        }
        emit(&app, "Finishing up", 1.0);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn launch(dir: String) -> Result<(), String> {
    let exe = Path::new(dir.trim()).join("tallystone.exe");
    Command::new(&exe).spawn().map_err(|e| format!("Couldn't open Tallystone: {e}"))?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![info, install, launch])
        .run(tauri::generate_context!())
        .expect("failed to start setup");
}
