use crate::db::{self, clean, Db};
use crate::error::{bad, AppResult};
use crate::models::*;
use crate::ops::{self, CardPatch};
use rusqlite::{params, OptionalExtension};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

// ---------- Lists ----------

#[tauri::command]
pub fn create_list(db: State<'_, Db>, board_id: i64, name: String) -> AppResult<i64> {
    let name = clean(&name)?;
    let conn = db.conn()?;
    let pos = db::next_position(&conn, "lists", "board_id", board_id)?;
    conn.execute("INSERT INTO lists (board_id, name, position) VALUES (?1, ?2, ?3)", params![board_id, name, pos])?;
    let id = conn.last_insert_rowid();
    db::log(&conn, board_id, None, &format!("added list \"{name}\""))?;
    Ok(id)
}

#[tauri::command]
pub fn rename_list(db: State<'_, Db>, id: i64, name: String) -> AppResult<()> {
    let name = clean(&name)?;
    let conn = db.conn()?;
    let (board_id, old): (i64, String) =
        conn.query_row("SELECT board_id, name FROM lists WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if old == name {
        return Ok(());
    }
    conn.execute("UPDATE lists SET name = ?1 WHERE id = ?2", params![name, id])?;
    db::log(&conn, board_id, None, &format!("renamed list \"{old}\" to \"{name}\""))?;
    Ok(())
}

#[tauri::command]
pub fn update_list(db: State<'_, Db>, id: i64, wip_limit: i64, color: String, is_done: bool) -> AppResult<()> {
    db.conn()?.execute(
        "UPDATE lists SET wip_limit = ?1, color = ?2, is_done = ?3 WHERE id = ?4",
        params![wip_limit.max(0), color, is_done, id],
    )?;
    Ok(())
}

#[tauri::command]
pub fn move_list(db: State<'_, Db>, id: i64, index: usize) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let board_id = db::board_of_list(&tx, id)?;
    let mut ids = db::ids(&tx, "SELECT id FROM lists WHERE board_id = ?1 AND id != ?2 AND archived = 0 ORDER BY position", params![board_id, id])?;
    ids.insert(index.min(ids.len()), id);
    db::reindex(&tx, "lists", &ids)?;
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn archive_list(db: State<'_, Db>, id: i64, archived: bool) -> AppResult<()> {
    let conn = db.conn()?;
    let (board_id, name): (i64, String) =
        conn.query_row("SELECT board_id, name FROM lists WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let pos = if archived { 0 } else { db::next_position(&conn, "lists", "board_id", board_id)? };
    conn.execute(
        "UPDATE lists SET archived = ?1, position = CASE WHEN ?1 THEN position ELSE ?2 END WHERE id = ?3",
        params![archived, pos, id],
    )?;
    db::log(&conn, board_id, None, &format!("{} list \"{name}\"", if archived { "archived" } else { "restored" }))?;
    Ok(())
}

#[tauri::command]
pub fn list_archived_lists(db: State<'_, Db>, board_id: i64) -> AppResult<Vec<List>> {
    crate::commands::workspace::board_lists(&*db.conn()?, board_id, true)
}

/// Sort a list's cards permanently.
#[tauri::command]
pub fn sort_list(db: State<'_, Db>, id: i64, by: String) -> AppResult<()> {
    let order = match by.as_str() {
        "priority" => "priority DESC, position",
        "due" => "due_date IS NULL, due_date, position",
        "title" => "title COLLATE NOCASE, position",
        "created" => "created_at DESC",
        "oldest" => "created_at",
        _ => return Err(bad("Unknown sort")),
    };
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let ids = db::ids(&tx, &format!("SELECT id FROM cards WHERE list_id = ?1 AND archived = 0 ORDER BY {order}"), [id])?;
    db::reindex(&tx, "cards", &ids)?;
    tx.commit()?;
    Ok(())
}

/// Move every open card of a list to another list.
#[tauri::command]
pub fn move_all_cards(db: State<'_, Db>, from: i64, to: i64) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    for id in db::ids(&tx, "SELECT id FROM cards WHERE list_id = ?1 AND archived = 0 ORDER BY position", [from])? {
        ops::move_card(&tx, id, to, None)?;
    }
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn delete_list(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    let (board_id, name): (i64, String) =
        conn.query_row("SELECT board_id, name FROM lists WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    db::remove_attachment_files(&conn, "a.card_id IN (SELECT id FROM cards WHERE list_id = ?1)", [id])?;
    conn.execute("DELETE FROM lists WHERE id = ?1", [id])?;
    db::log(&conn, board_id, None, &format!("deleted list \"{name}\""))?;
    Ok(())
}

// ---------- Cards ----------

#[tauri::command]
pub fn create_card(db: State<'_, Db>, list_id: i64, title: String, top: Option<bool>, patch: Option<CardPatch>) -> AppResult<Card> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let mut card = ops::create_card(&tx, list_id, &title, top.unwrap_or(false))?;
    if let Some(p) = patch {
        card = ops::update_card(&tx, card.id, p)?;
    }
    tx.commit()?;
    Ok(card)
}

/// The board a list belongs to (None if the list is gone or archived).
#[tauri::command]
pub fn board_of_list(db: State<'_, Db>, list_id: i64) -> AppResult<Option<i64>> {
    Ok(db
        .conn()?
        .query_row(
            "SELECT l.board_id FROM lists l JOIN boards b ON b.id = l.board_id WHERE l.id = ?1 AND l.archived = 0 AND b.archived = 0",
            [list_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Undo "mark complete", including the next occurrence a recurring card scheduled.
#[tauri::command]
pub fn uncomplete_card(db: State<'_, Db>, id: i64) -> AppResult<Card> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let card = ops::uncomplete_card(&tx, id)?;
    tx.commit()?;
    Ok(card)
}

#[tauri::command]
pub fn update_card(db: State<'_, Db>, id: i64, patch: CardPatch) -> AppResult<Card> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let card = ops::update_card(&tx, id, patch)?;
    tx.commit()?;
    Ok(card)
}

#[tauri::command]
pub fn move_card(db: State<'_, Db>, id: i64, list_id: i64, index: usize) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    ops::move_card(&tx, id, list_id, Some(index))?;
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn duplicate_card(db: State<'_, Db>, id: i64) -> AppResult<i64> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let src = db::get_card(&tx, id)?;
    let t = db::now();
    let title = format!("{} (copy)", src.title);
    tx.execute(
        "INSERT INTO cards (list_id, title, description, priority, due_date, start_date, completed, completed_at, estimate, recurrence, milestone_id, position, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        params![src.list_id, title, src.description, src.priority, src.due_date, src.start_date, src.completed, src.completed_at, src.estimate, src.recurrence, src.milestone_id, src.position, t],
    )?;
    let new_id = tx.last_insert_rowid();
    ops::copy_card_relations(&tx, id, new_id, true)?;
    let mut ids = db::ids(
        &tx,
        "SELECT id FROM cards WHERE list_id = ?1 AND id != ?2 AND archived = 0 ORDER BY position",
        params![src.list_id, new_id],
    )?;
    let at = ids.iter().position(|x| *x == id).map(|p| p + 1).unwrap_or(ids.len());
    ids.insert(at, new_id);
    db::reindex(&tx, "cards", &ids)?;
    db::log(&tx, src.board_id, Some(new_id), &format!("duplicated \"{}\"", src.title))?;
    tx.commit()?;
    Ok(new_id)
}

#[tauri::command]
pub fn archive_card(db: State<'_, Db>, id: i64, archived: bool) -> AppResult<()> {
    ops::archive_card(&*db.conn()?, id, archived)
}

#[tauri::command]
pub fn list_archived_cards(db: State<'_, Db>, board_id: i64) -> AppResult<Vec<Card>> {
    db::query_cards(&*db.conn()?, "l.board_id = ?1 AND c.archived = 1", [board_id])
}

#[tauri::command]
pub fn delete_card(db: State<'_, Db>, id: i64) -> AppResult<()> {
    ops::delete_card(&*db.conn()?, id)
}

#[tauri::command]
pub fn get_card(db: State<'_, Db>, id: i64) -> AppResult<Card> {
    db::get_card(&*db.conn()?, id)
}

#[tauri::command]
pub fn get_card_detail(db: State<'_, Db>, id: i64) -> AppResult<CardDetail> {
    let conn = db.conn()?;
    let card = db::get_card(&conn, id)?;
    let list_name: String = conn.query_row("SELECT name FROM lists WHERE id = ?1", [card.list_id], |r| r.get(0))?;
    let mut stmt = conn.prepare("SELECT id, card_id, parent_id, text, done, position FROM checklist_items WHERE card_id = ?1 ORDER BY position, id")?;
    let checklist = stmt
        .query_map([id], |r| {
            Ok(ChecklistItem { id: r.get(0)?, card_id: r.get(1)?, parent_id: r.get(2)?, text: r.get(3)?, done: r.get(4)?, position: r.get(5)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare("SELECT id, card_id, name, path, size, created_at FROM attachments WHERE card_id = ?1 ORDER BY created_at")?;
    let attachments = stmt
        .query_map([id], |r| {
            Ok(Attachment { id: r.get(0)?, card_id: r.get(1)?, name: r.get(2)?, path: r.get(3)?, size: r.get(4)?, created_at: r.get(5)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {} FROM activity WHERE card_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 50",
        Activity::COLS
    ))?;
    let activity = stmt.query_map([id], Activity::from_row)?.collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare("SELECT id, card_id, member_id, body, created_at, updated_at, parent_id FROM comments WHERE card_id = ?1 ORDER BY created_at DESC")?;
    let mut comments = stmt
        .query_map([id], |r| {
            Ok(Comment {
                id: r.get(0)?,
                card_id: r.get(1)?,
                member_id: r.get(2)?,
                body: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
                parent_id: r.get(6)?,
                reactions: vec![],
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT r.comment_id, r.emoji, r.member_id FROM comment_reactions r JOIN comments m ON m.id = r.comment_id WHERE m.card_id = ?1 ORDER BY r.id",
    )?;
    let rows = stmt.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?)))?.collect::<Result<Vec<_>, _>>()?;
    for (cid, emoji, member) in rows {
        if let Some(c) = comments.iter_mut().find(|c| c.id == cid) {
            match c.reactions.iter_mut().find(|x| x.emoji == emoji) {
                Some(x) => x.member_ids.extend(member),
                None => c.reactions.push(Reaction { emoji, member_ids: member.into_iter().collect() }),
            }
        }
    }
    let mut stmt = conn.prepare("SELECT id, card_id, member_id, started_at, ended_at, note FROM time_entries WHERE card_id = ?1 ORDER BY started_at DESC")?;
    let time_entries = stmt
        .query_map([id], |r| {
            Ok(TimeEntry { id: r.get(0)?, card_id: r.get(1)?, member_id: r.get(2)?, started_at: r.get(3)?, ended_at: r.get(4)?, note: r.get(5)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let blocked_by = db::card_refs(&conn, "SELECT depends_on_id FROM card_dependencies WHERE card_id = ?1", [id])?;
    let blocking = db::card_refs(&conn, "SELECT card_id FROM card_dependencies WHERE depends_on_id = ?1", [id])?;
    let links = db::card_refs(&conn, "SELECT b_id FROM card_links WHERE a_id = ?1 UNION SELECT a_id FROM card_links WHERE b_id = ?1", [id])?;
    Ok(CardDetail { card, list_name, checklist, attachments, activity, comments, time_entries, blocked_by, blocking, links })
}

// ---------- Labels ----------

#[tauri::command]
pub fn create_label(db: State<'_, Db>, board_id: i64, name: String, color: String) -> AppResult<Label> {
    let conn = db.conn()?;
    let name = name.trim().to_string();
    conn.execute("INSERT INTO labels (board_id, name, color) VALUES (?1, ?2, ?3)", params![board_id, name, color])?;
    Ok(Label { id: conn.last_insert_rowid(), board_id, name, color })
}

#[tauri::command]
pub fn update_label(db: State<'_, Db>, id: i64, name: String, color: String) -> AppResult<()> {
    db.conn()?.execute("UPDATE labels SET name = ?1, color = ?2 WHERE id = ?3", params![name.trim(), color, id])?;
    Ok(())
}

#[tauri::command]
pub fn delete_label(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM labels WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn toggle_card_label(db: State<'_, Db>, card_id: i64, label_id: i64) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let has: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM card_labels WHERE card_id = ?1 AND label_id = ?2)", params![card_id, label_id], |r| r.get(0))?;
    ops::set_label(&tx, card_id, label_id, !has)?;
    tx.commit()?;
    Ok(())
}

// ---------- Checklist / subtasks ----------

#[tauri::command]
pub fn add_checklist_item(db: State<'_, Db>, card_id: i64, text: String, parent_id: Option<i64>) -> AppResult<i64> {
    ops::add_checklist_item(&*db.conn()?, card_id, parent_id, &text)
}

#[tauri::command]
pub fn update_checklist_item(db: State<'_, Db>, id: i64, text: Option<String>, done: Option<bool>) -> AppResult<()> {
    let conn = db.conn()?;
    if let Some(t) = text {
        conn.execute("UPDATE checklist_items SET text = ?1 WHERE id = ?2", params![clean(&t)?, id])?;
    }
    if let Some(d) = done {
        // Completing a parent completes its subtasks too.
        conn.execute(
            "WITH RECURSIVE tree(id) AS (SELECT ?1 UNION ALL SELECT c.id FROM checklist_items c JOIN tree t ON c.parent_id = t.id) \
             UPDATE checklist_items SET done = ?2 WHERE id IN tree AND (?2 = 1 OR id = ?1)",
            params![id, d],
        )?;
        if d {
            let (card_id, text): (i64, String) =
                conn.query_row("SELECT card_id, text FROM checklist_items WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let board_id = db::board_of_card(&conn, card_id)?;
            db::log(&conn, board_id, Some(card_id), &format!("completed \"{text}\""))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn delete_checklist_item(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM checklist_items WHERE id = ?1", [id])?;
    Ok(())
}

/// Turn a checklist item into a standalone card in the same list, linked to the original.
#[tauri::command]
pub fn convert_checklist_item(db: State<'_, Db>, id: i64) -> AppResult<i64> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let (card_id, text): (i64, String) = tx.query_row("SELECT card_id, text FROM checklist_items WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let list_id: i64 = tx.query_row("SELECT list_id FROM cards WHERE id = ?1", [card_id], |r| r.get(0))?;
    let card = ops::create_card(&tx, list_id, &text, false)?;
    tx.execute("INSERT OR IGNORE INTO card_links (a_id, b_id) VALUES (?1, ?2)", params![card_id, card.id])?;
    tx.execute("DELETE FROM checklist_items WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(card.id)
}

// ---------- Attachments ----------

#[tauri::command]
pub fn add_attachment(app: AppHandle, db: State<'_, Db>, card_id: i64, source: String) -> AppResult<()> {
    let src = std::path::PathBuf::from(&source);
    let meta = std::fs::metadata(&src)?;
    if !meta.is_file() {
        return Err(bad("Only files can be attached"));
    }
    let name = src.file_name().map(|n| n.to_string_lossy().to_string()).ok_or_else(|| bad("Invalid file name"))?;
    let dir = crate::data_dir(&app)?.join("attachments").join(card_id.to_string());
    std::fs::create_dir_all(&dir)?;
    let t = db::now();
    let dest = dir.join(format!("{t}_{name}"));
    std::fs::copy(&src, &dest)?;
    // Content id so shared boards can transfer the file (large files stay local only).
    let (blob, mime) = if meta.len() as usize <= crate::blobs::MAX_BLOB {
        let bytes = std::fs::read(&dest)?;
        (crate::blobs::hash(&bytes), crate::blobs::mime_of(&bytes).to_string())
    } else {
        (String::new(), String::new())
    };
    let conn = db.conn()?;
    let board_id = db::board_of_card(&conn, card_id)?;
    conn.execute(
        "INSERT INTO attachments (card_id, name, path, size, created_at, blob, mime) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![card_id, name, dest.to_string_lossy(), meta.len() as i64, t, blob, mime],
    )?;
    let attachment_id = conn.last_insert_rowid();
    db::log(&conn, board_id, Some(card_id), &format!("attached {name}"))?;
    // Like Trello: the first picture on a card becomes its cover.
    // By file name, the same rule the card window uses to show pictures.
    let is_image = IMAGE_EXT.iter().any(|e| name.to_lowercase().ends_with(e));
    if is_image {
        conn.execute("UPDATE cards SET cover = ?1, updated_at = ?2 WHERE id = ?3 AND cover = ''", params![format!("image:{attachment_id}"), db::now(), card_id])?;
    }
    Ok(())
}

const IMAGE_EXT: [&str; 6] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"];

/// File types that open in a viewer or editor without running anything. Everything
/// else (programs, scripts, shortcuts, web pages, macro documents...) isn't opened directly.
const SAFE_EXT: [&str; 41] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "tif", "tiff", "pdf", "txt", "md", "csv", "tsv", "log", "json", "rtf", "docx", "xlsx", "pptx",
    "odt", "ods", "odp", "mp3", "wav", "flac", "ogg", "m4a", "mp4", "mov", "webm", "mkv", "avi", "zip", "7z", "rar", "gz", "psd", "ai", "epub", "ics",
];

fn opens_safely(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| SAFE_EXT.contains(&ext.to_lowercase().as_str()))
}

/// A shared file's name, made safe to use and honest to look at: no path characters, no
/// invisible characters that reorder text (they can make `fdp.exe` read as `exe.pdf`),
/// and no trailing dots or spaces (Windows drops them, changing the file type).
fn safe_file_name(name: &str) -> String {
    let hidden = |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{061C}');
    let s: String = name.chars().filter(|c| !hidden(*c)).map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    if s.is_empty() { "file".into() } else { s.into() }
}

/// Tell Windows the file came from elsewhere, so SmartScreen and Office's Protected
/// View check it like any download. Drives without this feature just ignore it.
fn mark_downloaded(path: &std::path::Path) {
    if cfg!(windows) {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

#[cfg(test)]
mod attachment_tests {
    use super::*;

    #[test]
    fn programs_are_not_opened() {
        for n in ["Photo.PNG", "report.final.pdf", "notes.txt"] {
            assert!(opens_safely(&safe_file_name(n)), "{n}");
        }
        for n in ["Invoice.pdf.exe", "a.lnk", "a.bat", "a.js", "a.html", "a.svg", "a.docm", "a.url", "setup", "a.exe.", "a.exe .", "a.pdf:x.exe", "\u{202E}fdp.exe", ".."] {
            assert!(!opens_safely(&safe_file_name(n)), "{n}");
        }
        assert_eq!(safe_file_name("..\\..\\a.pdf"), ".._.._a.pdf");
        assert_eq!(safe_file_name(".."), "file");
    }

    #[cfg(windows)]
    #[test]
    fn shared_files_are_marked_as_downloads() {
        let p = std::env::temp_dir().join(format!("ts-motw-{}.txt", std::process::id()));
        std::fs::write(&p, "hi").unwrap();
        mark_downloaded(&p);
        let mut s = p.as_os_str().to_owned();
        s.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(s).unwrap().contains("ZoneId=3"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "hi");
        let _ = std::fs::remove_file(p);
    }
}

#[tauri::command]
pub fn open_attachment(app: AppHandle, db: State<'_, Db>, id: i64) -> AppResult<()> {
    let (path, name, own) = {
        let conn = db.conn()?;
        let (path, name): (String, String) = conn.query_row("SELECT path, name FROM attachments WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let own = db::own_file(&conn, &path);
        (path, name, own)
    };
    if path.is_empty() {
        return Err(bad("This file is still downloading from the community. Try again in a moment."));
    }
    let p = std::path::Path::new(&path);
    if !own || !p.exists() {
        return Err(bad("Attachment file is missing"));
    }
    // Files from a community are stored by content id; open a copy under the real name.
    // Someone else chose both the file and its name, so treat it like a download.
    let open = if p.parent().and_then(|d| d.file_name()).is_some_and(|n| n == "blobs") {
        let dir = std::env::temp_dir().join("tallystone-files").join(p.file_name().unwrap_or_default());
        std::fs::create_dir_all(&dir)?;
        let safe = safe_file_name(&name);
        let dest = dir.join(&safe);
        if !dest.exists() {
            std::fs::copy(p, &dest)?;
        }
        mark_downloaded(&dest);
        if !opens_safely(&safe) {
            app.opener().reveal_item_in_dir(&dest).map_err(|e| bad(e.to_string()))?;
            return Err(bad(format!("\"{safe}\" could run code, so it's shown in its folder instead of opened. Only open it if you trust who shared it.")));
        }
        dest.to_string_lossy().to_string()
    } else {
        path
    };
    app.opener().open_path(open, None::<&str>).map_err(|e| bad(e.to_string()))
}

#[tauri::command]
pub fn delete_attachment(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    db::remove_attachment_files(&conn, "a.id = ?1", [id])?;
    let card: Option<i64> = conn.query_row("SELECT card_id FROM cards c JOIN attachments a ON a.card_id = c.id WHERE a.id = ?1 AND c.cover = ?2", params![id, format!("image:{id}")], |r| r.get(0)).optional()?;
    conn.execute("DELETE FROM attachments WHERE id = ?1", [id])?;
    // The cover was this picture: use the card's next picture, if any.
    if let Some(card) = card {
        let next: Option<i64> = conn
            .query_row(
                "SELECT id FROM attachments WHERE card_id = ?1 AND (lower(name) GLOB '*.png' OR lower(name) GLOB '*.jpg' OR lower(name) GLOB '*.jpeg' OR lower(name) GLOB '*.gif' OR lower(name) GLOB '*.webp' OR lower(name) GLOB '*.bmp') ORDER BY created_at, id LIMIT 1",
                [card],
                |r| r.get(0),
            )
            .optional()?;
        let cover = next.map(|n| format!("image:{n}")).unwrap_or_default();
        conn.execute("UPDATE cards SET cover = ?1, updated_at = ?2 WHERE id = ?3", params![cover, db::now(), card])?;
    }
    Ok(())
}
