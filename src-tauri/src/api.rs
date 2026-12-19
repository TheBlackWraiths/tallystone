//! Optional local REST API (127.0.0.1 only, bearer token auth) for scripts and integrations.
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use crate::models::*;
use crate::{commands::workspace, ops};
use rusqlite::Connection;
use serde::Serialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::State;

static RUNNING: Mutex<Option<(u16, Arc<AtomicBool>)>> = Mutex::new(None);

/// Requests handled at once; more wait their turn in the OS queue.
const MAX_CLIENTS: usize = 8;

/// 32 bytes from the operating system's secure random source, as hex.
pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system random source is unavailable");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Compare without stopping at the first difference, so timing doesn't reveal
/// how much of a guessed token was right.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiStatus {
    running: bool,
    port: u16,
    token: String,
}

fn status(conn: &Connection) -> AppResult<ApiStatus> {
    let token = match db::setting(conn, "apiToken")? {
        Some(t) if !t.is_empty() => t,
        _ => {
            let t = new_token();
            db::set_setting(conn, "apiToken", &t)?;
            t
        }
    };
    let port = db::setting(conn, "apiPort")?.and_then(|p| p.parse().ok()).unwrap_or(4517);
    let running = RUNNING.lock().map(|r| r.is_some()).unwrap_or(false);
    Ok(ApiStatus { running, port, token })
}

fn respond(s: &mut TcpStream, code: u16, body: &str) {
    let reason = match code {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    let _ = write!(
        s,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn json<T: Serialize>(v: AppResult<T>) -> (u16, String) {
    match v {
        Ok(v) => (200, serde_json::to_string(&v).unwrap_or_else(|_| "null".into())),
        Err(e) => (400, serde_json::json!({ "error": e.to_string() }).to_string()),
    }
}

fn route(conn: &Connection, method: &str, path: &str, body: &str) -> (u16, String) {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, parts.as_slice()) {
        ("GET", ["api", "workspaces"]) => json(workspace::workspaces_impl(conn)),
        ("GET", ["api", "boards"]) => json(workspace::boards_impl(conn)),
        ("GET", ["api", "boards", id]) => match id.parse() {
            Ok(id) => json(workspace::board_data_impl(conn, id)),
            Err(_) => (404, r#"{"error":"Not found"}"#.into()),
        },
        ("GET", ["api", "search"]) => {
            let q = query.split('&').find_map(|kv| kv.strip_prefix("q=")).unwrap_or("");
            let q = q.replace('+', " ").replace("%20", " ");
            json(workspace::search_impl(conn, &q))
        }
        ("POST", ["api", "cards"]) => {
            let v: serde_json::Value = match serde_json::from_str(body) {
                Ok(v) => v,
                Err(_) => return (400, r#"{"error":"Invalid JSON"}"#.into()),
            };
            let result = (|| -> AppResult<Card> {
                let list_id = v["listId"].as_i64().ok_or_else(|| bad("listId is required"))?;
                let title = v["title"].as_str().ok_or_else(|| bad("title is required"))?;
                let card = ops::create_card(conn, list_id, title, false)?;
                let patch = ops::CardPatch {
                    description: v["description"].as_str().map(String::from),
                    due_date: v["dueDate"].as_str().map(String::from),
                    priority: v["priority"].as_i64(),
                    ..Default::default()
                };
                ops::update_card(conn, card.id, patch)
            })();
            match result {
                Ok(c) => (201, serde_json::to_string(&c).unwrap_or_default()),
                Err(e) => (400, serde_json::json!({ "error": e.to_string() }).to_string()),
            }
        }
        _ => (404, r#"{"error":"Not found"}"#.into()),
    }
}

fn handle(mut s: TcpStream, conn: &Mutex<Connection>, token: &str) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(match s.try_clone() {
        Ok(c) => c,
        Err(_) => return,
    });
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut it = line.split_whitespace();
    let (method, path) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("/").to_string());
    let mut len = 0usize;
    let mut auth = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).is_err() || h == "\r\n" || h.is_empty() {
            break;
        }
        let lower = h.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0).min(1_000_000);
        }
        if let Some(v) = h.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("authorization")).map(|(_, v)| v.trim()) {
            auth = same(v.as_bytes(), format!("Bearer {token}").as_bytes());
        }
    }
    let mut body = vec![0u8; len];
    if len > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }
    if !auth {
        respond(&mut s, 401, r#"{"error":"Missing or invalid bearer token"}"#);
        return;
    }
    // Only the database work is one at a time; reading and writing happen per client.
    let (code, out) = match conn.lock() {
        Ok(c) => route(&c, &method, &path, &String::from_utf8_lossy(&body)),
        Err(_) => (500, r#"{"error":"Database unavailable"}"#.into()),
    };
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    respond(&mut s, code, &out);
}

fn start(port: u16, token: String) -> AppResult<()> {
    let mut running = RUNNING.lock().map_err(|_| bad("API state unavailable"))?;
    if running.is_some() {
        return Ok(());
    }
    let path = crate::webhooks::DB_PATH.get().cloned().ok_or_else(|| bad("Database path unknown"))?;
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| bad(format!("Could not open port {port}: {e}")))?;
    listener.set_nonblocking(true)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        let Ok(conn) = db::open(&path) else { return };
        let _ = conn.busy_timeout(Duration::from_secs(5));
        let conn = Arc::new(Mutex::new(conn));
        let token = Arc::new(token);
        let busy = Arc::new(AtomicUsize::new(0));
        while !flag.load(Ordering::Relaxed) {
            // A slow client gets its own thread, so it can't hold up the others.
            if busy.load(Ordering::SeqCst) >= MAX_CLIENTS {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            match listener.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let (conn, token, busy) = (conn.clone(), token.clone(), busy.clone());
                    busy.fetch_add(1, Ordering::SeqCst);
                    std::thread::spawn(move || {
                        handle(s, &conn, &token);
                        busy.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                Err(_) => std::thread::sleep(Duration::from_millis(150)),
            }
        }
    });
    *running = Some((port, stop));
    Ok(())
}

fn stop() {
    if let Ok(mut r) = RUNNING.lock() {
        if let Some((_, flag)) = r.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

/// Called at startup: start the server if it was enabled.
pub fn autostart(conn: &Connection) {
    if db::setting(conn, "apiEnabled").ok().flatten().as_deref() == Some("true") {
        if let Ok(s) = status(conn) {
            let _ = start(s.port, s.token);
        }
    }
}

#[tauri::command]
pub fn api_status(db: State<'_, Db>) -> AppResult<ApiStatus> {
    status(&*db.conn()?)
}

#[tauri::command]
pub fn set_api_enabled(db: State<'_, Db>, enabled: bool, port: Option<u16>) -> AppResult<ApiStatus> {
    let conn = db.conn()?;
    if let Some(p) = port {
        if p < 1024 {
            return Err(bad("Use a port between 1024 and 65535"));
        }
        db::set_setting(&conn, "apiPort", &p.to_string())?;
    }
    let was = RUNNING.lock().map(|r| r.is_some()).unwrap_or(false);
    stop();
    if was {
        std::thread::sleep(Duration::from_millis(250));
    }
    let s = status(&conn)?;
    if enabled {
        start(s.port, s.token.clone())?;
    }
    db::set_setting(&conn, "apiEnabled", if enabled { "true" } else { "false" })?;
    status(&conn)
}

#[tauri::command]
pub fn regenerate_api_token(db: State<'_, Db>) -> AppResult<ApiStatus> {
    let conn = db.conn()?;
    db::set_setting(&conn, "apiToken", &new_token())?;
    let was = RUNNING.lock().map(|r| r.is_some()).unwrap_or(false);
    stop();
    let s = status(&conn)?;
    if was {
        // Give the old listener a moment to release the port.
        std::thread::sleep(Duration::from_millis(250));
        start(s.port, s.token)?;
    }
    status(&conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_compared_fully() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert!(same(a.as_bytes(), a.clone().as_bytes()));
        assert!(!same(a.as_bytes(), b.as_bytes()));
        assert!(!same(b"abc", b"ab"));
    }
}
