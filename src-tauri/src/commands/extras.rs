//! Card extras: comments, assignees, dependencies, links, custom fields, time tracking, milestones.
use crate::db::{self, clean, Db};
use crate::error::{bad, AppResult};
use crate::models::*;
use crate::ops;
use rusqlite::{params, OptionalExtension};
use tauri::State;

// ---------- Comments ----------

#[tauri::command]
pub fn add_comment(db: State<'_, Db>, card_id: i64, body: String) -> AppResult<i64> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let id = ops::add_comment(&tx, card_id, &body)?;
    tx.commit()?;
    Ok(id)
}

#[tauri::command]
pub fn reply_comment(db: State<'_, Db>, card_id: i64, parent_id: i64, body: String) -> AppResult<i64> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let id = ops::add_reply(&tx, card_id, &body, Some(parent_id))?;
    tx.commit()?;
    Ok(id)
}

/// Add or remove the current profile's emoji reaction on a comment.
#[tauri::command]
pub fn toggle_reaction(db: State<'_, Db>, comment_id: i64, emoji: String) -> AppResult<()> {
    if emoji.is_empty() || emoji.chars().count() > 8 {
        return Err(crate::error::bad("Pick an emoji"));
    }
    let conn = db.conn()?;
    let me = db::current_member(&conn);
    let n = conn.execute(
        "DELETE FROM comment_reactions WHERE comment_id = ?1 AND member_id IS ?2 AND emoji = ?3",
        params![comment_id, me, emoji],
    )?;
    if n == 0 {
        conn.execute(
            "INSERT INTO comment_reactions (comment_id, member_id, emoji, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![comment_id, me, emoji, db::now()],
        )?;
    }
    Ok(())
}

#[tauri::command]
pub fn update_comment(db: State<'_, Db>, id: i64, body: String) -> AppResult<()> {
    let body = clean(&body)?;
    db.conn()?.execute("UPDATE comments SET body = ?1, updated_at = ?2 WHERE id = ?3", params![body, db::now(), id])?;
    Ok(())
}

#[tauri::command]
pub fn delete_comment(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM comments WHERE id = ?1", [id])?;
    Ok(())
}

// ---------- Assignees ----------

#[tauri::command]
pub fn toggle_card_member(db: State<'_, Db>, card_id: i64, member_id: i64) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let has: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM card_members WHERE card_id = ?1 AND member_id = ?2)",
        params![card_id, member_id],
        |r| r.get(0),
    )?;
    ops::set_member(&tx, card_id, member_id, !has)?;
    tx.commit()?;
    Ok(())
}

// ---------- Dependencies & links ----------

#[tauri::command]
pub fn add_dependency(db: State<'_, Db>, card_id: i64, depends_on_id: i64) -> AppResult<()> {
    if card_id == depends_on_id {
        return Err(bad("A card cannot depend on itself"));
    }
    let conn = db.conn()?;
    // Reject cycles: depends_on_id must not (transitively) depend on card_id.
    let cycle: bool = conn.query_row(
        "WITH RECURSIVE up(id) AS (SELECT depends_on_id FROM card_dependencies WHERE card_id = ?1 \
         UNION SELECT d.depends_on_id FROM card_dependencies d JOIN up ON d.card_id = up.id) \
         SELECT EXISTS(SELECT 1 FROM up WHERE id = ?2)",
        params![depends_on_id, card_id],
        |r| r.get(0),
    )?;
    if cycle {
        return Err(bad("That would create a circular dependency"));
    }
    conn.execute("INSERT OR IGNORE INTO card_dependencies (card_id, depends_on_id) VALUES (?1, ?2)", params![card_id, depends_on_id])?;
    let board_id = db::board_of_card(&conn, card_id)?;
    let title: String = conn.query_row("SELECT title FROM cards WHERE id = ?1", [depends_on_id], |r| r.get(0))?;
    db::log(&conn, board_id, Some(card_id), &format!("marked as blocked by \"{title}\""))?;
    Ok(())
}

#[tauri::command]
pub fn remove_dependency(db: State<'_, Db>, card_id: i64, depends_on_id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM card_dependencies WHERE card_id = ?1 AND depends_on_id = ?2", params![card_id, depends_on_id])?;
    Ok(())
}

#[tauri::command]
pub fn add_card_link(db: State<'_, Db>, a: i64, b: i64) -> AppResult<()> {
    if a == b {
        return Err(bad("A card cannot link to itself"));
    }
    let (x, y) = (a.min(b), a.max(b));
    db.conn()?.execute("INSERT OR IGNORE INTO card_links (a_id, b_id) VALUES (?1, ?2)", params![x, y])?;
    Ok(())
}

#[tauri::command]
pub fn remove_card_link(db: State<'_, Db>, a: i64, b: i64) -> AppResult<()> {
    db.conn()?.execute(
        "DELETE FROM card_links WHERE (a_id = ?1 AND b_id = ?2) OR (a_id = ?2 AND b_id = ?1)",
        params![a, b],
    )?;
    Ok(())
}

// ---------- Custom fields ----------

const KINDS: [&str; 5] = ["text", "number", "date", "select", "checkbox"];

#[tauri::command]
pub fn save_custom_field(db: State<'_, Db>, board_id: i64, id: Option<i64>, name: String, kind: String, options: Vec<String>) -> AppResult<i64> {
    let name = clean(&name)?;
    if !KINDS.contains(&kind.as_str()) {
        return Err(bad("Unknown field type"));
    }
    let options: Vec<String> = options.into_iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
    if kind == "select" && options.is_empty() {
        return Err(bad("Add at least one option"));
    }
    let raw = serde_json::to_string(&options)?;
    let conn = db.conn()?;
    match id {
        Some(id) => {
            conn.execute("UPDATE custom_fields SET name = ?1, kind = ?2, options = ?3 WHERE id = ?4", params![name, kind, raw, id])?;
            Ok(id)
        }
        None => {
            let pos = db::next_position(&conn, "custom_fields", "board_id", board_id)?;
            conn.execute(
                "INSERT INTO custom_fields (board_id, name, kind, options, position) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![board_id, name, kind, raw, pos],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

#[tauri::command]
pub fn delete_custom_field(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM custom_fields WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn set_field_value(db: State<'_, Db>, card_id: i64, field_id: i64, value: String) -> AppResult<()> {
    let conn = db.conn()?;
    let kind: String = conn.query_row("SELECT kind FROM custom_fields WHERE id = ?1", [field_id], |r| r.get(0))?;
    let value = value.trim().to_string();
    if value.is_empty() {
        conn.execute("DELETE FROM card_field_values WHERE card_id = ?1 AND field_id = ?2", params![card_id, field_id])?;
        return Ok(());
    }
    if kind == "number" && value.parse::<f64>().is_err() {
        return Err(bad("Enter a number"));
    }
    conn.execute(
        "INSERT INTO card_field_values (card_id, field_id, value) VALUES (?1, ?2, ?3) ON CONFLICT(card_id, field_id) DO UPDATE SET value = excluded.value",
        params![card_id, field_id, value],
    )?;
    conn.execute("UPDATE cards SET updated_at = ?1 WHERE id = ?2", params![db::now(), card_id])?;
    Ok(())
}

// ---------- Time tracking ----------

/// Start a timer on a card, stopping any other running timer first.
#[tauri::command]
pub fn start_timer(db: State<'_, Db>, card_id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    let t = db::now();
    conn.execute("UPDATE time_entries SET ended_at = ?1 WHERE ended_at IS NULL", [t])?;
    conn.execute(
        "INSERT INTO time_entries (card_id, member_id, started_at) VALUES (?1, ?2, ?3)",
        params![card_id, db::current_member(&conn), t],
    )?;
    Ok(())
}

#[tauri::command]
pub fn stop_timer(db: State<'_, Db>) -> AppResult<()> {
    let conn = db.conn()?;
    let t = db::now();
    // Discard accidental sub-minute entries.
    conn.execute("DELETE FROM time_entries WHERE ended_at IS NULL AND ?1 - started_at < 60000", [t])?;
    conn.execute("UPDATE time_entries SET ended_at = ?1 WHERE ended_at IS NULL", [t])?;
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningTimer {
    card_id: i64,
    board_id: i64,
    title: String,
    started_at: i64,
}

#[tauri::command]
pub fn running_timer(db: State<'_, Db>) -> AppResult<Option<RunningTimer>> {
    Ok(db
        .conn()?
        .query_row(
            "SELECT t.card_id, l.board_id, c.title, t.started_at FROM time_entries t JOIN cards c ON c.id = t.card_id JOIN lists l ON l.id = c.list_id WHERE t.ended_at IS NULL LIMIT 1",
            [],
            |r| Ok(RunningTimer { card_id: r.get(0)?, board_id: r.get(1)?, title: r.get(2)?, started_at: r.get(3)? }),
        )
        .optional()?)
}

#[tauri::command]
pub fn add_time_entry(db: State<'_, Db>, card_id: i64, minutes: i64, note: String) -> AppResult<()> {
    if minutes <= 0 || minutes > 24 * 60 {
        return Err(bad("Enter between 1 minute and 24 hours"));
    }
    let conn = db.conn()?;
    let end = db::now();
    conn.execute(
        "INSERT INTO time_entries (card_id, member_id, started_at, ended_at, note) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![card_id, db::current_member(&conn), end - minutes * 60_000, end, note.trim()],
    )?;
    let board_id = db::board_of_card(&conn, card_id)?;
    db::log(&conn, board_id, Some(card_id), &format!("logged {}h {}m", minutes / 60, minutes % 60))?;
    Ok(())
}

#[tauri::command]
pub fn delete_time_entry(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM time_entries WHERE id = ?1", [id])?;
    Ok(())
}

// ---------- Milestones ----------

#[tauri::command]
pub fn save_milestone(db: State<'_, Db>, board_id: i64, id: Option<i64>, name: String, due_date: Option<String>, completed: bool) -> AppResult<i64> {
    let name = clean(&name)?;
    let due = due_date.filter(|d| !d.trim().is_empty());
    let conn = db.conn()?;
    match id {
        Some(id) => {
            conn.execute("UPDATE milestones SET name = ?1, due_date = ?2, completed = ?3 WHERE id = ?4", params![name, due, completed, id])?;
            Ok(id)
        }
        None => {
            conn.execute("INSERT INTO milestones (board_id, name, due_date, completed) VALUES (?1, ?2, ?3, ?4)", params![board_id, name, due, completed])?;
            db::log(&conn, board_id, None, &format!("added milestone \"{name}\""))?;
            Ok(conn.last_insert_rowid())
        }
    }
}

#[tauri::command]
pub fn delete_milestone(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM milestones WHERE id = ?1", [id])?;
    Ok(())
}

/// Cards on any board matching a title query, for linking/dependency pickers.
#[tauri::command]
pub fn find_cards(db: State<'_, Db>, query: String, exclude: i64) -> AppResult<Vec<CardRef>> {
    let q = format!("%{}%", query.trim().replace('%', "\\%").replace('_', "\\_"));
    db::card_refs(
        &*db.conn()?,
        "SELECT c.id FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id \
         WHERE c.archived = 0 AND b.archived = 0 AND c.id != ?2 AND c.title LIKE ?1 ESCAPE '\\' ORDER BY c.updated_at DESC LIMIT 20",
        params![q, exclude],
    )
}
