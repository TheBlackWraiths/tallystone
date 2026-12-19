//! Card mutations shared by commands, bulk edits, automations and the local API.
//! Each operation logs activity, fires automation triggers and emits webhooks.
use crate::automation::{self, Event};
use crate::db::{self, clean};
use crate::error::{bad, AppResult};
use crate::models::*;
use crate::webhooks;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

pub const PRIORITIES: [&str; 5] = ["None", "Low", "Medium", "High", "Urgent"];

fn list_info(conn: &Connection, list_id: i64) -> AppResult<(i64, String, bool)> {
    Ok(conn.query_row("SELECT board_id, name, is_done FROM lists WHERE id = ?1", [list_id], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })?)
}

fn touch(conn: &Connection, id: i64) -> AppResult<()> {
    conn.execute("UPDATE cards SET updated_at = ?1 WHERE id = ?2", params![db::now(), id])?;
    Ok(())
}

pub fn create_card(conn: &Connection, list_id: i64, title: &str, top: bool) -> AppResult<Card> {
    let title = clean(title)?;
    let (board_id, _, is_done) = list_info(conn, list_id)?;
    let t = db::now();
    let pos = db::next_position(conn, "cards", "list_id", list_id)?;
    conn.execute(
        "INSERT INTO cards (list_id, title, position, completed, completed_at, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![list_id, title, pos, is_done, if is_done { Some(t) } else { None }, t],
    )?;
    let id = conn.last_insert_rowid();
    if top {
        let mut ids = db::ids(conn, "SELECT id FROM cards WHERE list_id = ?1 AND id != ?2 AND archived = 0 ORDER BY position", params![list_id, id])?;
        ids.insert(0, id);
        db::reindex(conn, "cards", &ids)?;
    }
    db::log(conn, board_id, Some(id), &format!("created card \"{title}\""))?;
    automation::fire(conn, id, Event::Created)?;
    webhooks::emit(conn, "card.created", id);
    db::get_card(conn, id)
}

/// Move a card to `list_id` at `index` (None = end). Handles "done" lists.
pub fn move_card(conn: &Connection, id: i64, list_id: i64, index: Option<usize>) -> AppResult<()> {
    let (old_list, title, completed): (i64, String, bool) =
        conn.query_row("SELECT list_id, title, completed FROM cards WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let mut ids = db::ids(
        conn,
        "SELECT id FROM cards WHERE list_id = ?1 AND id != ?2 AND archived = 0 ORDER BY position",
        params![list_id, id],
    )?;
    let at = index.unwrap_or(ids.len()).min(ids.len());
    ids.insert(at, id);
    conn.execute("UPDATE cards SET list_id = ?1 WHERE id = ?2", params![list_id, id])?;
    db::reindex(conn, "cards", &ids)?;
    if old_list == list_id {
        return Ok(());
    }
    let (_, from_name, from_done) = list_info(conn, old_list)?;
    let (board_id, to_name, to_done) = list_info(conn, list_id)?;
    touch(conn, id)?;
    db::log(conn, board_id, Some(id), &format!("moved \"{title}\" from {from_name} to {to_name}"))?;
    if to_done && !completed {
        set_completed(conn, id, true)?;
    } else if from_done && !to_done && completed {
        set_completed(conn, id, false)?;
    }
    automation::fire(conn, id, Event::Moved(list_id))?;
    webhooks::emit(conn, "card.moved", id);
    Ok(())
}

pub fn set_completed(conn: &Connection, id: i64, done: bool) -> AppResult<bool> {
    let card = db::get_card(conn, id)?;
    if card.completed == done {
        return Ok(false);
    }
    let t = db::now();
    conn.execute(
        "UPDATE cards SET completed = ?1, completed_at = ?2, updated_at = ?3 WHERE id = ?4",
        params![done, if done { Some(t) } else { None }, t, id],
    )?;
    db::log(conn, card.board_id, Some(id), if done { "marked complete" } else { "marked incomplete" })?;
    if done {
        if !card.recurrence.is_empty() {
            spawn_recurrence(conn, &card)?;
        }
        // Tell owners of cards that were waiting on this one.
        let waiting = db::ids(conn, "SELECT card_id FROM card_dependencies WHERE depends_on_id = ?1", [id])?;
        for w in waiting {
            let wc = db::get_card(conn, w)?;
            if wc.blocked_by == 0 && !wc.completed {
                for m in recipients(&wc) {
                    db::notify(conn, "unblocked", &format!("\"{}\" is unblocked", wc.title), &format!("\"{}\" was completed", card.title), Some(wc.board_id), Some(w), m, None)?;
                }
            }
        }
        automation::fire(conn, id, Event::Completed)?;
        webhooks::emit(conn, "card.completed", id);
    } else {
        webhooks::emit(conn, "card.updated", id);
    }
    Ok(true)
}

/// Undo a completion. For a recurring card this also removes the occurrence that
/// completing it scheduled, and moves the series back onto this card.
pub fn uncomplete_card(conn: &Connection, id: i64) -> AppResult<Card> {
    let card = db::get_card(conn, id)?;
    if card.completed && card.recurrence.is_empty() {
        if let Some(at) = card.completed_at {
            let spawned: Option<(i64, String)> = conn
                .query_row(
                    "SELECT c.id, c.recurrence FROM cards c JOIN lists l ON l.id = c.list_id \
                     WHERE l.board_id = ?1 AND c.id > ?2 AND c.title = ?3 AND c.recurrence <> '' AND c.completed = 0 \
                     AND c.created_at BETWEEN ?4 AND ?4 + 10000 ORDER BY c.id LIMIT 1",
                    params![card.board_id, id, card.title, at],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((sid, rule)) = spawned {
                delete_card(conn, sid)?;
                conn.execute("UPDATE cards SET recurrence = ?1 WHERE id = ?2", params![rule, id])?;
            }
        }
    }
    set_completed(conn, id, false)?;
    db::get_card(conn, id)
}

/// Members to notify about a card: its assignees, or everyone (None) if unassigned.
pub fn recipients(card: &Card) -> Vec<Option<i64>> {
    if card.member_ids.is_empty() {
        vec![None]
    } else {
        card.member_ids.iter().map(|m| Some(*m)).collect()
    }
}

fn next_date(conn: &Connection, from: &str, rule: &str) -> AppResult<String> {
    let modifier = match rule {
        "daily" | "weekdays" => "+1 day",
        "weekly" => "+7 days",
        "biweekly" => "+14 days",
        "monthly" => "+1 month",
        "yearly" => "+1 year",
        _ => return Err(bad("Unknown recurrence")),
    };
    let mut d: String = conn.query_row("SELECT date(?1, ?2)", params![from, modifier], |r| r.get(0))?;
    if rule == "weekdays" {
        loop {
            let dow: String = conn.query_row("SELECT strftime('%w', ?1)", [&d], |r| r.get(0))?;
            if dow != "0" && dow != "6" {
                break;
            }
            d = conn.query_row("SELECT date(?1, '+1 day')", [&d], |r| r.get(0))?;
        }
    }
    Ok(d)
}

/// Create the next occurrence of a recurring card. The series continues on the new card.
fn spawn_recurrence(conn: &Connection, card: &Card) -> AppResult<()> {
    let today: String = conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?;
    let base = card.due_date.clone().unwrap_or_else(|| today.clone());
    let mut due = next_date(conn, &base, &card.recurrence)?;
    while due < today {
        due = next_date(conn, &due, &card.recurrence)?;
    }
    let start = match &card.start_date {
        Some(s) => {
            let shift: i64 = conn.query_row("SELECT CAST(julianday(?1) - julianday(?2) AS INTEGER)", params![due, base], |r| r.get(0))?;
            Some(conn.query_row("SELECT date(?1, ?2)", params![s, format!("{shift:+} days")], |r| r.get::<_, String>(0))?)
        }
        None => None,
    };
    let (_, _, list_done) = list_info(conn, card.list_id)?;
    let target = if list_done {
        conn.query_row(
            "SELECT id FROM lists WHERE board_id = ?1 AND archived = 0 AND is_done = 0 ORDER BY position LIMIT 1",
            [card.board_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(card.list_id)
    } else {
        card.list_id
    };
    let t = db::now();
    let pos = db::next_position(conn, "cards", "list_id", target)?;
    conn.execute(
        "INSERT INTO cards (list_id, title, description, priority, due_date, start_date, estimate, recurrence, milestone_id, position, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![target, card.title, card.description, card.priority, due, start, card.estimate, card.recurrence, card.milestone_id, pos, t],
    )?;
    let new_id = conn.last_insert_rowid();
    copy_card_relations(conn, card.id, new_id, false)?;
    conn.execute("UPDATE cards SET recurrence = '' WHERE id = ?1", [card.id])?;
    db::log(conn, card.board_id, Some(new_id), &format!("scheduled next \"{}\" for {due}", card.title))?;
    Ok(())
}

/// Copy labels, members, checklist and field values from one card to another.
pub fn copy_card_relations(conn: &Connection, from: i64, to: i64, keep_done: bool) -> AppResult<()> {
    conn.execute("INSERT OR IGNORE INTO card_labels (card_id, label_id) SELECT ?1, label_id FROM card_labels WHERE card_id = ?2", params![to, from])?;
    conn.execute("INSERT OR IGNORE INTO card_members (card_id, member_id) SELECT ?1, member_id FROM card_members WHERE card_id = ?2", params![to, from])?;
    conn.execute("INSERT OR IGNORE INTO card_field_values (card_id, field_id, value) SELECT ?1, field_id, value FROM card_field_values WHERE card_id = ?2", params![to, from])?;
    // Checklist with nesting: map old ids to new ids in position order (parents come first by id).
    let mut stmt = conn.prepare("SELECT id, parent_id, text, done, position FROM checklist_items WHERE card_id = ?1 ORDER BY id")?;
    let items = stmt
        .query_map([from], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?, r.get::<_, i64>(4)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut map = std::collections::HashMap::new();
    for (id, parent, text, done, pos) in items {
        let parent = parent.and_then(|p| map.get(&p).copied());
        conn.execute(
            "INSERT INTO checklist_items (card_id, parent_id, text, done, position) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![to, parent, text, keep_done && done, pos],
        )?;
        map.insert(id, conn.last_insert_rowid());
    }
    Ok(())
}

pub fn set_label(conn: &Connection, card_id: i64, label_id: i64, on: bool) -> AppResult<bool> {
    let changed = if on {
        conn.execute("INSERT OR IGNORE INTO card_labels (card_id, label_id) VALUES (?1, ?2)", params![card_id, label_id])?
    } else {
        conn.execute("DELETE FROM card_labels WHERE card_id = ?1 AND label_id = ?2", params![card_id, label_id])?
    } > 0;
    if changed {
        touch(conn, card_id)?;
        if on {
            automation::fire(conn, card_id, Event::LabelAdded(label_id))?;
        }
        webhooks::emit(conn, "card.updated", card_id);
    }
    Ok(changed)
}

pub fn set_member(conn: &Connection, card_id: i64, member_id: i64, on: bool) -> AppResult<bool> {
    let changed = if on {
        conn.execute("INSERT OR IGNORE INTO card_members (card_id, member_id) VALUES (?1, ?2)", params![card_id, member_id])?
    } else {
        conn.execute("DELETE FROM card_members WHERE card_id = ?1 AND member_id = ?2", params![card_id, member_id])?
    } > 0;
    if !changed {
        return Ok(false);
    }
    touch(conn, card_id)?;
    let card = db::get_card(conn, card_id)?;
    let name: String = conn.query_row("SELECT name FROM members WHERE id = ?1", [member_id], |r| r.get(0))?;
    db::log(conn, card.board_id, Some(card_id), &if on { format!("assigned {name}") } else { format!("unassigned {name}") })?;
    if on {
        if db::current_member(conn) != Some(member_id) {
            db::notify(conn, "assigned", &format!("Assigned to \"{}\"", card.title), "", Some(card.board_id), Some(card_id), Some(member_id), None)?;
        }
        automation::fire(conn, card_id, Event::MemberAssigned(member_id))?;
    }
    webhooks::emit(conn, "card.updated", card_id);
    Ok(true)
}

pub fn archive_card(conn: &Connection, id: i64, archived: bool) -> AppResult<()> {
    let card = db::get_card(conn, id)?;
    if card.archived == archived {
        return Ok(());
    }
    if archived {
        conn.execute("UPDATE cards SET archived = 1, updated_at = ?1 WHERE id = ?2", params![db::now(), id])?;
    } else {
        let pos = db::next_position(conn, "cards", "list_id", card.list_id)?;
        conn.execute("UPDATE cards SET archived = 0, position = ?1, updated_at = ?2 WHERE id = ?3", params![pos, db::now(), id])?;
    }
    let verb = if archived { "archived" } else { "restored" };
    db::log(conn, card.board_id, Some(id), &format!("{verb} \"{}\"", card.title))?;
    webhooks::emit(conn, if archived { "card.archived" } else { "card.updated" }, id);
    Ok(())
}

pub fn delete_card(conn: &Connection, id: i64) -> AppResult<()> {
    let card = db::get_card(conn, id)?;
    webhooks::emit(conn, "card.deleted", id);
    db::remove_attachment_files(conn, "a.card_id = ?1", [id])?;
    conn.execute("DELETE FROM cards WHERE id = ?1", [id])?;
    db::log(conn, card.board_id, None, &format!("deleted card \"{}\"", card.title))?;
    Ok(())
}

pub fn add_comment(conn: &Connection, card_id: i64, body: &str) -> AppResult<i64> {
    add_reply(conn, card_id, body, None)
}

/// Add a comment, or a reply when `parent` is set (replies to replies attach to the top comment).
pub fn add_reply(conn: &Connection, card_id: i64, body: &str, parent: Option<i64>) -> AppResult<i64> {
    let parent = match parent {
        Some(p) => Some(conn.query_row("SELECT COALESCE(parent_id, id) FROM comments WHERE id = ?1 AND card_id = ?2", [p, card_id], |r| r.get::<_, i64>(0))?),
        None => None,
    };
    let body = clean(body)?;
    let card = db::get_card(conn, card_id)?;
    let me = db::current_member(conn);
    let t = db::now();
    conn.execute(
        "INSERT INTO comments (card_id, member_id, body, created_at, updated_at, parent_id) VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
        params![card_id, me, body, t, parent],
    )?;
    let id = conn.last_insert_rowid();
    // Tell the person being replied to.
    if let Some(p) = parent {
        let author: Option<i64> = conn.query_row("SELECT member_id FROM comments WHERE id = ?1", [p], |r| r.get(0))?;
        if let Some(a) = author.filter(|a| Some(*a) != me) {
            let snippet: String = body.chars().take(140).collect();
            db::notify(conn, "mention", &format!("Reply on \"{}\"", card.title), &snippet, Some(card.board_id), Some(card_id), Some(a), None)?;
        }
    }
    db::log(conn, card.board_id, Some(card_id), "commented")?;
    // @mentions: match member names (case-insensitive, spaces allowed when the full name follows @).
    let lower = body.to_lowercase();
    let mut stmt = conn.prepare("SELECT id, name FROM members")?;
    let members = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    for (mid, name) in members {
        if Some(mid) != me && lower.contains(&format!("@{}", name.to_lowercase())) {
            let snippet: String = body.chars().take(140).collect();
            db::notify(conn, "mention", &format!("Mentioned on \"{}\"", card.title), &snippet, Some(card.board_id), Some(card_id), Some(mid), None)?;
        }
    }
    automation::fire(conn, card_id, Event::CommentAdded)?;
    webhooks::emit(conn, "comment.added", card_id);
    Ok(id)
}

pub fn add_checklist_item(conn: &Connection, card_id: i64, parent_id: Option<i64>, text: &str) -> AppResult<i64> {
    let text = clean(text)?;
    let pos: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM checklist_items WHERE card_id = ?1 AND parent_id IS ?2",
        params![card_id, parent_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO checklist_items (card_id, parent_id, text, position) VALUES (?1, ?2, ?3, ?4)",
        params![card_id, parent_id, text, pos],
    )?;
    touch(conn, card_id)?;
    Ok(conn.last_insert_rowid())
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<i64>,
    /// Empty string clears.
    pub due_date: Option<String>,
    /// Empty string clears.
    pub start_date: Option<String>,
    pub completed: Option<bool>,
    pub estimate: Option<i64>,
    pub recurrence: Option<String>,
    /// 0 clears.
    pub milestone_id: Option<i64>,
}

fn opt_date(v: &str) -> AppResult<Option<String>> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(None);
    }
    let ok = v.len() == 10 && v.as_bytes()[4] == b'-' && v.as_bytes()[7] == b'-';
    if !ok {
        return Err(bad("Dates must be in YYYY-MM-DD format"));
    }
    Ok(Some(v.to_string()))
}

pub fn update_card(conn: &Connection, id: i64, patch: CardPatch) -> AppResult<Card> {
    let cur = db::get_card(conn, id)?;
    let mut logs: Vec<String> = Vec::new();
    let mut due_changed = false;

    if let Some(title) = patch.title {
        let title = clean(&title)?;
        if title != cur.title {
            conn.execute("UPDATE cards SET title = ?1 WHERE id = ?2", params![title, id])?;
            logs.push(format!("renamed \"{}\" to \"{title}\"", cur.title));
        }
    }
    if let Some(desc) = patch.description {
        if desc != cur.description {
            conn.execute("UPDATE cards SET description = ?1 WHERE id = ?2", params![desc, id])?;
            logs.push("updated the description".into());
        }
    }
    if let Some(p) = patch.priority {
        let p = p.clamp(0, 4);
        if p != cur.priority {
            conn.execute("UPDATE cards SET priority = ?1 WHERE id = ?2", params![p, id])?;
            logs.push(format!("set priority to {}", PRIORITIES[p as usize]));
        }
    }
    if let Some(due) = patch.due_date {
        let val = opt_date(&due)?;
        if val != cur.due_date {
            conn.execute("UPDATE cards SET due_date = ?1 WHERE id = ?2", params![val, id])?;
            logs.push(match &val {
                Some(d) => format!("set due date to {d}"),
                None => "removed the due date".into(),
            });
            due_changed = true;
        }
    }
    if let Some(start) = patch.start_date {
        let val = opt_date(&start)?;
        if val != cur.start_date {
            conn.execute("UPDATE cards SET start_date = ?1 WHERE id = ?2", params![val, id])?;
            logs.push(match &val {
                Some(d) => format!("set start date to {d}"),
                None => "removed the start date".into(),
            });
        }
    }
    if let Some(e) = patch.estimate {
        let e = e.max(0);
        if e != cur.estimate {
            conn.execute("UPDATE cards SET estimate = ?1 WHERE id = ?2", params![e, id])?;
            logs.push(format!("set estimate to {}h {}m", e / 60, e % 60));
        }
    }
    if let Some(r) = patch.recurrence {
        const OK: [&str; 7] = ["", "daily", "weekdays", "weekly", "biweekly", "monthly", "yearly"];
        if !OK.contains(&r.as_str()) {
            return Err(bad("Unknown recurrence"));
        }
        if r != cur.recurrence {
            conn.execute("UPDATE cards SET recurrence = ?1 WHERE id = ?2", params![r, id])?;
            logs.push(if r.is_empty() { "stopped repeating".into() } else { format!("set to repeat {r}") });
        }
    }
    if let Some(m) = patch.milestone_id {
        let val = if m == 0 { None } else { Some(m) };
        if val != cur.milestone_id {
            conn.execute("UPDATE cards SET milestone_id = ?1 WHERE id = ?2", params![val, id])?;
            logs.push(if val.is_some() { "set milestone".into() } else { "removed milestone".into() });
        }
    }
    let changed = !logs.is_empty();
    if changed {
        touch(conn, id)?;
        for l in &logs {
            db::log(conn, cur.board_id, Some(id), l)?;
        }
    }
    if let Some(done) = patch.completed {
        set_completed(conn, id, done)?;
    }
    if due_changed {
        automation::fire(conn, id, Event::DueChanged)?;
    }
    if changed {
        webhooks::emit(conn, "card.updated", id);
    }
    db::get_card(conn, id)
}
