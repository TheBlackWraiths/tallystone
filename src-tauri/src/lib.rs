mod api;
mod automation;
mod blobs;
mod commands;
mod db;
mod digest;
mod error;
mod models;
mod ops;
mod sync;
mod tray;
mod tunnel;
mod uninstall;
mod webhooks;

use api::*;
use automation::*;
use commands::{analytics::*, board::*, data::*, dev::*, extras::*, goals::*, look::*, people::*, workspace::*};
use std::sync::Mutex;
use tauri::Manager;
use sync::*;
use webhooks::*;

/// The app was called "Slate Boards" before; copy its data folder on first launch.
/// The old folder is left in place so nothing is lost.
fn migrate_legacy_data(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let legacy = dir.parent()?.join("com.slateboards.app");
    if dir.join("data.db").exists() || !legacy.join("data.db").exists() {
        return None;
    }
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy(&entry.path(), &target)?;
            } else {
                std::fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }
    match copy(&legacy, dir) {
        Ok(()) => Some(legacy),
        Err(e) => {
            eprintln!("could not copy data from {}: {e}", legacy.display());
            let _ = std::fs::remove_file(dir.join("data.db"));
            None
        }
    }
}

/// Where the database, attachments and backups live.
/// TALLYSTONE_DATA_DIR runs a separate copy (testing, portable use).
pub fn data_dir<R: tauri::Runtime, M: tauri::Manager<R>>(app: &M) -> tauri::Result<std::path::PathBuf> {
    match std::env::var_os("TALLYSTONE_DATA_DIR") {
        Some(d) => Ok(std::path::PathBuf::from(d)),
        None => app.path().app_data_dir(),
    }
}

pub fn run() {
    let ctx = tauri::generate_context!();
    if uninstall::requested() {
        return uninstall::run(ctx);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let dir = data_dir(app)?;
            let migrated_from = if std::env::var_os("TALLYSTONE_DATA_DIR").is_some() { None } else { migrate_legacy_data(&dir) };
            std::fs::create_dir_all(&dir)?;
            sync::install_crash_hook(dir.join("crash.txt"));
            let path = dir.join("data.db");
            let mut conn = db::open(&path)?;
            sync::install_change_hook(&mut conn);
            if let Some(old) = migrated_from {
                // Attachment paths are absolute; point them at the copied files.
                let (old, new) = (old.to_string_lossy().to_string(), dir.to_string_lossy().to_string());
                let _ = conn.execute("UPDATE attachments SET path = replace(path, ?1, ?2)", [&old, &new]);
            }
            digest::start(path.clone());
            let _ = webhooks::DB_PATH.set(path);
            if let Err(e) = commands::data::auto_backup(app.handle(), &conn) {
                eprintln!("auto backup failed: {e}");
            }
            api::autostart(&conn);
            let shortcut = sync::meta(&conn, "quickAddShortcut").unwrap_or_else(|| tray::DEFAULT_SHORTCUT.into());
            app.manage(db::Db(Mutex::new(conn)));
            if let Err(e) = tray::setup(app.handle()) {
                eprintln!("tray icon unavailable: {e}");
            }
            if let Err(e) = tray::register_shortcut(app.handle(), &shortcut) {
                eprintln!("quick-add shortcut: {e}");
            }
            sync::start_loop(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // board look, covers, templates
            set_board_wallpaper, get_blob, update_board_display, set_card_cover, set_card_template, create_from_template, attachment_image,
            digest::get_digest, digest::save_digest, digest::send_digest_now, digest::preview_digest,
            reply_comment, toggle_reaction, sync::community_presence, sync::community_activity, sync::community_select, sync::community_add, sync::community_extra, sync::community_mobile_link,
            sync::discord_register, sync::get_crash_reports, sync::set_crash_reports, sync::card_code, sync::board_list_uids, sync::community_board_access, sync::community_set_board_access,
            sync::community_modlog, sync::community_settings, sync::community_set_approval, sync::community_pending, sync::community_review_join,
            set_card_reminder, snooze_card, export_ics, tray::set_quick_add_shortcut, tray::get_quick_add_shortcut,
            list_goals, save_goal, delete_goal, save_key_result, set_key_result_value, delete_key_result, toggle_key_result_card,
            // workspaces & boards
            list_workspaces, create_workspace, rename_workspace, update_workspace, toggle_star_workspace, delete_workspace,
            list_boards, create_board, update_board, update_board_layout, toggle_star_board, archive_board, duplicate_board,
            delete_board, get_board_data, list_board_activity,
            // search
            search, advanced_search, list_saved_searches, save_search, delete_saved_search,
            // templates & settings
            list_templates, save_board_as_template, delete_template, get_settings, set_setting,
            // lists
            create_list, rename_list, update_list, move_list, archive_list, list_archived_lists, sort_list, move_all_cards, delete_list,
            // cards
            create_card, update_card, uncomplete_card, board_of_list, move_card, duplicate_card, archive_card, list_archived_cards, delete_card, get_card, get_card_detail,
            create_label, update_label, delete_label, toggle_card_label,
            add_checklist_item, update_checklist_item, delete_checklist_item, convert_checklist_item,
            add_attachment, open_attachment, delete_attachment,
            // card extras
            add_comment, update_comment, delete_comment, toggle_card_member, add_dependency, remove_dependency,
            add_card_link, remove_card_link, find_cards, save_custom_field, delete_custom_field, set_field_value,
            start_timer, stop_timer, running_timer, add_time_entry, delete_time_entry, save_milestone, delete_milestone,
            // people & productivity
            list_members, save_member, delete_member, list_workspace_members, set_workspace_role,
            list_notifications, mark_notifications_read, clear_notifications, check_reminders,
            my_tasks, upcoming_tasks, list_plan, plan_add, plan_remove, plan_reorder, plan_carry_over,
            // automation & bulk
            list_automations, save_automation, toggle_automation, delete_automation, run_automation, list_automation_runs,
            bulk_update_cards, bulk_delete_cards,
            // analytics
            get_analytics,
            // data
            create_backup, list_backups, restore_backup, delete_backup, open_data_folder, export_all, import_all,
            export_board, import_board, export_board_csv,
            // integrations
            list_webhooks, save_webhook, delete_webhook, test_webhook, list_webhook_deliveries, preview_webhook, api_status, set_api_enabled, regenerate_api_token,
            // dev
            seed_demo_data, clear_demo_data,
            // community sync
            community_status, community_connect, community_disconnect, community_share_board, community_unlink_board,
            sync::community_share_workspace, sync::community_unshare_workspace, sync::community_server_download, sync::community_create_board,
            community_remote_boards, community_join_board, community_sync_now, community_members, community_set_role,
            community_remove_member, community_ban_member, community_bans, community_unban, community_rename, community_create_invite, community_invites, community_revoke_invite,
            community_host_start, community_host_stop, community_set_public_url, save_profile, community_set_name,
            community_host_reachable,
        ])
        .run(ctx)
        .expect("error while running application");
}
