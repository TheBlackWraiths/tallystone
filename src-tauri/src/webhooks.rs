//! Outgoing webhooks: tell another service when cards change.
//!
//! Each webhook picks events and a format: plain JSON for your own tools, or a
//! ready-made Discord / Slack message so posting to a channel needs no code.
//! Deliveries run on background threads with their own DB connection and are
//! recorded so the settings page can show what was sent and whether it worked.
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use crate::models::Webhook;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::State;

pub static DB_PATH: OnceLock<PathBuf> = OnceLock::new();
const FORMATS: &[&str] = &["json", "discord", "slack"];
const KEEP_DELIVERIES: i64 = 50;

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

/// What happened, in one human sentence (used for Discord and Slack).
fn sentence(event: &str, card: &str, board: &str, extra: &str) -> String {
    match event {
        "card.created" => format!("New card **{card}** added to {board}"),
        "card.updated" => format!("**{card}** was updated on {board}"),
        "card.moved" => format!("**{card}** moved to {extra} on {board}"),
        "card.completed" => format!("**{card}** was completed on {board}"),
        "card.archived" => format!("**{card}** was archived on {board}"),
        "card.deleted" => format!("**{card}** was deleted from {board}"),
        "comment.added" => format!("New comment on **{card}** ({board}): {extra}"),
        "ping" => "Tallystone is connected. Card updates will show up here.".to_string(),
        _ => format!("{event}: **{card}** on {board}"),
    }
}

/// Slack reads `<...>` as links and mentions (`<!channel>`, `<@U123>`), so text
/// from cards has its control characters escaped.
fn slack_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A Discord message that can't ping anyone, whatever a card title says
/// (`@everyone`, `@here`, user and role mentions).
fn discord_body(content: &str) -> String {
    json!({ "username": "Tallystone", "content": content, "allowed_mentions": { "parse": [] } }).to_string()
}

/// Build the request body for a webhook's format.
fn body(format: &str, event: &str, data: &Value) -> String {
    let card = data["card"]["title"].as_str().unwrap_or("A card");
    let board = data["boardName"].as_str().unwrap_or("a board");
    let extra = data["listName"].as_str().or(data["comment"]["body"].as_str()).unwrap_or("");
    match format {
        "discord" => discord_body(&sentence(event, card, board, extra)),
        // Slack uses *bold*, not **bold**.
        "slack" => {
            let text = sentence(event, &slack_escape(card), &slack_escape(board), &slack_escape(extra));
            json!({ "text": text.replace("**", "*") }).to_string()
        }
        _ => data.to_string(),
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryResult {
    ok: bool,
    status: String,
    duration_ms: i64,
}

fn send(url: &str, body: &str) -> DeliveryResult {
    let t = Instant::now();
    let (ok, status) = match agent().post(url).set("Content-Type", "application/json").set("User-Agent", "Tallystone-Webhook/1").send_string(body) {
        Ok(r) => (true, format!("{} {}", r.status(), r.status_text())),
        Err(ureq::Error::Status(code, r)) => (false, format!("{code} {}", r.status_text())),
        Err(e) => (
            false,
            match e.kind() {
                ureq::ErrorKind::Dns => "Address not found".to_string(),
                ureq::ErrorKind::ConnectionFailed => "Could not connect".to_string(),
                ureq::ErrorKind::Io => "Timed out".to_string(),
                _ => "Request failed".to_string(),
            },
        ),
    };
    DeliveryResult { ok, status, duration_ms: t.elapsed().as_millis() as i64 }
}

fn record(c: &Connection, id: i64, event: &str, r: &DeliveryResult, body: &str) {
    let payload: String = body.chars().take(4000).collect();
    let _ = c.execute(
        "INSERT INTO webhook_deliveries (webhook_id, event, ok, status, duration_ms, payload, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, event, r.ok, r.status, r.duration_ms, payload, db::now()],
    );
    let _ = c.execute("UPDATE webhooks SET last_status = ?1 WHERE id = ?2", params![format!("{} · {}", r.status, db::now()), id]);
    let _ = c.execute(
        "DELETE FROM webhook_deliveries WHERE webhook_id = ?1 AND id NOT IN \
         (SELECT id FROM webhook_deliveries WHERE webhook_id = ?1 ORDER BY id DESC LIMIT ?2)",
        params![id, KEEP_DELIVERIES],
    );
}

/// Body for posting plain text to a chat webhook, picked from the URL.
pub fn text_body(url: &str, text: &str) -> String {
    let u = url.to_lowercase();
    if u.contains("discord.com/api/webhooks") || u.contains("discordapp.com/api/webhooks") {
        let content: String = text.chars().take(1990).collect();
        discord_body(&content)
    } else if u.contains("hooks.slack.com") {
        json!({ "text": slack_escape(text).replace("**", "*") }).to_string()
    } else {
        json!({ "text": text }).to_string()
    }
}

pub fn valid_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Post text to a Discord/Slack/JSON webhook URL. Blocking; returns (ok, status).
pub fn post_text_blocking(url: &str, text: &str) -> (bool, String) {
    let r = send(url, &text_body(url, text));
    (r.ok, r.status)
}

/// Post text in the background (automations).
pub fn post_text(url: String, text: String) {
    std::thread::spawn(move || {
        let _ = post_text_blocking(&url, &text);
    });
}

fn deliver(id: i64, url: String, event: String, body: String) {
    std::thread::spawn(move || {
        let r = send(&url, &body);
        if let Some(path) = DB_PATH.get() {
            if let Ok(c) = Connection::open(path) {
                let _ = c.busy_timeout(Duration::from_secs(5));
                record(&c, id, &event, &r, &body);
            }
        }
    });
}

/// The JSON payload for a card event (also the source for Discord/Slack text).
fn event_data(conn: &Connection, event: &str, card_id: i64) -> AppResult<Value> {
    let card = db::get_card(conn, card_id)?;
    let board_name: String = conn.query_row("SELECT name FROM boards WHERE id = ?1", [card.board_id], |r| r.get(0)).unwrap_or_default();
    let list_name: String = conn.query_row("SELECT name FROM lists WHERE id = ?1", [card.list_id], |r| r.get(0)).unwrap_or_default();
    let mut v = json!({ "event": event, "timestamp": db::now(), "boardId": card.board_id, "boardName": board_name, "listName": list_name, "card": card });
    if event == "comment.added" {
        let c: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT c.body, m.name FROM comments c LEFT JOIN members m ON m.id = c.member_id WHERE c.card_id = ?1 ORDER BY c.id DESC LIMIT 1",
                [card_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((body, author)) = c {
            v["comment"] = json!({ "body": body, "author": author });
        }
    }
    Ok(v)
}

/// Fire-and-forget: errors never affect the triggering operation.
pub fn emit(conn: &Connection, event: &str, card_id: i64) {
    let _ = (|| -> AppResult<()> {
        let mut stmt = conn.prepare_cached("SELECT id, url, events, format FROM webhooks WHERE enabled = 1")?;
        let hooks = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let hooks: Vec<_> = hooks.into_iter().filter(|h| matches(&h.2, event)).collect();
        if hooks.is_empty() {
            return Ok(());
        }
        let data = event_data(conn, event, card_id)?;
        for (id, url, _, format) in hooks {
            deliver(id, url, event.to_string(), body(&format, event, &data));
        }
        Ok(())
    })();
}

#[tauri::command]
pub fn list_webhooks(db: State<'_, Db>) -> AppResult<Vec<Webhook>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT id, url, events, enabled, last_status, created_at, name, format FROM webhooks ORDER BY id")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Webhook {
                id: r.get(0)?, url: r.get(1)?, events: r.get(2)?, enabled: r.get(3)?, last_status: r.get(4)?, created_at: r.get(5)?,
                name: r.get(6)?, format: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn save_webhook(
    db: State<'_, Db>,
    id: Option<i64>,
    name: String,
    url: String,
    events: String,
    format: String,
    enabled: bool,
) -> AppResult<i64> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(bad("The address must start with https:// (or http://)"));
    }
    if !FORMATS.contains(&format.as_str()) {
        return Err(bad("Unknown message format"));
    }
    let events = if events.trim().is_empty() { "*".to_string() } else { events.trim().to_string() };
    let name: String = name.trim().chars().take(60).collect();
    let conn = db.conn()?;
    match id {
        Some(id) => {
            conn.execute(
                "UPDATE webhooks SET name = ?1, url = ?2, events = ?3, format = ?4, enabled = ?5 WHERE id = ?6",
                params![name, url, events, format, enabled, id],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO webhooks (name, url, events, format, enabled, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![name, url, events, format, enabled, db::now()],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

#[tauri::command]
pub fn delete_webhook(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM webhooks WHERE id = ?1", [id])?;
    Ok(())
}

/// Send a test message now and report how it went.
#[tauri::command]
pub async fn test_webhook(db: State<'_, Db>, id: i64) -> AppResult<DeliveryResult> {
    let (url, format): (String, String) = db.conn()?.query_row("SELECT url, format FROM webhooks WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let body = body(&format, "ping", &json!({ "event": "ping", "timestamp": db::now(), "message": "Test from Tallystone" }));
    let b = body.clone();
    let r = tauri::async_runtime::spawn_blocking(move || send(&url, &b)).await.map_err(|e| bad(e.to_string()))?;
    record(&*db.conn()?, id, "ping", &r, &body);
    Ok(r)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    id: i64,
    event: String,
    ok: bool,
    status: String,
    duration_ms: i64,
    payload: String,
    created_at: i64,
}

#[tauri::command]
pub fn list_webhook_deliveries(db: State<'_, Db>, webhook_id: i64) -> AppResult<Vec<Delivery>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "SELECT id, event, ok, status, duration_ms, payload, created_at FROM webhook_deliveries WHERE webhook_id = ?1 ORDER BY id DESC LIMIT 20",
    )?;
    let rows = st
        .query_map([webhook_id], |r| {
            Ok(Delivery { id: r.get(0)?, event: r.get(1)?, ok: r.get(2)?, status: r.get(3)?, duration_ms: r.get(4)?, payload: r.get(5)?, created_at: r.get(6)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// What a webhook would send for an event, using a recent card as the example.
#[tauri::command]
pub fn preview_webhook(db: State<'_, Db>, format: String, event: String) -> AppResult<String> {
    let conn = db.conn()?;
    let card_id: Option<i64> = conn.query_row("SELECT id FROM cards ORDER BY updated_at DESC LIMIT 1", [], |r| r.get(0)).optional()?;
    let data = match card_id {
        Some(id) => event_data(&conn, &event, id)?,
        None => json!({ "event": event, "timestamp": db::now(), "card": { "title": "Example card" }, "boardName": "Example board" }),
    };
    let b = body(&format, &event, &data);
    Ok(serde_json::from_str::<Value>(&b).map(|v| serde_json::to_string_pretty(&v).unwrap_or(b.clone())).unwrap_or(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_messages_cant_ping() {
        let data = json!({ "card": { "title": "@everyone <!channel> & <@U1>" }, "boardName": "B" });
        let d: Value = serde_json::from_str(&body("discord", "card.created", &data)).unwrap();
        assert_eq!(d["allowed_mentions"]["parse"], json!([]));
        let sl: Value = serde_json::from_str(&body("slack", "card.created", &data)).unwrap();
        let t = sl["text"].as_str().unwrap();
        assert!(!t.contains('<') && t.contains("&lt;!channel&gt;") && t.contains("&amp;"));
        let d: Value = serde_json::from_str(&text_body("https://discord.com/api/webhooks/1/x", "@here")).unwrap();
        assert_eq!(d["allowed_mentions"]["parse"], json!([]));
        let sl: Value = serde_json::from_str(&text_body("https://hooks.slack.com/services/x", "<!here>")).unwrap();
        assert_eq!(sl["text"], "&lt;!here&gt;");
    }
}
