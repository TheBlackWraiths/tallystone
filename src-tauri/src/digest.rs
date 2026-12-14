//! Daily or weekly summary posted to a Discord/Slack/JSON webhook the user chooses.
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::State;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DigestConfig {
    pub enabled: bool,
    pub url: String,
    /// "daily" or "weekly" (Mondays).
    pub frequency: String,
    /// Local hour, 0-23.
    pub hour: u32,
    /// Workspace to summarize (0 = all).
    pub workspace_id: i64,
    /// Local date (YYYY-MM-DD) of the last digest sent.
    pub last_sent: String,
}

pub fn config(conn: &Connection) -> DigestConfig {
    db::setting(conn, "digest").ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(DigestConfig {
        frequency: "daily".into(),
        hour: 9,
        ..Default::default()
    })
}

fn bullet(rows: &[(String, String)], max: usize) -> String {
    let mut s: String = rows.iter().take(max).map(|(t, b)| format!("• {t} · _{b}_\n")).collect();
    if rows.len() > max {
        s += &format!("• …and {} more\n", rows.len() - max);
    }
    s
}

/// The digest text (Discord-flavored markdown; Slack conversion happens on send).
pub fn build(conn: &Connection, workspace_id: i64, weekly: bool) -> AppResult<String> {
    let ws = if workspace_id > 0 { "AND b.workspace_id = ?1" } else { "AND ?1 = ?1" };
    let rows = |cond: &str| -> AppResult<Vec<(String, String)>> {
        let sql = format!(
            "SELECT c.title, b.name FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id \
             WHERE c.archived = 0 AND l.archived = 0 AND b.archived = 0 AND c.is_template = 0 {ws} AND {cond} ORDER BY c.due_date, c.priority DESC"
        );
        let mut st = conn.prepare(&sql)?;
        let out = st.query_map([workspace_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    };
    let overdue = rows("c.completed = 0 AND c.due_date < date('now','localtime')")?;
    let today = rows("c.completed = 0 AND c.due_date = date('now','localtime')")?;
    let soon = rows("c.completed = 0 AND c.due_date > date('now','localtime') AND c.due_date <= date('now','localtime','+7 days')")?;
    let window = if weekly { "-7 days" } else { "-1 day" };
    let done: i64 = {
        let sql = format!(
            "SELECT COUNT(*) FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id \
             WHERE c.completed = 1 {ws} AND c.completed_at >= CAST((julianday('now', '{window}') - 2440587.5) * 86400000 AS INTEGER)"
        );
        conn.query_row(&sql, [workspace_id], |r| r.get(0))?
    };
    let scope: String = if workspace_id > 0 {
        conn.query_row("SELECT name FROM workspaces WHERE id = ?1", [workspace_id], |r| r.get(0)).unwrap_or_else(|_| "Tallystone".into())
    } else {
        "Tallystone".into()
    };
    let mut t = format!("**{} digest · {scope}**\n", if weekly { "Weekly" } else { "Daily" });
    t += &format!("✅ {done} card{} completed {}\n", if done == 1 { "" } else { "s" }, if weekly { "this week" } else { "since yesterday" });
    if !overdue.is_empty() {
        t += &format!("\n🔴 **Overdue ({})**\n{}", overdue.len(), bullet(&overdue, 8));
    }
    if !today.is_empty() {
        t += &format!("\n🟡 **Due today ({})**\n{}", today.len(), bullet(&today, 8));
    }
    if !soon.is_empty() {
        t += &format!("\n🗓️ **Due this week ({})**\n{}", soon.len(), bullet(&soon, 8));
    }
    if overdue.is_empty() && today.is_empty() && soon.is_empty() {
        t += "\nNothing due in the next week. 🎉\n";
    }
    Ok(t)
}

/// Background check, once a minute: send when the configured hour arrives.
pub fn start(path: std::path::PathBuf) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(60));
        let Ok(conn) = Connection::open(&path) else { continue };
        let _ = conn.busy_timeout(Duration::from_secs(5));
        let mut cfg = config(&conn);
        if !cfg.enabled || cfg.url.is_empty() {
            continue;
        }
        let Ok((today, hour, weekday)): rusqlite::Result<(String, u32, u32)> = conn.query_row(
            "SELECT date('now','localtime'), CAST(strftime('%H','now','localtime') AS INTEGER), CAST(strftime('%w','now','localtime') AS INTEGER)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ) else {
            continue;
        };
        let weekly = cfg.frequency == "weekly";
        if cfg.last_sent == today || hour < cfg.hour || (weekly && weekday != 1) {
            continue;
        }
        let Ok(text) = build(&conn, cfg.workspace_id, weekly) else { continue };
        // Mark first so a slow or failing webhook can't cause repeats.
        cfg.last_sent = today;
        let _ = db::set_setting(&conn, "digest", &serde_json::to_string(&cfg).unwrap_or_default());
        drop(conn);
        crate::webhooks::post_text_blocking(&cfg.url, &text);
    });
}

#[tauri::command]
pub fn get_digest(db: State<'_, Db>) -> AppResult<DigestConfig> {
    Ok(config(&*db.conn()?))
}

#[tauri::command]
pub fn save_digest(db: State<'_, Db>, config: DigestConfig) -> AppResult<()> {
    if config.enabled && !crate::webhooks::valid_url(&config.url) {
        return Err(bad("Paste a webhook URL that starts with https://"));
    }
    if !["daily", "weekly"].contains(&config.frequency.as_str()) || config.hour > 23 {
        return Err(bad("Invalid schedule"));
    }
    let conn = db.conn()?;
    let mut c = config;
    c.last_sent = self::config(&conn).last_sent;
    db::set_setting(&conn, "digest", &serde_json::to_string(&c)?)?;
    Ok(())
}

/// Build and send now (Test button). Returns the text that was sent.
#[tauri::command]
pub async fn send_digest_now(db: State<'_, Db>, url: String, frequency: String, workspace_id: i64) -> AppResult<String> {
    if !crate::webhooks::valid_url(&url) {
        return Err(bad("Paste a webhook URL that starts with https://"));
    }
    let text = build(&*db.conn()?, workspace_id, frequency == "weekly")?;
    let t = text.clone();
    let (ok, status) = tauri::async_runtime::spawn_blocking(move || crate::webhooks::post_text_blocking(&url, &t))
        .await
        .map_err(|_| bad("Sending failed"))?;
    if !ok {
        return Err(bad(format!("The webhook answered: {status}")));
    }
    Ok(text)
}

#[tauri::command]
pub fn preview_digest(db: State<'_, Db>, frequency: String, workspace_id: i64) -> AppResult<String> {
    build(&*db.conn()?, workspace_id, frequency == "weekly")
}
