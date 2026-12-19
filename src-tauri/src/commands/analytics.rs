//! Reporting over a board, a workspace or everything.
use crate::db::Db;
use crate::error::AppResult;
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::State;

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    total: i64,
    completed: i64,
    overdue: i64,
    due_today: i64,
    due_week: i64,
    unscheduled: i64,
    blocked: i64,
    estimate_minutes: i64,
    logged_minutes: i64,
    avg_cycle_hours: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    id: i64,
    name: String,
    color: String,
    open: i64,
    done: i64,
    overdue: i64,
    estimate: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    date: String,
    created: i64,
    completed: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analytics {
    totals: Totals,
    by_priority: Vec<Bucket>,
    by_list: Vec<Bucket>,
    by_member: Vec<Bucket>,
    by_label: Vec<Bucket>,
    by_board: Vec<Bucket>,
    daily: Vec<Day>,
}

const BUCKET_COLS: &str = "COALESCE(SUM(c.completed = 0), 0), COALESCE(SUM(c.completed = 1), 0), \
    COALESCE(SUM(c.completed = 0 AND c.due_date < date('now','localtime')), 0), COALESCE(SUM(CASE WHEN c.completed = 0 THEN c.estimate ELSE 0 END), 0)";

fn buckets(conn: &Connection, sql: &str, scope: &str, p: &[&dyn rusqlite::ToSql]) -> AppResult<Vec<Bucket>> {
    let sql = sql.replace("{B}", BUCKET_COLS).replace("{S}", scope);
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(p, |r| {
            Ok(Bucket {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                open: r.get(3)?,
                done: r.get(4)?,
                overdue: r.get(5)?,
                estimate: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn get_analytics(db: State<'_, Db>, workspace_id: Option<i64>, board_id: Option<i64>, days: Option<i64>) -> AppResult<Analytics> {
    let conn = db.conn()?;
    // Scope: cards c joined with lists l. ?1 = board id, ?2 = workspace id (NULL means "any").
    let scope = "c.archived = 0 AND c.is_template = 0 AND l.archived = 0 AND (?1 IS NULL OR l.board_id = ?1) \
        AND l.board_id IN (SELECT id FROM boards WHERE archived = 0 AND (?2 IS NULL OR workspace_id = ?2))";
    let p: [&dyn rusqlite::ToSql; 2] = [&board_id, &workspace_id];
    let base = "FROM cards c JOIN lists l ON l.id = c.list_id";

    let totals = conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(c.completed), 0), \
             COALESCE(SUM(c.completed = 0 AND c.due_date < date('now','localtime')), 0), \
             COALESCE(SUM(c.completed = 0 AND c.due_date = date('now','localtime')), 0), \
             COALESCE(SUM(c.completed = 0 AND c.due_date BETWEEN date('now','localtime') AND date('now','localtime','+7 days')), 0), \
             COALESCE(SUM(c.completed = 0 AND c.due_date IS NULL), 0), \
             COALESCE(SUM(c.completed = 0 AND EXISTS (SELECT 1 FROM card_dependencies d JOIN cards x ON x.id = d.depends_on_id WHERE d.card_id = c.id AND x.completed = 0)), 0), \
             COALESCE(SUM(CASE WHEN c.completed = 0 THEN c.estimate ELSE 0 END), 0), \
             COALESCE((SELECT SUM(t.ended_at - t.started_at) / 60000 FROM time_entries t WHERE t.ended_at IS NOT NULL AND t.card_id IN (SELECT c.id {base} WHERE {scope})), 0), \
             COALESCE(AVG(CASE WHEN c.completed = 1 AND c.completed_at IS NOT NULL THEN (c.completed_at - c.created_at) / 3600000.0 END), 0) \
             {base} WHERE {scope}"
        ),
        p,
        |r| {
            Ok(Totals {
                total: r.get(0)?,
                completed: r.get(1)?,
                overdue: r.get(2)?,
                due_today: r.get(3)?,
                due_week: r.get(4)?,
                unscheduled: r.get(5)?,
                blocked: r.get(6)?,
                estimate_minutes: r.get(7)?,
                logged_minutes: r.get(8)?,
                avg_cycle_hours: r.get(9)?,
            })
        },
    )?;

    let by_priority = buckets(
        &conn,
        "SELECT c.priority, '', '', {B} FROM cards c JOIN lists l ON l.id = c.list_id WHERE {S} GROUP BY c.priority ORDER BY c.priority DESC",
        scope,
        &p,
    )?;
    let by_list = if board_id.is_some() {
        buckets(
            &conn,
            "SELECT l.id, l.name, l.color, {B} FROM lists l LEFT JOIN cards c ON c.list_id = l.id AND c.archived = 0 AND c.is_template = 0 \
             WHERE l.archived = 0 AND l.board_id = ?1 AND (?2 IS NULL OR 1) GROUP BY l.id ORDER BY l.position",
            scope,
            &p,
        )?
    } else {
        vec![]
    };
    let by_member = buckets(
        &conn,
        "SELECT COALESCE(m.id, 0), COALESCE(m.name, 'Unassigned'), COALESCE(m.color, ''), {B} FROM cards c JOIN lists l ON l.id = c.list_id \
         LEFT JOIN card_members cm ON cm.card_id = c.id LEFT JOIN members m ON m.id = cm.member_id \
         WHERE {S} GROUP BY m.id ORDER BY m.id IS NULL, m.name",
        scope,
        &p,
    )?;
    let by_label = buckets(
        &conn,
        "SELECT lb.id, lb.name, lb.color, {B} FROM cards c JOIN lists l ON l.id = c.list_id \
         JOIN card_labels cl ON cl.card_id = c.id JOIN labels lb ON lb.id = cl.label_id \
         WHERE {S} GROUP BY lb.id ORDER BY COUNT(*) DESC LIMIT 12",
        scope,
        &p,
    )?;
    let by_board = if board_id.is_none() {
        buckets(
            &conn,
            "SELECT b.id, b.name, b.background, {B} FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id \
             WHERE {S} GROUP BY b.id ORDER BY b.name",
            scope,
            &p,
        )?
    } else {
        vec![]
    };

    let days = days.unwrap_or(14).clamp(7, 90);
    let mut daily = Vec::new();
    let mut stmt = conn.prepare(&format!(
        "WITH RECURSIVE d(day, n) AS (SELECT date('now','localtime', ?3), 0 UNION ALL SELECT date(day, '+1 day'), n + 1 FROM d WHERE n < ?4) \
         SELECT d.day, \
           (SELECT COUNT(*) {base} WHERE {scope} AND date(c.created_at / 1000, 'unixepoch', 'localtime') = d.day), \
           (SELECT COUNT(*) {base} WHERE {scope} AND c.completed = 1 AND date(c.completed_at / 1000, 'unixepoch', 'localtime') = d.day) \
         FROM d ORDER BY d.day"
    ))?;
    let rows = stmt.query_map(params![board_id, workspace_id, format!("-{} days", days - 1), days - 1], |r| {
        Ok(Day { date: r.get(0)?, created: r.get(1)?, completed: r.get(2)? })
    })?;
    for r in rows {
        daily.push(r?);
    }
    Ok(Analytics { totals, by_priority, by_list, by_member, by_label, by_board, daily })
}
