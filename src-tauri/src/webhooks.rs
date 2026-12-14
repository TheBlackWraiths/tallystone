//! Outgoing webhooks. Deliveries run on background threads with their own DB connection.
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use crate::models::Webhook;
use rusqlite::{params, Connection};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::State;

pub static DB_PATH: OnceLock<PathBuf> = OnceLock::new();

fn matches(events: &str, event: &str) -> bool {
    events.split(',').map(str::trim).any(|e| e == "*" || e == event || (e.ends_with(".*") && event.starts_with(&e[..e.len() - 1])))
}

fn agent() -> ureq::Agent {
    let mut b = ureq::AgentBuilder::new().timeout(Duration::from_secs(10));
    if let Ok(tls) = native_tls::TlsConnector::new() {
        b = b.tls_connector(Arc::new(tls));
    }
    b.build()
}

fn deliver(id: i64, url: String, body: String) {
    std::thread::spawn(move || {
        let status = match agent().post(&url).set("Content-Type", "application/json").set("User-Agent", "Tallystone-Webhook/1").send_string(&body) {
            Ok(r) => format!("{} OK", r.status()),
            Err(ureq::Error::Status(code, _)) => format!("{code} error"),
            Err(e) => format!("failed: {e}"),
        };
        if let Some(path) = DB_PATH.get() {
            if let Ok(c) = Connection::open(path) {
                let _ = c.busy_timeout(Duration::from_secs(5));
                let _ = c.execute("UPDATE webhooks SET last_status = ?1 WHERE id = ?2", params![format!("{status} · {}", db::now()), id]);
            }
        }
    });
}

/// Fire-and-forget: errors never affect the triggering operation.
pub fn emit(conn: &Connection, event: &str, card_id: i64) {
    let _ = (|| -> AppResult<()> {
        let mut stmt = conn.prepare_cached("SELECT id, url, events FROM webhooks WHERE enabled = 1")?;
        let hooks = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let hooks: Vec<_> = hooks.into_iter().filter(|h| matches(&h.2, event)).collect();
        if hooks.is_empty() {
            return Ok(());
        }
        let card = db::get_card(conn, card_id)?;
        let body = serde_json::json!({ "event": event, "timestamp": db::now(), "boardId": card.board_id, "card": card }).to_string();
        for (id, url, _) in hooks {
            deliver(id, url, body.clone());
        }
        Ok(())
    })();
}

#[tauri::command]
pub fn list_webhooks(db: State<'_, Db>) -> AppResult<Vec<Webhook>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT id, url, events, enabled, last_status, created_at FROM webhooks ORDER BY id")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Webhook { id: r.get(0)?, url: r.get(1)?, events: r.get(2)?, enabled: r.get(3)?, last_status: r.get(4)?, created_at: r.get(5)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn save_webhook(db: State<'_, Db>, id: Option<i64>, url: String, events: String, enabled: bool) -> AppResult<()> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(bad("Webhook URL must start with http:// or https://"));
    }
    let events = if events.trim().is_empty() { "*".to_string() } else { events.trim().to_string() };
    let conn = db.conn()?;
    match id {
        Some(id) => conn.execute("UPDATE webhooks SET url = ?1, events = ?2, enabled = ?3 WHERE id = ?4", params![url, events, enabled, id])?,
        None => conn.execute("INSERT INTO webhooks (url, events, enabled, created_at) VALUES (?1, ?2, ?3, ?4)", params![url, events, enabled, db::now()])?,
    };
    Ok(())
}

#[tauri::command]
pub fn delete_webhook(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM webhooks WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn test_webhook(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let url: String = db.conn()?.query_row("SELECT url FROM webhooks WHERE id = ?1", [id], |r| r.get(0))?;
    let body = serde_json::json!({ "event": "ping", "timestamp": db::now() }).to_string();
    deliver(id, url, body);
    Ok(())
}
