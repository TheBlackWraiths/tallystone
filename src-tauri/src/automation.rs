//! Rule engine: trigger -> conditions -> actions, with execution history.
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use crate::models::Card;
use crate::ops;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use tauri::State;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub trigger: Trigger,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    pub actions: Vec<Action>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Trigger {
    CardCreated { list_id: Option<i64> },
    CardMoved { list_id: Option<i64> },
    CardCompleted,
    LabelAdded { label_id: Option<i64> },
    MemberAssigned { member_id: Option<i64> },
    CommentAdded,
    DueChanged,
    /// Only runs when triggered manually ("Run now").
    Manual,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Condition {
    InList { list_id: i64 },
    HasLabel { label_id: i64 },
    LacksLabel { label_id: i64 },
    PriorityAtLeast { value: i64 },
    TitleContains { value: String },
    HasMember { member_id: i64 },
    Unassigned,
    HasDueDate,
    NoDueDate,
    Overdue,
    IsComplete { value: bool },
    DueWithinDays { days: i64 },
    ChecklistDone,
    DescriptionContains { value: String },
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Action {
    MoveToList { list_id: i64 },
    SetPriority { value: i64 },
    AddLabel { label_id: i64 },
    RemoveLabel { label_id: i64 },
    SetComplete { value: bool },
    AssignMember { member_id: i64 },
    UnassignMember { member_id: i64 },
    SetDueInDays { days: i64 },
    ClearDue,
    SetMilestone { milestone_id: i64 },
    Archive,
    Restore,
    AddComment { text: String },
    AddChecklistItem { text: String },
    Notify { text: String },
    SetCover { cover: String },
    MoveToTop,
    MoveToBottom,
    CopyToList { list_id: i64 },
    SetStartInDays { days: i64 },
    RemindInHours { hours: i64 },
    ClearAssignees,
    ClearLabels,
    CreateCard { list_id: i64, title: String },
    PostWebhook { url: String, text: String },
}

/// Fill {card}, {board}, {list} and {due} placeholders.
fn fill(conn: &Connection, text: &str, card: &crate::models::Card) -> String {
    let board: String = conn.query_row("SELECT name FROM boards WHERE id = ?1", [card.board_id], |r| r.get(0)).unwrap_or_default();
    let list: String = conn.query_row("SELECT name FROM lists WHERE id = ?1", [card.list_id], |r| r.get(0)).unwrap_or_default();
    text.replace("{card}", &card.title).replace("{board}", &board).replace("{list}", &list).replace("{due}", card.due_date.as_deref().unwrap_or("no due date"))
}

pub enum Event {
    Created,
    Moved(i64),
    Completed,
    LabelAdded(i64),
    MemberAssigned(i64),
    CommentAdded,
    DueChanged,
}

const MAX_DEPTH: u8 = 3;

thread_local! {
    static DEPTH: Cell<u8> = const { Cell::new(0) };
}

fn trigger_matches(t: &Trigger, ev: &Event, card: &Card) -> bool {
    match (t, ev) {
        (Trigger::CardCreated { list_id }, Event::Created) => list_id.is_none_or(|l| l == card.list_id),
        (Trigger::CardMoved { list_id }, Event::Moved(to)) => list_id.is_none_or(|l| l == *to),
        (Trigger::CardCompleted, Event::Completed) => true,
        (Trigger::LabelAdded { label_id }, Event::LabelAdded(l)) => label_id.is_none_or(|x| x == *l),
        (Trigger::MemberAssigned { member_id }, Event::MemberAssigned(m)) => member_id.is_none_or(|x| x == *m),
        (Trigger::CommentAdded, Event::CommentAdded) => true,
        (Trigger::DueChanged, Event::DueChanged) => true,
        _ => false,
    }
}

fn condition_holds(conn: &Connection, c: &Condition, card: &Card) -> AppResult<bool> {
    Ok(match c {
        Condition::InList { list_id } => card.list_id == *list_id,
        Condition::HasLabel { label_id } => card.label_ids.contains(label_id),
        Condition::LacksLabel { label_id } => !card.label_ids.contains(label_id),
        Condition::PriorityAtLeast { value } => card.priority >= *value,
        Condition::TitleContains { value } => card.title.to_lowercase().contains(&value.to_lowercase()),
        Condition::HasMember { member_id } => card.member_ids.contains(member_id),
        Condition::Unassigned => card.member_ids.is_empty(),
        Condition::HasDueDate => card.due_date.is_some(),
        Condition::NoDueDate => card.due_date.is_none(),
        Condition::Overdue => {
            let today: String = conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?;
            !card.completed && card.due_date.as_deref().is_some_and(|d| d < today.as_str())
        }
        Condition::IsComplete { value } => card.completed == *value,
        Condition::DueWithinDays { days } => {
            let limit: String = conn.query_row("SELECT date('now', 'localtime', ?1)", [format!("{days:+} days")], |r| r.get(0))?;
            !card.completed && card.due_date.as_deref().is_some_and(|d| d <= limit.as_str())
        }
        Condition::ChecklistDone => card.checklist_total > 0 && card.checklist_done == card.checklist_total,
        Condition::DescriptionContains { value } => card.description.to_lowercase().contains(&value.to_lowercase()),
    })
}

/// Apply a single action to a card. Returns a short description for history.
pub fn apply_action(conn: &Connection, card_id: i64, a: &Action) -> AppResult<String> {
    let card = db::get_card(conn, card_id)?;
    Ok(match a {
        Action::MoveToList { list_id } => {
            let name: String = conn.query_row("SELECT name FROM lists WHERE id = ?1", [list_id], |r| r.get(0))?;
            ops::move_card(conn, card_id, *list_id, None)?;
            format!("moved to {name}")
        }
        Action::SetPriority { value } => {
            ops::update_card(conn, card_id, ops::CardPatch { priority: Some(*value), ..Default::default() })?;
            format!("priority {}", ops::PRIORITIES[(*value).clamp(0, 4) as usize])
        }
        Action::AddLabel { label_id } => {
            ops::set_label(conn, card_id, *label_id, true)?;
            "added label".into()
        }
        Action::RemoveLabel { label_id } => {
            ops::set_label(conn, card_id, *label_id, false)?;
            "removed label".into()
        }
        Action::SetComplete { value } => {
            ops::set_completed(conn, card_id, *value)?;
            if *value { "marked complete".into() } else { "marked incomplete".into() }
        }
        Action::AssignMember { member_id } => {
            ops::set_member(conn, card_id, *member_id, true)?;
            "assigned member".into()
        }
        Action::UnassignMember { member_id } => {
            ops::set_member(conn, card_id, *member_id, false)?;
            "unassigned member".into()
        }
        Action::SetDueInDays { days } => {
            let d: String = conn.query_row("SELECT date('now', 'localtime', ?1)", [format!("{days:+} days")], |r| r.get(0))?;
            ops::update_card(conn, card_id, ops::CardPatch { due_date: Some(d.clone()), ..Default::default() })?;
            format!("due {d}")
        }
        Action::ClearDue => {
            ops::update_card(conn, card_id, ops::CardPatch { due_date: Some(String::new()), ..Default::default() })?;
            "cleared due date".into()
        }
        Action::SetMilestone { milestone_id } => {
            ops::update_card(conn, card_id, ops::CardPatch { milestone_id: Some(*milestone_id), ..Default::default() })?;
            "set milestone".into()
        }
        Action::Archive => {
            ops::archive_card(conn, card_id, true)?;
            "archived".into()
        }
        Action::Restore => {
            ops::archive_card(conn, card_id, false)?;
            "restored".into()
        }
        Action::AddComment { text } => {
            ops::add_comment(conn, card_id, text)?;
            "commented".into()
        }
        Action::AddChecklistItem { text } => {
            ops::add_checklist_item(conn, card_id, None, text)?;
            format!("added checklist item \"{text}\"")
        }
        Action::Notify { text } => {
            let text = fill(conn, text, &card);
            for m in ops::recipients(&card) {
                db::notify(conn, "automation", &text, &card.title, Some(card.board_id), Some(card_id), m, None)?;
            }
            "sent notification".into()
        }
        Action::SetCover { cover } => {
            conn.execute("UPDATE cards SET cover = ?1, updated_at = ?2 WHERE id = ?3", params![cover, db::now(), card_id])?;
            if cover.is_empty() { "removed cover".into() } else { format!("cover {cover}") }
        }
        Action::MoveToTop => {
            ops::move_card(conn, card_id, card.list_id, Some(0))?;
            "moved to top".into()
        }
        Action::MoveToBottom => {
            ops::move_card(conn, card_id, card.list_id, None)?;
            "moved to bottom".into()
        }
        Action::CopyToList { list_id } => {
            let name: String = conn.query_row("SELECT name FROM lists WHERE id = ?1", [list_id], |r| r.get(0))?;
            let copy = ops::create_card(conn, *list_id, &card.title, false)?;
            conn.execute(
                "UPDATE cards SET description = ?1, priority = ?2, due_date = ?3, start_date = ?4, estimate = ?5, cover = ?6 WHERE id = ?7",
                params![card.description, card.priority, card.due_date, card.start_date, card.estimate, if card.cover.starts_with("image:") { "" } else { card.cover.as_str() }, copy.id],
            )?;
            ops::copy_card_relations(conn, card_id, copy.id, true)?;
            format!("copied to {name}")
        }
        Action::SetStartInDays { days } => {
            let d: String = conn.query_row("SELECT date('now', 'localtime', ?1)", [format!("{days:+} days")], |r| r.get(0))?;
            ops::update_card(conn, card_id, ops::CardPatch { start_date: Some(d.clone()), ..Default::default() })?;
            format!("start {d}")
        }
        Action::RemindInHours { hours } => {
            conn.execute("UPDATE cards SET remind_at = ?1 WHERE id = ?2", params![db::now() + hours * 3_600_000, card_id])?;
            format!("reminder in {hours}h")
        }
        Action::ClearAssignees => {
            conn.execute("DELETE FROM card_members WHERE card_id = ?1", [card_id])?;
            "cleared assignees".into()
        }
        Action::ClearLabels => {
            conn.execute("DELETE FROM card_labels WHERE card_id = ?1", [card_id])?;
            "cleared labels".into()
        }
        Action::CreateCard { list_id, title } => {
            let t = fill(conn, title, &card);
            ops::create_card(conn, *list_id, &t, false)?;
            format!("created \"{t}\"")
        }
        Action::PostWebhook { url, text } => {
            if !crate::webhooks::valid_url(url) {
                return Err(crate::error::bad("Webhook URL must start with https://"));
            }
            crate::webhooks::post_text(url.clone(), fill(conn, text, &card));
            "posted to webhook".into()
        }
    })
}

fn run_rule(conn: &Connection, auto_id: i64, rule: &Rule, card_id: i64) -> AppResult<()> {
    let mut done = Vec::new();
    let mut status = "ok";
    for a in &rule.actions {
        match apply_action(conn, card_id, a) {
            Ok(m) => done.push(m),
            Err(e) => {
                status = "error";
                done.push(format!("failed: {e}"));
                break;
            }
        }
    }
    let t = db::now();
    conn.execute(
        "INSERT INTO automation_runs (automation_id, card_id, status, message, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![auto_id, card_id, status, done.join(", "), t],
    )?;
    conn.execute("UPDATE automations SET run_count = run_count + 1, last_run_at = ?1 WHERE id = ?2", params![t, auto_id])?;
    conn.execute(
        "DELETE FROM automation_runs WHERE automation_id = ?1 AND id NOT IN (SELECT id FROM automation_runs WHERE automation_id = ?1 ORDER BY id DESC LIMIT 200)",
        [auto_id],
    )?;
    Ok(())
}

fn load_rules(conn: &Connection, board_id: i64) -> AppResult<Vec<(i64, Rule)>> {
    let mut stmt = conn.prepare_cached("SELECT id, rule FROM automations WHERE board_id = ?1 AND enabled = 1 ORDER BY id")?;
    let rows = stmt
        .query_map([board_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().filter_map(|(id, raw)| serde_json::from_str(&raw).ok().map(|r| (id, r))).collect())
}

/// Run every enabled rule on the card's board whose trigger matches `ev`.
/// Nested triggers are limited to MAX_DEPTH to avoid loops.
pub fn fire(conn: &Connection, card_id: i64, ev: Event) -> AppResult<()> {
    let depth = DEPTH.with(|d| d.get());
    if depth >= MAX_DEPTH {
        return Ok(());
    }
    let board_id = db::board_of_card(conn, card_id)?;
    let rules = load_rules(conn, board_id)?;
    if rules.is_empty() {
        return Ok(());
    }
    DEPTH.with(|d| d.set(depth + 1));
    let result = (|| -> AppResult<()> {
        for (id, rule) in rules {
            let card = db::get_card(conn, card_id)?;
            if card.archived || !trigger_matches(&rule.trigger, &ev, &card) {
                continue;
            }
            let mut ok = true;
            for c in &rule.conditions {
                if !condition_holds(conn, c, &card)? {
                    ok = false;
                    break;
                }
            }
            if ok {
                run_rule(conn, id, &rule, card_id)?;
            }
        }
        Ok(())
    })();
    DEPTH.with(|d| d.set(depth));
    result
}

// ---------- Commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationOut {
    id: i64,
    board_id: i64,
    name: String,
    enabled: bool,
    rule: serde_json::Value,
    run_count: i64,
    last_run_at: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunOut {
    id: i64,
    automation_id: i64,
    automation_name: String,
    card_id: Option<i64>,
    card_title: Option<String>,
    status: String,
    message: String,
    created_at: i64,
}

#[tauri::command]
pub fn list_automations(db: State<'_, Db>, board_id: i64) -> AppResult<Vec<AutomationOut>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare(
        "SELECT id, board_id, name, enabled, rule, run_count, last_run_at FROM automations WHERE board_id = ?1 ORDER BY id",
    )?;
    let rows = stmt
        .query_map([board_id], |r| {
            let raw: String = r.get(4)?;
            Ok(AutomationOut {
                id: r.get(0)?,
                board_id: r.get(1)?,
                name: r.get(2)?,
                enabled: r.get(3)?,
                rule: serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null),
                run_count: r.get(5)?,
                last_run_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn save_automation(db: State<'_, Db>, board_id: i64, id: Option<i64>, name: String, rule: serde_json::Value) -> AppResult<i64> {
    let name = db::clean(&name)?;
    let parsed: Rule = serde_json::from_value(rule).map_err(|e| bad(format!("Invalid rule: {e}")))?;
    if parsed.actions.is_empty() {
        return Err(bad("Add at least one action"));
    }
    let raw = serde_json::to_string(&parsed)?;
    let conn = db.conn()?;
    match id {
        Some(id) => {
            conn.execute("UPDATE automations SET name = ?1, rule = ?2 WHERE id = ?3", params![name, raw, id])?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO automations (board_id, name, rule, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![board_id, name, raw, db::now()],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

#[tauri::command]
pub fn toggle_automation(db: State<'_, Db>, id: i64, enabled: bool) -> AppResult<()> {
    db.conn()?.execute("UPDATE automations SET enabled = ?1 WHERE id = ?2", params![enabled, id])?;
    Ok(())
}

#[tauri::command]
pub fn delete_automation(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM automations WHERE id = ?1", [id])?;
    Ok(())
}

/// Apply a rule's actions to every open card on its board that satisfies its conditions.
#[tauri::command]
pub fn run_automation(db: State<'_, Db>, id: i64) -> AppResult<usize> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let (board_id, raw): (i64, String) = tx.query_row("SELECT board_id, rule FROM automations WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let rule: Rule = serde_json::from_str(&raw)?;
    let cards = db::query_cards(&tx, "l.board_id = ?1 AND c.archived = 0 AND l.archived = 0", [board_id])?;
    let mut n = 0;
    DEPTH.with(|d| d.set(1));
    let result = (|| -> AppResult<()> {
        for card in cards {
            let mut ok = true;
            for c in &rule.conditions {
                if !condition_holds(&tx, c, &card)? {
                    ok = false;
                    break;
                }
            }
            if ok {
                run_rule(&tx, id, &rule, card.id)?;
                n += 1;
            }
        }
        Ok(())
    })();
    DEPTH.with(|d| d.set(0));
    result?;
    tx.commit()?;
    Ok(n)
}

#[tauri::command]
pub fn list_automation_runs(db: State<'_, Db>, board_id: i64, limit: Option<i64>) -> AppResult<Vec<RunOut>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare(
        "SELECT r.id, r.automation_id, a.name, r.card_id, c.title, r.status, r.message, r.created_at \
         FROM automation_runs r JOIN automations a ON a.id = r.automation_id LEFT JOIN cards c ON c.id = r.card_id \
         WHERE a.board_id = ?1 ORDER BY r.id DESC LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![board_id, limit.unwrap_or(100)], |r| {
            Ok(RunOut {
                id: r.get(0)?,
                automation_id: r.get(1)?,
                automation_name: r.get(2)?,
                card_id: r.get(3)?,
                card_title: r.get(4)?,
                status: r.get(5)?,
                message: r.get(6)?,
                created_at: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Bulk edit: apply one action to many cards in a single transaction.
#[tauri::command]
pub fn bulk_update_cards(db: State<'_, Db>, ids: Vec<i64>, action: serde_json::Value) -> AppResult<()> {
    let action: Action = serde_json::from_value(action).map_err(|e| bad(format!("Invalid action: {e}")))?;
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    for id in ids {
        apply_action(&tx, id, &action)?;
    }
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn bulk_delete_cards(db: State<'_, Db>, ids: Vec<i64>) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    for id in ids {
        ops::delete_card(&tx, id)?;
    }
    tx.commit()?;
    Ok(())
}
