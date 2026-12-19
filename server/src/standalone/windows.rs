//! Windows: install as a background program with a tray icon.
//!
//! Installing copies the server to `%LOCALAPPDATA%\Programs\Tallystone Server`
//! twice: `tallystone-server.exe` for the command line, and
//! `Tallystone Server.exe`, the same program marked as a windowed app so it
//! runs without a console window. That copy starts at login (per-user Run key,
//! no admin rights) and shows a tray icon for copying invite links.

use super::{build_links, peer, update, Links, UPDATED};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tallystone_server::{Config, ConfigPatch};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Console::GetConsoleProcessList;
use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MessageBoxW, PostQuitMessage, SetTimer, TranslateMessage, IDYES, MB_ICONERROR, MB_ICONINFORMATION,
    MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_YESNOCANCEL, MSG,
};

pub const TRAY_EXE: &str = "Tallystone Server.exe";
pub const CLI_EXE: &str = "tallystone-server.exe";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Tallystone Server";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TITLE: &str = "Tallystone Server";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

pub fn install_dir() -> PathBuf {
    local_appdata().join("Programs").join("Tallystone Server")
}

/// Where the background copy keeps its database.
pub fn data_dir() -> PathBuf {
    local_appdata().join("Tallystone Server")
}

/// True when this console belongs only to us, i.e. the program was opened by
/// double-clicking it rather than from a terminal.
pub fn launched_by_double_click() -> bool {
    let mut ids = [0u32; 4];
    unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) == 1 }
}

/// Whether this process runs from the install folder.
pub fn is_installed_copy() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|p| same_file(p, &install_dir()))).unwrap_or(false)
}

/// Whether this process is the windowed (tray) copy.
pub fn is_tray_copy() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(TRAY_EXE)))
        .unwrap_or(false)
}

pub fn message(text: &str, flags: u32) -> i32 {
    let (t, c) = (wide(text), wide(TITLE));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags | MB_SETFOREGROUND) }
}

pub fn error(text: &str) {
    message(text, MB_OK | MB_ICONERROR);
}

pub fn info(text: &str) {
    message(text, MB_OK | MB_ICONINFORMATION);
}

/// Ask what to do when someone double-clicks the downloaded program.
/// Some(true) = install, Some(false) = just run here, None = cancel.
pub fn ask_install() -> Option<bool> {
    let r = message(
        "Install Tallystone Server so it runs in the background?\n\n\
         It will start when you log in and sit in the system tray, where you can copy invite links. \
         No admin rights are needed.\n\n\
         Yes: install and start it\nNo: just run it in this window for now",
        MB_YESNOCANCEL | MB_ICONQUESTION,
    );
    match r {
        IDYES => Some(true),
        7 /* IDNO */ => Some(false),
        _ => None,
    }
}

pub fn autostart_enabled() -> bool {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    let mut size = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) == 0
    }
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    let rc = if on {
        let cmd = format!("\"{}\" tray", install_dir().join(TRAY_EXE).display());
        let data = wide(&cmd);
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
        }
    } else {
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr()) };
        if rc == 2 /* ERROR_FILE_NOT_FOUND */ { 0 } else { rc }
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("Could not change the startup setting (error {rc})"))
    }
}

/// Copy the program with its PE subsystem switched from console to windowed,
/// so this copy never opens a console window.
fn windowed_copy(src: &Path, dst: &Path) -> Result<(), String> {
    let mut b = std::fs::read(src).map_err(|e| e.to_string())?;
    make_windowed(&mut b)?;
    std::fs::write(dst, b).map_err(|e| format!("Could not write {}: {e}", dst.display()))
}

/// Switch a Windows program's PE subsystem from console to windowed.
pub fn make_windowed(b: &mut [u8]) -> Result<(), String> {
    let pe = b.get(0x3c..0x40).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize).ok_or("not a program")?;
    if b.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err("not a program".into());
    }
    let sub = pe + 24 + 68;
    if b.len() < sub + 2 {
        return Err("not a program".into());
    }
    b[sub..sub + 2].copy_from_slice(&2u16.to_le_bytes());
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

/// Stop a running background copy (only ours, by its program name).
pub fn stop_running() {
    let _ = Command::new("taskkill").args(["/IM", TRAY_EXE, "/F"]).creation_flags(CREATE_NO_WINDOW).output();
    std::thread::sleep(Duration::from_millis(600));
}

/// Install (or update) the background copy and start it.
/// `old_data` is a data folder to bring along if the new one is empty.
pub fn install(patch: ConfigPatch, old_data: Option<PathBuf>) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    stop_running();
    let cli = dir.join(CLI_EXE);
    if !same_file(&exe, &cli) {
        std::fs::copy(&exe, &cli).map_err(|e| format!("Could not copy the server: {e}"))?;
    }
    windowed_copy(&exe, &dir.join(TRAY_EXE))?;

    let data = data_dir();
    if let Some(old) = old_data.filter(|o| o.join("community.db").exists() && !same_file(o, &data)) {
        if !data.join("community.db").exists() {
            copy_dir(&old, &data).map_err(|e| format!("Could not move your existing community data: {e}"))?;
        }
    }
    tallystone_server::configure(&data, &patch)?;
    set_autostart(true)?;
    Command::new(dir.join(TRAY_EXE)).arg("tray").spawn().map_err(|e| format!("Installed, but could not start it: {e}"))?;
    Ok(dir)
}

pub fn uninstall() -> Result<String, String> {
    set_autostart(false)?;
    stop_running();
    let dir = install_dir();
    let _ = std::fs::remove_file(dir.join(TRAY_EXE));
    let exe = std::env::current_exe().ok();
    let cli = dir.join(CLI_EXE);
    let running_from_install = exe.as_deref().is_some_and(|e| same_file(e, &cli));
    if !running_from_install {
        let _ = std::fs::remove_file(&cli);
        let _ = std::fs::remove_dir(&dir);
    }
    let mut msg = format!(
        "Tallystone Server was removed from startup and stopped.\nYour community data is still in {}.",
        data_dir().display()
    );
    if running_from_install {
        msg.push_str(&format!("\nYou can delete {} now.", dir.display()));
    }
    Ok(msg)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn load_icon() -> Option<Icon> {
    let decoder = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../../icon.png")[..]));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    Icon::from_rgba(rgba, info.width, info.height).ok()
}

fn copy_text(text: &str) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).is_ok()
}

/// Run the server in the background with a tray icon. Never returns.
pub fn run_tray() -> ! {
    let name = wide("Local\\TallystoneServerTray");
    // A restart starts a new copy while this one exits; give it a moment to let go.
    let mut lock = std::ptr::null_mut();
    for _ in 0..20 {
        unsafe {
            lock = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS {
                break;
            }
            CloseHandle(lock);
            lock = std::ptr::null_mut();
        }
        if std::env::args().all(|a| a != "--restarted") {
            info("Tallystone Server is already running. Look for its icon in the system tray (you may need to click the ^ arrow).");
            std::process::exit(0);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    update::cleanup();
    tallystone_server::set_standalone(false);
    let data = data_dir();
    let Some(settings) = tallystone_server::config_for(&data) else {
        error(&format!("Tallystone Server couldn't open its data folder:\n{}", data.display()));
        std::process::exit(1);
    };
    let port = settings.port.unwrap_or(7420);
    let cfg = Config { data_dir: data.clone(), bind: format!("0.0.0.0:{port}"), name: None, public_url: settings.public_url.clone() };
    let running = match tallystone_server::start(&cfg) {
        Ok(r) => r,
        Err(e) => {
            error(&format!("Tallystone Server could not start:\n\n{e}"));
            std::process::exit(1);
        }
    };
    let port = running.port;
    let peer = if !settings.peer {
        None
    } else {
        match peer::start(&data, ([127, 0, 0, 1], port).into()) {
            Ok(p) => Some(p),
            Err(e) => {
                error(&format!("{e}\n\nThe server is running, but only web links will work."));
                None
            }
        }
    };
    // Lets the server panel show how to reach the API without port forwarding.
    let _ = tallystone_server::set_peer_id(&data, peer.as_ref().map(|p| p.id.as_str()));
    let links = Arc::new(Mutex::new(build_links(peer.as_ref().map(|p| p.id.as_str()), settings.public_url.as_deref(), port, false)));
    if settings.public_url.is_none() && settings.ip_lookup {
        let (links, id) = (links.clone(), peer.as_ref().map(|p| p.id.clone()));
        std::thread::spawn(move || {
            let full = build_links(id.as_deref(), None, port, true);
            if let Ok(mut l) = links.lock() {
                *l = full;
            }
        });
    }

    let (community, _) = tallystone_server::summary(&cfg).unwrap_or_default();
    let menu = Menu::new();
    let header = MenuItem::new(format!("{community} — port {port}"), false, None);
    let copy = MenuItem::new("Copy invite link", true, None);
    let copy_web = MenuItem::new("Copy web invite link (needs port forwarding)", true, None);
    let details = MenuItem::new("Server details…", true, None);
    let folder = MenuItem::new("Open data folder", true, None);
    let startup = CheckMenuItem::new("Start when I log in", true, autostart_enabled(), None);
    let quit = MenuItem::new("Quit", true, None);
    let _ = menu.append_items(&[
        &header,
        &PredefinedMenuItem::separator(),
        &copy,
        &copy_web,
        &details,
        &folder,
        &PredefinedMenuItem::separator(),
        &startup,
        &quit,
    ]);
    let ids = (copy.id().clone(), copy_web.id().clone(), details.id().clone(), folder.id().clone(), startup.id().clone(), quit.id().clone());
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(format!("Tallystone Server — {community}"))
        .with_icon(load_icon().unwrap_or_else(|| Icon::from_rgba(vec![120; 16 * 16 * 4], 16, 16).expect("icon")))
        .build();
    let _tray = match tray {
        Ok(t) => t,
        Err(e) => {
            error(&format!("Could not show the tray icon: {e}"));
            std::process::exit(1);
        }
    };

    let peer_ready = Arc::new(Mutex::new(None::<bool>));
    if let Some(p) = &peer {
        let (ready, check) = (peer_ready.clone(), p.online_checker());
        std::thread::spawn(move || {
            let ok = check(Duration::from_secs(20));
            if let Ok(mut r) = ready.lock() {
                *r = Some(ok);
            }
        });
    }
    update::spawn(settings.auto_update, |_| UPDATED.store(true, std::sync::atomic::Ordering::SeqCst));

    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let (copy_id, web_id, details_id, folder_id, startup_id, quit_id) = &ids;
        let l: Links = links.lock().map(|l| l.clone()).unwrap_or_default();
        if &e.id == copy_id || &e.id == web_id {
            let web = &e.id == web_id;
            if web && l.web.is_none() {
                info("No web link yet: this computer's public address couldn't be found (or the lookup is turned off). Use the regular invite link instead — it works without port forwarding.");
                return;
            }
            let (code, owner) = match tallystone_server::init(&cfg) {
                Ok(Some(code)) => (code, true),
                _ => match tallystone_server::create_invite(&cfg, "member", 1, Some(72)) {
                    Ok(c) => (c, false),
                    Err(e) => return error(&e),
                },
            };
            let link = if web { format!("{}/join/{code}", l.web.clone().unwrap_or_default()) } else { l.best(&code) };
            if !copy_text(&link) {
                return info(&format!("Couldn't use the clipboard. Here's the link:\n\n{link}"));
            }
            let mut msg = if owner {
                "Owner invite copied.\n\nOpen Tallystone, go to Settings → Community → Join a community, and paste it. You'll be the community's owner.".to_string()
            } else {
                "Invite link copied.\n\nSend it to one person. It works once and expires in 3 days. Admins can make more invites in the app (Settings → Community).".to_string()
            };
            if web {
                msg.push_str(&format!("\n\nThis web link only works if port {port} is forwarded to this computer on your router."));
                if l.web_needs_forwarding {
                    msg.push_str(" It isn't encrypted (plain HTTP), so prefer the regular invite link.");
                }
            }
            info(&msg);
        } else if &e.id == details_id {
            let reach = match peer_ready.lock().ok().and_then(|r| *r) {
                Some(true) => "Reachable from anywhere",
                Some(false) => "Couldn't reach the relay network yet (check the internet connection)",
                None if l.peer.is_some() => "Connecting…",
                None => "Peer-to-peer links are turned off",
            };
            let mut text = format!("Community: {community}\nStatus: {reach}\n\n");
            if let Some(p) = &l.peer {
                text.push_str(&format!("Peer address: {p}\n"));
            }
            if let Some(w) = &l.web {
                text.push_str(&format!("Web address: {w}{}\n", if l.web_needs_forwarding { " (needs port forwarding)" } else { "" }));
            }
            text.push_str(&format!("On this computer: {}\nData folder: {}", l.local, cfg.data_dir.display()));
            info(&text);
        } else if &e.id == folder_id {
            let _ = Command::new("explorer").arg(&cfg.data_dir).spawn();
        } else if &e.id == startup_id {
            if let Err(err) = set_autostart(!autostart_enabled()) {
                error(&err);
            }
        } else if &e.id == quit_id {
            unsafe { PostQuitMessage(0) };
        }
    })));

    // A once-a-second timer lets the loop notice restart requests and updates.
    let mut restart = false;
    unsafe {
        SetTimer(std::ptr::null_mut(), 0, 1000, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if tallystone_server::take_restart() || UPDATED.load(std::sync::atomic::Ordering::SeqCst) {
                restart = true;
                break;
            }
        }
    }
    drop(_tray);
    if let Some(p) = peer {
        p.close();
    }
    running.stop();
    if restart {
        unsafe { CloseHandle(lock) };
        let _ = Command::new(std::env::current_exe().unwrap_or_else(|_| install_dir().join(TRAY_EXE))).args(["tray", "--restarted"]).spawn();
    }
    std::process::exit(0);
}
