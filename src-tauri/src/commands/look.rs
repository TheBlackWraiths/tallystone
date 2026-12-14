//! Board look and card extras: wallpaper, label style, aging, swimlanes, covers, templates.
use crate::blobs;
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use crate::ops;
use rusqlite::params;
use tauri::{AppHandle, State};

/// Set (data URL) or clear ("") a board's wallpaper.
#[tauri::command]
pub fn set_board_wallpaper(app: AppHandle, db: State<'_, Db>, board_id: i64, image: String) -> AppResult<String> {
    let hash = if image.is_empty() {
        String::new()
    } else {
        let bytes = blobs::from_data_url(&image)?;
        if !blobs::mime_of(&bytes).starts_with("image/") {
            return Err(bad("Wallpapers must be a JPEG, PNG, WebP or GIF image"));
        }
        blobs::save(&app, &bytes)?
    };
    db.conn()?.execute("UPDATE boards SET wallpaper = ?1, updated_at = ?2 WHERE id = ?3", params![hash, db::now(), board_id])?;
    Ok(hash)
}

/// A stored file as a data URL (for wallpapers and synced images).
#[tauri::command]
pub fn get_blob(app: AppHandle, hash: String) -> AppResult<String> {
    Ok(blobs::data_url(&blobs::read(&app, &hash)?))
}

#[tauri::command]
pub fn update_board_display(db: State<'_, Db>, board_id: i64, label_style: String, card_aging: bool, swimlanes: String) -> AppResult<()> {
    if !["subtle", "solid"].contains(&label_style.as_str()) {
        return Err(bad("Unknown label style"));
    }
    if !["", "member", "priority", "label"].contains(&swimlanes.as_str()) {
        return Err(bad("Unknown swimlane grouping"));
    }
    db.conn()?.execute(
        "UPDATE boards SET label_style = ?1, card_aging = ?2, swimlanes = ?3, updated_at = ?4 WHERE id = ?5",
        params![label_style, card_aging, swimlanes, db::now(), board_id],
    )?;
    Ok(())
}

/// Cover: a color name, "image:<attachment id>", or "" for none.
#[tauri::command]
pub fn set_card_cover(db: State<'_, Db>, card_id: i64, cover: String) -> AppResult<()> {
    let conn = db.conn()?;
    if let Some(id) = cover.strip_prefix("image:") {
        let id: i64 = id.parse().map_err(|_| bad("Invalid attachment"))?;
        let ok: bool = conn.query_row("SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1 AND card_id = ?2", [id, card_id], |r| r.get(0))?;
        if !ok {
            return Err(bad("That image isn't attached to this card"));
        }
    }
    conn.execute("UPDATE cards SET cover = ?1, updated_at = ?2 WHERE id = ?3", params![cover, db::now(), card_id])?;
    Ok(())
}

#[tauri::command]
pub fn set_card_template(db: State<'_, Db>, card_id: i64, is_template: bool) -> AppResult<()> {
    db.conn()?.execute("UPDATE cards SET is_template = ?1, updated_at = ?2 WHERE id = ?3", params![is_template, db::now(), card_id])?;
    Ok(())
}

/// Create a regular card from a template card, at the bottom (or top) of a list.
#[tauri::command]
pub fn create_from_template(db: State<'_, Db>, template_id: i64, list_id: i64, top: bool) -> AppResult<i64> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let src = db::get_card(&tx, template_id)?;
    let t = db::now();
    tx.execute(
        "INSERT INTO cards (list_id, title, description, priority, estimate, recurrence, milestone_id, cover, position, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1000000, ?9, ?9)",
        params![list_id, src.title, src.description, src.priority, src.estimate, src.recurrence, src.milestone_id,
            if src.cover.starts_with("image:") { String::new() } else { src.cover.clone() }, t],
    )?;
    let id = tx.last_insert_rowid();
    ops::copy_card_relations(&tx, template_id, id, false)?;
    let mut ids = db::ids(&tx, "SELECT id FROM cards WHERE list_id = ?1 AND id != ?2 AND archived = 0 ORDER BY position", params![list_id, id])?;
    if top {
        ids.insert(0, id);
    } else {
        ids.push(id);
    }
    db::reindex(&tx, "cards", &ids)?;
    db::log(&tx, src.board_id, Some(id), &format!("created \"{}\" from a template", src.title))?;
    tx.commit()?;
    Ok(id)
}

/// An image attachment as a data URL (for card covers).
#[tauri::command]
pub fn attachment_image(db: State<'_, Db>, id: i64) -> AppResult<String> {
    let path: String = db.conn()?.query_row("SELECT path FROM attachments WHERE id = ?1", [id], |r| r.get(0))?;
    let meta = std::fs::metadata(&path).map_err(|_| bad("Attachment file is missing"))?;
    if meta.len() > blobs::MAX_BLOB as u64 {
        return Err(bad("Image is too large to preview"));
    }
    let bytes = std::fs::read(&path)?;
    if !blobs::mime_of(&bytes).starts_with("image/") {
        return Err(bad("Not an image"));
    }
    Ok(blobs::data_url(&bytes))
}
