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

/// A new, empty folder in %TEMP% with an unguessable name. Created here (it fails
/// if anything already has that name), so nothing else can have planted files in it.
fn private_temp_dir() -> std::io::Result<PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    let base = std::env::temp_dir();
    for attempt in 0..16u32 {
        let mut name = String::from("tallystone-setup-");
        for _ in 0..2 {
            // RandomState is seeded from the operating system's random source.
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u32(std::process::id());
            h.write_u32(attempt);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            name.push_str(&format!("{:016x}", h.finish()));
        }
        let dir = base.join(name);
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free temporary folder name"))
}

/// Write the bundled installer into a fresh private folder.
fn unpack() -> std::io::Result<(PathBuf, PathBuf)> {
    use std::io::Write;
    let dir = private_temp_dir()?;
    let exe = dir.join("setup.exe");
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&exe).and_then(|mut f| {
        f.write_all(PAYLOAD)?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok((dir, exe))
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
        let (tmp_dir, tmp) = unpack().map_err(|e| format!("Couldn't unpack the installer: {e}"))?;
        emit(&app, "Installing Tallystone", 0.2);
        let mut cmd = Command::new(&tmp);
        cmd.arg("/S");
        // NSIS requires /D to be last and unquoted.
        cmd.arg(format!("/D={dir}"));
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                return Err(format!("Couldn't start the installer: {e}"));
            }
        };
        // NSIS reports nothing in silent mode; ease toward the end while it works.
        let mut pct = 0.2;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {}
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&tmp_dir);
                    return Err(e.to_string());
                }
            }
            pct += (0.94 - pct) * 0.06;
            emit(&app, if pct < 0.6 { "Installing Tallystone" } else { "Creating shortcuts" }, pct);
            std::thread::sleep(Duration::from_millis(120));
        };
        let _ = std::fs::remove_dir_all(&tmp_dir);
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
