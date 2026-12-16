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
    let path = {
        let conn = db.conn()?;
        let path: String = conn.query_row("SELECT path FROM attachments WHERE id = ?1", [id], |r| r.get(0))?;
        if !db::own_file(&conn, &path) {
            return Err(bad("Attachment file is missing"));
        }
        path
    };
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

// ---------- Reminders & snooze ----------

const DAY: i64 = 86_400_000;

/// Next time a repeating reminder fires after `now` (None = one-off, now done).
pub fn next_reminder(at: i64, repeat: &str, now: i64) -> Option<i64> {
    let step = match repeat {
        "daily" | "weekdays" => DAY,
        "weekly" => 7 * DAY,
        "monthly" => 30 * DAY,
        _ => return None,
    };
    let mut next = at + step;
    while next <= now {
        next += step;
    }
    if repeat == "weekdays" {
        // 1970-01-01 was a Thursday; skip Saturday (2) and Sunday (3) in that cycle.
        loop {
            let wd = ((next / DAY) % 7 + 7) % 7;
            if wd == 2 || wd == 3 {
                next += DAY;
            } else {
                break;
            }
        }
    }
    Some(next)
}

#[tauri::command]
pub fn set_card_reminder(db: State<'_, Db>, card_id: i64, remind_at: Option<i64>, repeat: String) -> AppResult<()> {
    if !["", "daily", "weekdays", "weekly", "monthly"].contains(&repeat.as_str()) {
        return Err(bad("Unknown repeat"));
    }
    db.conn()?.execute(
        "UPDATE cards SET remind_at = ?1, remind_repeat = ?2 WHERE id = ?3",
        params![remind_at, if remind_at.is_some() { repeat } else { String::new() }, card_id],
    )?;
    Ok(())
}

/// Snooze a card's alerts until a time: pushes a custom reminder later, and silences
/// due/overdue alerts until then. `until = None` clears the snooze.
#[tauri::command]
pub fn snooze_card(db: State<'_, Db>, card_id: i64, until: Option<i64>, notification_id: Option<i64>) -> AppResult<()> {
    let conn = db.conn()?;
    conn.execute("UPDATE cards SET snoozed_until = ?1 WHERE id = ?2", params![until, card_id])?;
    if let (Some(t), Some(nid)) = (until, notification_id) {
        let kind: String = conn.query_row("SELECT kind FROM notifications WHERE id = ?1", [nid], |r| r.get(0)).unwrap_or_default();
        if kind == "reminder" {
            conn.execute("UPDATE cards SET remind_at = ?1 WHERE id = ?2 AND (remind_at IS NULL OR remind_at > ?1 OR remind_repeat = '')", params![t, card_id])?;
        }
        conn.execute("UPDATE notifications SET read = 1 WHERE id = ?1", [nid])?;
    }
    Ok(())
}

// ---------- Calendar export ----------

fn ics_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\r', "").replace('\n', "\\n")
}

/// Fold lines to 75 octets as the iCalendar spec requires.
fn ics_fold(line: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    for ch in line.chars() {
        let w = ch.len_utf8();
        if n + w > 74 {
            out.push_str("\r\n ");
            n = 1;
        }
        out.push(ch);
        n += w;
    }
    out
}

/// Cards with dates as an iCalendar file (all-day events).
pub fn build_ics(conn: &rusqlite::Connection, board_id: Option<i64>, calendar_name: &str) -> AppResult<String> {
    let filter = match board_id {
        Some(_) => "l.board_id = ?1 AND c.archived = 0 AND l.archived = 0 AND c.due_date IS NOT NULL",
        None => "?1 = ?1 AND c.archived = 0 AND l.archived = 0 AND c.due_date IS NOT NULL AND l.board_id IN (SELECT id FROM boards WHERE archived = 0)",
    };
    let cards = db::query_cards(conn, filter, [board_id.unwrap_or(0)])?;
    let stamp: String = conn.query_row("SELECT strftime('%Y%m%dT%H%M%SZ', 'now')", [], |r| r.get(0))?;
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".into(),
        "PRODID:-//Tallystone//Boards//EN".into(),
        "CALSCALE:GREGORIAN".into(),
        format!("X-WR-CALNAME:{}", ics_text(calendar_name)),
    ];
    for c in cards {
        let due = c.due_date.clone().unwrap_or_default().replace('-', "");
        let start = c.start_date.clone().map(|s| s.replace('-', "")).filter(|s| *s <= due).unwrap_or_else(|| due.clone());
        let end: String = conn.query_row("SELECT strftime('%Y%m%d', ?1, '+1 day')", [c.due_date.clone().unwrap_or_default()], |r| r.get(0))?;
        let uid: Option<String> = conn.query_row("SELECT uid FROM cards WHERE id = ?1", [c.id], |r| r.get(0)).ok().flatten();
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}@tallystone", uid.unwrap_or_else(|| c.id.to_string())));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!("DTSTART;VALUE=DATE:{start}"));
        lines.push(format!("DTEND;VALUE=DATE:{end}"));
        lines.push(format!("SUMMARY:{}{}", if c.completed { "✓ " } else { "" }, ics_text(&c.title)));
        if !c.description.is_empty() {
            lines.push(format!("DESCRIPTION:{}", ics_text(&c.description)));
        }
        if c.completed {
            lines.push("STATUS:CONFIRMED".into());
        }
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());
    Ok(lines.iter().map(|l| ics_fold(l)).collect::<Vec<_>>().join("\r\n") + "\r\n")
}

#[tauri::command]
pub fn export_ics(db: State<'_, Db>, board_id: Option<i64>, path: String) -> AppResult<()> {
    let conn = db.conn()?;
    let name = match board_id {
        Some(id) => conn.query_row("SELECT name FROM boards WHERE id = ?1", [id], |r| r.get::<_, String>(0))?,
        None => "Tallystone".into(),
    };
    std::fs::write(path, build_ics(&conn, board_id, &name)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminders_repeat() {
        let mon = 4 * DAY + 9 * 3_600_000; // 1970-01-05 09:00 UTC, a Monday
        assert_eq!(next_reminder(mon, "", mon), None);
        assert_eq!(next_reminder(mon, "daily", mon), Some(mon + DAY));
        assert_eq!(next_reminder(mon, "weekly", mon + 10 * DAY), Some(mon + 14 * DAY));
        let fri = mon + 4 * DAY;
        assert_eq!(next_reminder(fri, "weekdays", fri), Some(mon + 7 * DAY));
    }

    #[test]
    fn ics_escaping() {
        assert_eq!(ics_text("a,b;c\nd"), "a\\,b\\;c\\nd");
        let long = "x".repeat(200);
        assert!(ics_fold(&long).split("\r\n").all(|l| l.len() <= 75));
    }
}
