//! Goals (OKRs): objectives with measurable key results, tracked by number or by linked cards.
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyResult {
    pub id: i64,
    pub goal_id: i64,
    pub title: String,
    /// "number" (manual value) or "cards" (share of linked cards completed).
    pub kind: String,
    pub start_value: f64,
    pub target: f64,
    pub current: f64,
    pub unit: String,
    pub card_ids: Vec<i64>,
    pub cards_done: i64,
    /// 0..1
    pub progress: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: i64,
    pub workspace_id: i64,
    pub title: String,
    pub description: String,
    pub due_date: Option<String>,
    pub color: String,
    pub created_at: i64,
    pub key_results: Vec<KeyResult>,
    pub progress: f64,
}

fn key_results(conn: &Connection, goal_id: i64) -> AppResult<Vec<KeyResult>> {
    let mut st = conn.prepare(
        "SELECT id, goal_id, title, kind, start_value, target, current, unit FROM key_results WHERE goal_id = ?1 ORDER BY position, id",
    )?;
    let mut out: Vec<KeyResult> = st
        .query_map([goal_id], |r| {
            Ok(KeyResult {
                id: r.get(0)?,
                goal_id: r.get(1)?,
                title: r.get(2)?,
                kind: r.get(3)?,
                start_value: r.get(4)?,
                target: r.get(5)?,
                current: r.get(6)?,
                unit: r.get(7)?,
                card_ids: vec![],
                cards_done: 0,
                progress: 0.0,
            })
        })?
        .collect::<Result<_, _>>()?;
    for kr in &mut out {
        kr.card_ids = db::ids(conn, "SELECT card_id FROM key_result_cards WHERE key_result_id = ?1", [kr.id])?;
        kr.cards_done = conn.query_row(
            "SELECT COUNT(*) FROM key_result_cards k JOIN cards c ON c.id = k.card_id WHERE k.key_result_id = ?1 AND c.completed = 1",
            [kr.id],
            |r| r.get(0),
        )?;
        kr.progress = if kr.kind == "cards" {
            if kr.card_ids.is_empty() { 0.0 } else { kr.cards_done as f64 / kr.card_ids.len() as f64 }
        } else if (kr.target - kr.start_value).abs() < f64::EPSILON {
            if kr.current >= kr.target { 1.0 } else { 0.0 }
        } else {
            ((kr.current - kr.start_value) / (kr.target - kr.start_value)).clamp(0.0, 1.0)
        };
    }
    Ok(out)
}

#[tauri::command]
pub fn list_goals(db: State<'_, Db>, workspace_id: i64) -> AppResult<Vec<Goal>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "SELECT id, workspace_id, title, description, due_date, color, created_at FROM goals WHERE workspace_id = ?1 ORDER BY position, id",
    )?;
    let mut goals: Vec<Goal> = st
        .query_map([workspace_id], |r| {
            Ok(Goal {
                id: r.get(0)?,
                workspace_id: r.get(1)?,
                title: r.get(2)?,
                description: r.get(3)?,
                due_date: r.get(4)?,
                color: r.get(5)?,
                created_at: r.get(6)?,
                key_results: vec![],
                progress: 0.0,
            })
        })?
        .collect::<Result<_, _>>()?;
    for g in &mut goals {
        g.key_results = key_results(&conn, g.id)?;
        g.progress = if g.key_results.is_empty() {
            0.0
        } else {
            g.key_results.iter().map(|k| k.progress).sum::<f64>() / g.key_results.len() as f64
        };
    }
    Ok(goals)
}

#[tauri::command]
pub fn save_goal(
    db: State<'_, Db>,
    id: Option<i64>,
    workspace_id: i64,
    title: String,
    description: String,
    due_date: Option<String>,
    color: String,
) -> AppResult<i64> {
    let title = title.trim();
    if title.is_empty() {
        return Err(bad("Give the goal a name"));
    }
    let conn = db.conn()?;
    match id {
        Some(id) => {
            conn.execute(
                "UPDATE goals SET title = ?1, description = ?2, due_date = ?3, color = ?4 WHERE id = ?5",
                params![title, description, due_date, color, id],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO goals (workspace_id, title, description, due_date, color, position, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, (SELECT COALESCE(MAX(position), 0) + 1 FROM goals WHERE workspace_id = ?1), ?6)",
                params![workspace_id, title, description, due_date, color, db::now()],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

#[tauri::command]
pub fn delete_goal(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM goals WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn save_key_result(
    db: State<'_, Db>,
    id: Option<i64>,
    goal_id: i64,
    title: String,
    kind: String,
    start_value: f64,
    target: f64,
    current: f64,
    unit: String,
) -> AppResult<i64> {
    if !["number", "cards"].contains(&kind.as_str()) {
        return Err(bad("Unknown key result type"));
    }
    let title = title.trim();
    if title.is_empty() {
        return Err(bad("Describe the key result"));
    }
    let conn = db.conn()?;
    match id {
        Some(id) => {
            conn.execute(
                "UPDATE key_results SET title = ?1, kind = ?2, start_value = ?3, target = ?4, current = ?5, unit = ?6 WHERE id = ?7",
                params![title, kind, start_value, target, current, unit, id],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO key_results (goal_id, title, kind, start_value, target, current, unit, position) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, (SELECT COALESCE(MAX(position), 0) + 1 FROM key_results WHERE goal_id = ?1))",
                params![goal_id, title, kind, start_value, target, current, unit],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

#[tauri::command]
pub fn set_key_result_value(db: State<'_, Db>, id: i64, current: f64) -> AppResult<()> {
    db.conn()?.execute("UPDATE key_results SET current = ?1 WHERE id = ?2", params![current, id])?;
    Ok(())
}

#[tauri::command]
pub fn delete_key_result(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM key_results WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn toggle_key_result_card(db: State<'_, Db>, key_result_id: i64, card_id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    let n = conn.execute("DELETE FROM key_result_cards WHERE key_result_id = ?1 AND card_id = ?2", [key_result_id, card_id])?;
    if n == 0 {
        conn.execute("INSERT INTO key_result_cards (key_result_id, card_id) VALUES (?1, ?2)", [key_result_id, card_id])?;
    }
    Ok(())
}
