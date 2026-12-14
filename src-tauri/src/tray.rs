//! System tray icon and the global quick-add shortcut.
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Default shortcut; can be changed in Settings (meta `quickAddShortcut`).
pub const DEFAULT_SHORTCUT: &str = "CommandOrControl+Alt+N";

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Bring the window forward and open the quick-add dialog.
pub fn quick_add(app: &AppHandle) {
    show(app);
    let _ = app.emit("quick-add", ());
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let add = MenuItem::with_id(app, "quick-add", "Quick add card…", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open Tallystone", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&add, &open, &PredefinedMenuItem::separator(app)?, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Tallystone")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "quick-add" => quick_add(app),
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Register (or re-register) the quick-add shortcut. Returns an error message if
/// the combination is invalid or already taken by another program.
pub fn register_shortcut(app: &AppHandle, accel: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    if accel.trim().is_empty() {
        return Ok(());
    }
    let sc: Shortcut = accel.parse().map_err(|_| format!("\"{accel}\" isn't a valid shortcut"))?;
    gs.on_shortcut(sc, |app, _, e| {
        if e.state() == ShortcutState::Pressed {
            quick_add(app);
        }
    })
    .map_err(|_| format!("{accel} is already used by another program"))
}

#[tauri::command]
pub fn set_quick_add_shortcut(app: AppHandle, db: tauri::State<'_, crate::db::Db>, shortcut: String) -> crate::error::AppResult<()> {
    register_shortcut(&app, &shortcut).map_err(crate::error::bad)?;
    crate::sync::set_meta(&*db.conn()?, "quickAddShortcut", &shortcut)?;
    Ok(())
}

#[tauri::command]
pub fn get_quick_add_shortcut(db: tauri::State<'_, crate::db::Db>) -> crate::error::AppResult<String> {
    Ok(crate::sync::meta(&*db.conn()?, "quickAddShortcut").unwrap_or_else(|| DEFAULT_SHORTCUT.into()))
}
