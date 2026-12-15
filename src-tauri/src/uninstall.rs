//! Styled uninstaller. The NSIS `uninstall.exe` (and "Uninstall" in Windows
//! Settings) hands off to `tallystone.exe --uninstall` (see
//! `windows/hooks.nsh`), which shows a window in the app's own style and runs
//! the real uninstaller silently.
//!
//! `--uninstall` copies the program to the temp folder and starts the copy with
//! `--uninstall-ui <install dir>`, so the install folder can be removed while
//! the window is open.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct Target {
    dir: PathBuf,
    /// Test only: pretend to uninstall (`TALLYSTONE_UNINSTALL_DRY_RUN=1`).
    dry_run: bool,
}

/// Whether this start is for the uninstaller rather than the app.
pub fn requested() -> bool {
    std::env::args().any(|a| a == "--uninstall" || a == "--uninstall-ui")
}

pub fn run(ctx: tauri::Context<tauri::Wry>) {
    let args: Vec<String> = std::env::args().collect();
    let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    if args.iter().any(|a| a == "--uninstall") {
        let Ok(exe) = std::env::current_exe() else { return };
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        let tmp = std::env::temp_dir().join(format!("tallystone-uninstall-{}.exe", std::process::id()));
        // If the copy fails, run from here; only the folder itself may stay behind.
        let prog = if std::fs::copy(&exe, &tmp).is_ok() { tmp } else { exe };
        let _ = Command::new(prog).arg("--uninstall-ui").arg(&dir).spawn();
        return;
    }
    let Some(dir) = after("--uninstall-ui").map(PathBuf::from) else { return };
    let dry_run = std::env::var_os("TALLYSTONE_UNINSTALL_DRY_RUN").is_some();
    let mut ctx = ctx;
    // The app's own windows aren't wanted here.
    ctx.config_mut().app.windows.clear();
    let result = tauri::Builder::default()
        .manage(Target { dir, dry_run })
        .invoke_handler(tauri::generate_handler![uninstall_info, uninstall_run, uninstall_quit])
        .setup(|app| {
            WebviewWindowBuilder::new(app, "uninstall", WebviewUrl::App("uninstall.html".into()))
                .title("Uninstall Tallystone")
                .inner_size(520.0, 380.0)
                .resizable(false)
                .maximizable(false)
                .decorations(false)
                .center()
                .background_color(tauri::window::Color(13, 13, 13, 255))
                // Keep the browser data out of the folders being removed.
                .data_directory(std::env::temp_dir().join("tallystone-uninstall-webview"))
                .build()?;
            Ok(())
        })
        .run(ctx);
    if let Err(e) = result {
        eprintln!("uninstaller: {e}");
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    dir: String,
    version: String,
    data_dir: Option<String>,
    data_bytes: u64,
    running: bool,
}

fn data_dirs(app: &tauri::AppHandle) -> Vec<PathBuf> {
    [app.path().app_data_dir(), app.path().app_local_data_dir()].into_iter().flatten().filter(|d| d.exists()).collect()
}

fn size(p: &Path) -> u64 {
    match std::fs::metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|r| r.flatten().map(|e| size(&e.path())).sum()).unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// Whether the installed app is open (it has to close before its files go).
fn app_running(dir: &Path) -> bool {
    let exe = dir.join("tallystone.exe");
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-Command",
        &format!("@(Get-Process tallystone -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }}).Count", exe.display().to_string().replace('\'', "''")),
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok()).is_some_and(|n| n > 0)
}

#[tauri::command]
fn uninstall_info(app: tauri::AppHandle, t: tauri::State<'_, Target>) -> Info {
    let dirs = data_dirs(&app);
    Info {
        dir: t.dir.display().to_string(),
        version: app.package_info().version.to_string(),
        data_dir: app.path().app_data_dir().ok().map(|d| d.display().to_string()),
        data_bytes: dirs.iter().map(|d| size(d)).sum(),
        running: !t.dry_run && app_running(&t.dir),
    }
}

#[derive(Clone, Serialize)]
struct Progress {
    step: &'static str,
    pct: f64,
}

/// Run the real uninstaller silently, in place so we can wait for it.
#[tauri::command]
async fn uninstall_run(app: tauri::AppHandle, delete_data: bool) -> Result<(), String> {
    let (dir, dry_run) = {
        let t = app.state::<Target>();
        (t.dir.clone(), t.dry_run)
    };
    let emit = |step: &'static str, pct: f64| {
        let _ = app.emit("progress", Progress { step, pct });
    };
    tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || -> Result<(), String> {
            let emit = |step: &'static str, pct: f64| {
                let _ = app.emit("progress", Progress { step, pct });
            };
            let uninstaller = dir.join("uninstall.exe");
            emit("Closing Tallystone", 0.08);
            let mut child = if dry_run {
                None
            } else {
                if !uninstaller.exists() {
                    return Err(format!("Couldn't find the uninstaller in {}", dir.display()));
                }
                let mut cmd = Command::new(&uninstaller);
                cmd.arg("/S");
                if delete_data {
                    cmd.arg("/DELETEAPPDATA");
                }
                // NSIS wants _?= last and unquoted; it makes the uninstaller run in place.
                cmd.arg(format!("_?={}", dir.display()));
                #[cfg(windows)]
                cmd.creation_flags(CREATE_NO_WINDOW);
                Some(cmd.spawn().map_err(|e| format!("Couldn't start the uninstaller: {e}"))?)
            };
            let mut pct = 0.15;
            let mut ticks = 0;
            let status = loop {
                match child.as_mut() {
                    Some(c) => {
                        if let Some(st) = c.try_wait().map_err(|e| e.to_string())? {
                            break st.success();
                        }
                    }
                    None if ticks > 25 => break true,
                    None => {}
                }
                ticks += 1;
                pct += (0.9 - pct) * 0.07;
                emit(if pct < 0.45 { "Removing files" } else if pct < 0.75 { "Removing shortcuts" } else { "Cleaning up" }, pct);
                std::thread::sleep(Duration::from_millis(120));
            };
            if !status {
                return Err("The uninstaller stopped before finishing. Close Tallystone if it's open and try again.".into());
            }
            if !dry_run {
                // Running in place leaves the uninstaller itself; the folder goes only if empty.
                let _ = std::fs::remove_file(&uninstaller);
                let _ = std::fs::remove_dir(&dir);
                if delete_data {
                    for d in data_dirs(&app) {
                        let _ = std::fs::remove_dir_all(d);
                    }
                }
            }
            emit("Done", 1.0);
            Ok(())
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    emit("Done", 1.0);
    Ok(())
}

/// Close, and remove this temporary copy once it has exited.
#[tauri::command]
fn uninstall_quit(app: tauri::AppHandle) {
    if let Ok(exe) = std::env::current_exe() {
        let name = exe.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with("tallystone-uninstall-") {
            let web = std::env::temp_dir().join("tallystone-uninstall-webview");
            let mut cmd = Command::new("cmd");
            cmd.args(["/C", &format!("ping -n 3 127.0.0.1 >nul & del /f /q \"{}\" & rmdir /s /q \"{}\"", exe.display(), web.display())]);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let _ = cmd.spawn();
        }
    }
    app.exit(0);
}
