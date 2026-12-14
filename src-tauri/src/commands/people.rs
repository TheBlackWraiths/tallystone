//! Member profiles, workspace roles, notifications, My Tasks and daily planning.
use crate::db::{self, clean, Db};
use crate::error::{bad, AppResult};
use crate::models::*;
use crate::ops;
use rusqlite::params;
use tauri::State;

const ROLES: [&str; 4] = ["owner", "admin", "member", "viewer"];

// ---------- Members ----------

#[tauri::command]
pub fn list_members(db: State<'_, Db>) -> AppResult<Vec<Member>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare(&format!("SELECT {} FROM members ORDER BY name", Member::COLS))?;
    let rows = stmt.query_map([], Member::from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn save_member(db: State<'_, Db>, id: Option<i64>, name: String, email: String, color: String) -> AppResult<i64> {
    let name = clean(&name)?;
    let conn = db.conn()?;
    match id {
        Some(id) => {
            conn.execute("UPDATE members SET name = ?1, email = ?2, color = ?3 WHERE id = ?4", params![name, email.trim(), color, id])?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO members (name, email, color, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![name, email.trim(), color, db::now()],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

#[tauri::command]
pub fn delete_member(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    if db::current_member(&conn) == Some(id) {
        return Err(bad("You cannot delete the profile you are using"));
    }
    conn.execute("DELETE FROM members WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn list_workspace_members(db: State<'_, Db>, workspace_id: i64) -> AppResult<Vec<WorkspaceMember>> {
    crate::commands::workspace::workspace_members(&*db.conn()?, workspace_id)
}

/// Set a member's role in a workspace; role "none" removes them.
#[tauri::command]
pub fn set_workspace_role(db: State<'_, Db>, workspace_id: i64, member_id: i64, role: String) -> AppResult<()> {
    let conn = db.conn()?;
    let owners: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workspace_members WHERE workspace_id = ?1 AND role = 'owner' AND member_id != ?2",
        params![workspace_id, member_id],
        |r| r.get(0),
    )?;
    if role != "owner" && owners == 0 {
        let is_owner: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM workspace_members WHERE workspace_id = ?1 AND member_id = ?2 AND role = 'owner')",
            params![workspace_id, member_id],
            |r| r.get(0),
        )?;
        if is_owner {
            return Err(bad("A workspace needs at least one owner"));
        }
    }
    if role == "none" {
        conn.execute("DELETE FROM workspace_members WHERE workspace_id = ?1 AND member_id = ?2", params![workspace_id, member_id])?;
        return Ok(());
    }
    if !ROLES.contains(&role.as_str()) {
        return Err(bad("Unknown role"));
    }
    conn.execute(
        "INSERT INTO workspace_members (workspace_id, member_id, role) VALUES (?1, ?2, ?3) \
         ON CONFLICT(workspace_id, member_id) DO UPDATE SET role = excluded.role",
        params![workspace_id, member_id, role],
    )?;
    Ok(())
}

// ---------- Notifications ----------

#[tauri::command]
pub fn list_notifications(db: State<'_, Db>, limit: Option<i64>) -> AppResult<Vec<Notification>> {
    let conn = db.conn()?;
    let me = db::current_member(&conn);
    let mut stmt = conn.prepare(&format!(
        "SELECT {} FROM notifications WHERE member_id IS NULL OR member_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2",
        Notification::COLS
    ))?;
    let rows = stmt.query_map(params![me, limit.unwrap_or(100)], Notification::from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn mark_notifications_read(db: State<'_, Db>, ids: Option<Vec<i64>>) -> AppResult<()> {
    let conn = db.conn()?;
    let me = db::current_member(&conn);
    match ids {
        Some(ids) => {
            for id in ids {
                conn.execute("UPDATE notifications SET read = 1 WHERE id = ?1", [id])?;
            }
        }
        None => {
            conn.execute("UPDATE notifications SET read = 1 WHERE member_id IS NULL OR member_id = ?1", [me])?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn clear_notifications(db: State<'_, Db>) -> AppResult<()> {
    let conn = db.conn()?;
    let me = db::current_member(&conn);
    conn.execute("DELETE FROM notifications WHERE read = 1 AND (member_id IS NULL OR member_id = ?1)", [me])?;
    Ok(())
}

/// Create due-date reminders (once per card per day). Returns the newly created notifications
/// addressed to the current member so the UI can show desktop alerts.
#[tauri::command]
pub fn check_reminders(db: State<'_, Db>) -> AppResult<Vec<Notification>> {
    let conn = db.conn()?;
    let today: String = conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?;
    let lead: i64 = db::setting(&conn, "reminderDays")?.and_then(|v| v.parse().ok()).unwrap_or(1);
    let cards = db::query_cards(
        &conn,
        "c.archived = 0 AND l.archived = 0 AND c.completed = 0 AND c.due_date IS NOT NULL \
         AND c.due_date <= date('now', 'localtime', ?1) AND l.board_id IN (SELECT id FROM boards WHERE archived = 0)",
        [format!("+{lead} days")],
    )?;
    let me = db::current_member(&conn);
    let mut created = Vec::new();
    let now = db::now();
    let mut push = |conn: &rusqlite::Connection, ok: bool, m: Option<i64>| -> AppResult<()> {
        if ok && (m.is_none() || m == me) {
            let id = conn.last_insert_rowid();
            created.push(conn.query_row(&format!("SELECT {} FROM notifications WHERE id = ?1", Notification::COLS), [id], Notification::from_row)?);
        }
        Ok(())
    };
    // Custom reminders ("remind me at ..."), optionally repeating.
    let due_reminders = db::query_cards(&conn, "c.archived = 0 AND c.completed = 0 AND c.remind_at IS NOT NULL AND c.remind_at <= ?1", [now])?;
    for c in due_reminders {
        let at = c.remind_at.unwrap_or(now);
        for m in ops::recipients(&c) {
            let key = format!("reminder:{}:{}:{at}", c.id, m.unwrap_or(0));
            let ok = db::notify(&conn, "reminder", &format!("Reminder: {}", c.title), "", Some(c.board_id), Some(c.id), m, Some(key))?;
            push(&conn, ok, m)?;
        }
        let next = crate::commands::look::next_reminder(at, &c.remind_repeat, now);
        conn.execute("UPDATE cards SET remind_at = ?1 WHERE id = ?2", rusqlite::params![next, c.id])?;
    }
    for c in cards {
        // Snoozed due-date alerts come back once the snooze ends.
        let snooze = match c.snoozed_until {
            Some(t) if t > now => continue,
            Some(t) => format!(":s{t}"),
            None => String::new(),
        };
        let due = c.due_date.clone().unwrap_or_default();
        let (kind, title) = if due < today {
            ("overdue", format!("Overdue: {}", c.title))
        } else if due == today {
            ("due", format!("Due today: {}", c.title))
        } else {
            ("due", format!("Due {due}: {}", c.title))
        };
        for m in ops::recipients(&c) {
            let key = format!("{kind}:{}:{}:{today}{snooze}", c.id, m.unwrap_or(0));
            let ok = db::notify(&conn, kind, &title, "", Some(c.board_id), Some(c.id), m, Some(key))?;
            push(&conn, ok, m)?;
        }
    }
    Ok(created)
}

// ---------- My tasks & planning ----------

const OPEN: &str = "c.archived = 0 AND l.archived = 0 AND l.board_id IN (SELECT id FROM boards WHERE archived = 0)";

#[tauri::command]
pub fn my_tasks(db: State<'_, Db>, include_done: bool) -> AppResult<Vec<TaskRow>> {
    let conn = db.conn()?;
    let me = db::current_member(&conn).unwrap_or(0);
    let done = if include_done { "(c.completed = 0 OR c.completed_at > (strftime('%s','now') - 7 * 86400) * 1000)" } else { "c.completed = 0" };
    db::query_tasks(
        &conn,
        &format!("{OPEN} AND {done} AND EXISTS (SELECT 1 FROM card_members cm WHERE cm.card_id = c.id AND cm.member_id = ?1)"),
        "c.due_date IS NULL, c.due_date, c.priority DESC",
        [me],
    )
}

/// Open cards that are due soon or overdue across all boards (assigned or not).
#[tauri::command]
pub fn upcoming_tasks(db: State<'_, Db>, days: i64) -> AppResult<Vec<TaskRow>> {
    let conn = db.conn()?;
    db::query_tasks(
        &conn,
        &format!("{OPEN} AND c.completed = 0 AND c.due_date IS NOT NULL AND c.due_date <= date('now','localtime', ?1)"),
        "c.due_date, c.priority DESC",
        [format!("+{} days", days.clamp(0, 365))],
    )
}

#[tauri::command]
pub fn list_plan(db: State<'_, Db>, date: String) -> AppResult<Vec<TaskRow>> {
    let conn = db.conn()?;
    db::query_tasks(
        &conn,
        "c.archived = 0 AND c.id IN (SELECT card_id FROM plan_items WHERE date = ?1)",
        "(SELECT position FROM plan_items p WHERE p.card_id = c.id AND p.date = ?1)",
        [date],
    )
}

#[tauri::command]
pub fn plan_add(db: State<'_, Db>, date: String, card_id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM plan_items WHERE date = ?1", [&date], |r| r.get(0))?;
    conn.execute("INSERT OR IGNORE INTO plan_items (date, card_id, position) VALUES (?1, ?2, ?3)", params![date, card_id, pos])?;
    Ok(())
}

#[tauri::command]
pub fn plan_remove(db: State<'_, Db>, date: String, card_id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM plan_items WHERE date = ?1 AND card_id = ?2", params![date, card_id])?;
    Ok(())
}

#[tauri::command]
pub fn plan_reorder(db: State<'_, Db>, date: String, card_ids: Vec<i64>) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    for (i, id) in card_ids.iter().enumerate() {
        tx.execute("UPDATE plan_items SET position = ?1 WHERE date = ?2 AND card_id = ?3", params![i as i64, date, id])?;
    }
    tx.commit()?;
    Ok(())
}

/// Move unfinished items from an earlier day to `date`.
#[tauri::command]
pub fn plan_carry_over(db: State<'_, Db>, from: String, date: String) -> AppResult<usize> {
    let conn = db.conn()?;
    let n = conn.execute(
        "INSERT OR IGNORE INTO plan_items (date, card_id, position) \
         SELECT ?2, p.card_id, 1000 + p.position FROM plan_items p JOIN cards c ON c.id = p.card_id \
         WHERE p.date = ?1 AND c.completed = 0 AND c.archived = 0",
        params![from, date],
    )?;
    Ok(n)
}
