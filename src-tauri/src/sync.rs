//! Community sync: keeps shared boards in step with a Tallystone community server.
//!
//! Local edits are captured by SQLite triggers (see `db::migration_v3`), which give
//! every row a global `uid` and mark it dirty. A background loop pushes dirty rows
//! and deletions, then pulls everything newer than each board's cursor. Conflicts
//! resolve per row by last write (`sync_at`). Automations, time tracking, webhooks,
//! notifications and attachments stay local.

use crate::db::{self, now, Db};
use crate::error::{bad, AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

const LOOP_SECS: u64 = 4;
const KIND_ORDER: &[&str] = &["board", "field", "milestone", "label", "list", "card", "checklist", "comment"];

static WAKE: OnceLock<Mutex<mpsc::Sender<()>>> = OnceLock::new();
static STATUS: Mutex<RunState> = Mutex::new(RunState { last_sync: None, last_error: None });
static HOST: Mutex<Option<tallystone_server::Running>> = Mutex::new(None);

struct RunState {
    last_sync: Option<i64>,
    last_error: Option<String>,
}

fn table(kind: &str) -> Option<&'static str> {
    db::SYNC_TABLES.iter().find(|(_, k, _)| *k == kind).map(|(t, _, _)| *t)
}

// ---------------------------------------------------------------------------
// Small helpers

pub fn meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM sync_meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

fn set_meta(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO sync_meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn del_meta(conn: &Connection, key: &str) -> AppResult<()> {
    conn.execute("DELETE FROM sync_meta WHERE key = ?1", [key])?;
    Ok(())
}

/// While alive, local triggers ignore writes (used when applying remote data).
struct Applying<'a>(&'a Connection);
impl<'a> Applying<'a> {
    fn new(conn: &'a Connection) -> AppResult<Self> {
        conn.execute("UPDATE sync_ctl SET applying = 1 WHERE id = 1", [])?;
        Ok(Applying(conn))
    }
}
impl Drop for Applying<'_> {
    fn drop(&mut self) {
        let _ = self.0.execute("UPDATE sync_ctl SET applying = 0 WHERE id = 1", []);
    }
}

struct Session {
    url: String,
    token: String,
}

fn session(conn: &Connection) -> Option<Session> {
    if meta(conn, "revoked").is_some() {
        return None;
    }
    Some(Session { url: meta(conn, "url")?, token: meta(conn, "token")? })
}

fn http(method: &str, url: &str, token: Option<&str>, body: Option<Value>) -> AppResult<Value> {
    http_t(method, url, token, body, 20)
}

fn http_t(method: &str, url: &str, token: Option<&str>, body: Option<Value>, secs: u64) -> AppResult<Value> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(secs.min(5)))
        .timeout(Duration::from_secs(secs))
        .build();
    let mut req = agent.request(method, url);
    if let Some(t) = token {
        req = req.set("Authorization", &format!("Bearer {t}"));
    }
    let res = match body {
        Some(b) => req.send_json(b),
        None => req.call(),
    };
    match res {
        Ok(r) => r.into_json::<Value>().map_err(|e| bad(format!("The server sent an invalid response: {e}"))),
        Err(ureq::Error::Status(code, r)) => {
            let v: Value = r.into_json().unwrap_or(Value::Null);
            let msg = v["error"].as_str().map(String::from).unwrap_or_else(|| format!("Server returned HTTP {code}"));
            Err(if code == 401 { AppError::Msg(format!("UNAUTHORIZED: {msg}")) } else { bad(msg) })
        }
        Err(e) => {
            let host = url.split('/').take(3).collect::<Vec<_>>().join("/");
            let why = match e.kind() {
                ureq::ErrorKind::Dns => "the address could not be found",
                ureq::ErrorKind::ConnectionFailed => "it is not responding",
                ureq::ErrorKind::Io => "the connection timed out or dropped",
                _ => "the request failed",
            };
            Err(bad(format!("Can't reach the community server at {host}: {why}. Check that it is running and the address is right.")))
        }
    }
}

/// Timeout for requests the UI waits on.
const UI_TIMEOUT: u64 = 8;

/// Run blocking network work off the main thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| bad(format!("Background task failed: {e}")))?
}

/// Call the community API. Reads the session under the DB lock, then releases it
/// before touching the network so a slow or offline server never blocks the app.
async fn api(db: &Db, method: &'static str, path: String, body: Option<Value>) -> AppResult<Value> {
    let sess = {
        let conn = db.conn()?;
        session(&conn).ok_or_else(|| bad("Not connected to a community"))?
    };
    blocking(move || {
        http_t(method, &format!("{}{path}", sess.url), Some(&sess.token), body, UI_TIMEOUT)
            .map_err(|e| bad(e.to_string().trim_start_matches("UNAUTHORIZED: ").to_string()))
    })
    .await
}

pub fn wake() {
    if let Some(tx) = WAKE.get() {
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(());
        }
    }
}

/// Split an invite link like `https://host:7420/join/<code>` into (base url, code).
fn parse_invite(link: &str) -> AppResult<(String, String)> {
    let link = link.trim();
    let (base, code) = link
        .rsplit_once("/join/")
        .ok_or_else(|| bad("Paste the full invite link, e.g. https://example.com/join/abc123"))?;
    let base = base.trim_end_matches('/');
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err(bad("Invite links start with http:// or https://"));
    }
    let code = code.trim_matches('/').to_string();
    if code.is_empty() {
        return Err(bad("The invite link has no code"));
    }
    Ok((base.to_string(), code))
}

// ---------------------------------------------------------------------------
// Push: serialize dirty rows

struct Dirty {
    kind: &'static str,
    id: i64,
    seq: i64,
}

fn uid_of(conn: &Connection, table: &str, id: Option<i64>) -> AppResult<Value> {
    let Some(id) = id else { return Ok(Value::Null) };
    Ok(conn
        .query_row(&format!("SELECT uid FROM {table} WHERE id = ?1"), [id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten()
        .map(Value::String)
        .unwrap_or(Value::Null))
}

fn uids(conn: &Connection, sql: &str, id: i64) -> AppResult<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    let v = st.query_map([id], |r| r.get::<_, Option<String>>(0))?.filter_map(|r| r.ok().flatten()).collect();
    Ok(v)
}

fn payload(conn: &Connection, kind: &str, id: i64) -> AppResult<Value> {
    Ok(match kind {
        "board" => conn.query_row(
            "SELECT name, description, background, archived, default_view, list_width FROM boards WHERE id = ?1",
            [id],
            |r| {
                Ok(json!({ "name": r.get::<_, String>(0)?, "description": r.get::<_, String>(1)?, "background": r.get::<_, String>(2)?,
                    "archived": r.get::<_, bool>(3)?, "defaultView": r.get::<_, String>(4)?, "listWidth": r.get::<_, i64>(5)? }))
            },
        )?,
        "list" => conn.query_row(
            "SELECT name, position, wip_limit, archived, color, is_done FROM lists WHERE id = ?1",
            [id],
            |r| {
                Ok(json!({ "name": r.get::<_, String>(0)?, "position": r.get::<_, i64>(1)?, "wipLimit": r.get::<_, i64>(2)?,
                    "archived": r.get::<_, bool>(3)?, "color": r.get::<_, String>(4)?, "isDone": r.get::<_, bool>(5)? }))
            },
        )?,
        "label" => conn.query_row("SELECT name, color FROM labels WHERE id = ?1", [id], |r| {
            Ok(json!({ "name": r.get::<_, String>(0)?, "color": r.get::<_, String>(1)? }))
        })?,
        "milestone" => conn.query_row("SELECT name, due_date, completed FROM milestones WHERE id = ?1", [id], |r| {
            Ok(json!({ "name": r.get::<_, String>(0)?, "dueDate": r.get::<_, Option<String>>(1)?, "completed": r.get::<_, bool>(2)? }))
        })?,
        "field" => conn.query_row("SELECT name, kind, options, position FROM custom_fields WHERE id = ?1", [id], |r| {
            Ok(json!({ "name": r.get::<_, String>(0)?, "kind": r.get::<_, String>(1)?, "options": r.get::<_, String>(2)?, "position": r.get::<_, i64>(3)? }))
        })?,
        "card" => {
            let (list_id, milestone_id, mut v) = conn.query_row(
                "SELECT list_id, milestone_id, title, description, priority, due_date, start_date, completed, completed_at, archived, \
                 position, estimate, recurrence, created_at FROM cards WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        json!({ "title": r.get::<_, String>(2)?, "description": r.get::<_, String>(3)?, "priority": r.get::<_, i64>(4)?,
                            "dueDate": r.get::<_, Option<String>>(5)?, "startDate": r.get::<_, Option<String>>(6)?,
                            "completed": r.get::<_, bool>(7)?, "completedAt": r.get::<_, Option<i64>>(8)?, "archived": r.get::<_, bool>(9)?,
                            "position": r.get::<_, i64>(10)?, "estimate": r.get::<_, i64>(11)?, "recurrence": r.get::<_, String>(12)?,
                            "createdAt": r.get::<_, i64>(13)? }),
                    ))
                },
            )?;
            v["listUid"] = uid_of(conn, "lists", Some(list_id))?;
            v["milestoneUid"] = uid_of(conn, "milestones", milestone_id)?;
            v["labelUids"] = json!(uids(conn, "SELECT l.uid FROM card_labels cl JOIN labels l ON l.id = cl.label_id WHERE cl.card_id = ?1", id)?);
            v["memberUids"] = json!(uids(conn, "SELECT m.uid FROM card_members cm JOIN members m ON m.id = cm.member_id WHERE cm.card_id = ?1", id)?);
            v["dependsOn"] = json!(uids(conn, "SELECT c.uid FROM card_dependencies d JOIN cards c ON c.id = d.depends_on_id WHERE d.card_id = ?1", id)?);
            let mut fields = Map::new();
            let mut st = conn.prepare("SELECT f.uid, v.value FROM card_field_values v JOIN custom_fields f ON f.id = v.field_id WHERE v.card_id = ?1")?;
            for row in st.query_map([id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?)))? {
                if let (Some(k), val) = row? {
                    fields.insert(k, Value::String(val));
                }
            }
            v["fields"] = Value::Object(fields);
            v
        }
        "checklist" => {
            let (card_id, parent_id, mut v) = conn.query_row(
                "SELECT card_id, parent_id, text, done, position FROM checklist_items WHERE id = ?1",
                [id],
                |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?,
                        json!({ "text": r.get::<_, String>(2)?, "done": r.get::<_, bool>(3)?, "position": r.get::<_, i64>(4)? })))
                },
            )?;
            v["cardUid"] = uid_of(conn, "cards", Some(card_id))?;
            v["parentUid"] = uid_of(conn, "checklist_items", parent_id)?;
            v
        }
        "comment" => {
            let (card_id, member_id, mut v) = conn.query_row(
                "SELECT card_id, member_id, body, created_at FROM comments WHERE id = ?1",
                [id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, json!({ "body": r.get::<_, String>(2)?, "createdAt": r.get::<_, i64>(3)? }))),
            )?;
            v["cardUid"] = uid_of(conn, "cards", Some(card_id))?;
            v["authorUid"] = uid_of(conn, "members", member_id)?;
            v
        }
        _ => Value::Null,
    })
}

/// `FROM ... WHERE` clause selecting a board's rows of one kind, aliased `x`.
fn board_from(kind: &str) -> &'static str {
    match kind {
        "board" => "FROM boards x WHERE x.id = ?1",
        "list" => "FROM lists x WHERE x.board_id = ?1",
        "label" => "FROM labels x WHERE x.board_id = ?1",
        "milestone" => "FROM milestones x WHERE x.board_id = ?1",
        "field" => "FROM custom_fields x WHERE x.board_id = ?1",
        "card" => "FROM cards x JOIN lists l ON l.id = x.list_id WHERE l.board_id = ?1",
        "checklist" => "FROM checklist_items x JOIN cards c ON c.id = x.card_id JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1",
        "comment" => "FROM comments x JOIN cards c ON c.id = x.card_id JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1",
        _ => "FROM boards x WHERE 0",
    }
}

fn board_row_ids(conn: &Connection, kind: &str, board_id: i64) -> AppResult<Vec<i64>> {
    db::ids(conn, &format!("SELECT x.id {}", board_from(kind)), [board_id])
}

struct Outgoing {
    changes: Vec<Value>,
    dirty: HashMap<(String, String), Dirty>,
    cursors: Map<String, Value>,
}

fn collect(conn: &Connection) -> AppResult<Outgoing> {
    let mut out = Outgoing { changes: vec![], dirty: HashMap::new(), cursors: Map::new() };
    let mut st = conn.prepare("SELECT s.board_id, b.uid, s.cursor FROM sync_boards s JOIN boards b ON b.id = s.board_id")?;
    let boards: Vec<(i64, String, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    for (board_id, board_uid, cursor) in boards {
        out.cursors.insert(board_uid.clone(), json!(cursor));
        for kind in KIND_ORDER {
            let mut st = conn.prepare(&format!("SELECT x.id, x.uid, x.sync_dirty, x.sync_at {} AND x.sync_dirty > 0", board_from(kind)))?;
            let rows: Vec<(i64, Option<String>, i64, i64)> =
                st.query_map([board_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
            for (id, uid, seq, at) in rows {
                let Some(uid) = uid else { continue };
                let data = payload(conn, kind, id)?;
                out.changes.push(json!({ "kind": kind, "uid": uid, "boardUid": board_uid, "data": data, "updatedAt": at.max(1) }));
                out.dirty.insert((kind.to_string(), uid), Dirty { kind, id, seq });
            }
        }
    }
    let mut st = conn.prepare("SELECT kind, uid, deleted_at FROM sync_tombstones")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
        let (kind, uid, at) = row?;
        out.changes.push(json!({ "kind": kind, "uid": uid, "boardUid": "", "data": {}, "updatedAt": at, "deleted": true }));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Pull: apply remote entities

fn local(conn: &Connection, kind: &str, uid: &str) -> AppResult<Option<(i64, i64)>> {
    let t = table(kind).ok_or_else(|| bad("unknown kind"))?;
    Ok(conn.query_row(&format!("SELECT id, sync_at FROM {t} WHERE uid = ?1"), [uid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

fn id_by_uid(conn: &Connection, table: &str, uid: &Value) -> AppResult<Option<i64>> {
    let Some(uid) = uid.as_str().filter(|s| !s.is_empty()) else { return Ok(None) };
    Ok(conn.query_row(&format!("SELECT id FROM {table} WHERE uid = ?1"), [uid], |r| r.get(0)).optional()?)
}

fn linked_board(conn: &Connection, board_uid: &str) -> AppResult<Option<i64>> {
    Ok(conn
        .query_row("SELECT b.id FROM boards b JOIN sync_boards s ON s.board_id = b.id WHERE b.uid = ?1", [board_uid], |r| r.get(0))
        .optional()?)
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}
fn os(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().filter(|x| !x.is_empty()).map(String::from)
}
fn i(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or(0)
}
fn b(v: &Value, k: &str) -> bool {
    v[k].as_bool().unwrap_or(false)
}

enum Applied {
    Done(Option<i64>), // board id touched
    MissingParent,
}

fn apply_one(conn: &Connection, e: &Value, unlinked: &mut Vec<i64>) -> AppResult<Applied> {
    let kind = e["kind"].as_str().unwrap_or("");
    let uid = e["uid"].as_str().unwrap_or("");
    let board_uid = e["boardUid"].as_str().unwrap_or("");
    let at = e["updatedAt"].as_i64().unwrap_or(0);
    let d = &e["data"];
    let Some(t) = table(kind) else { return Ok(Applied::Done(None)) };
    let existing = local(conn, kind, uid)?;
    let board_id = linked_board(conn, board_uid)?;

    if e["deleted"].as_bool().unwrap_or(false) {
        if let Some((id, _)) = existing {
            if kind == "board" {
                forget_board(conn, id)?;
                unlinked.push(id);
                return Ok(Applied::Done(Some(id)));
            }
            conn.execute(&format!("DELETE FROM {t} WHERE id = ?1"), [id])?;
        }
        return Ok(Applied::Done(board_id));
    }
    if let Some((_, local_at)) = existing {
        if local_at >= at {
            return Ok(Applied::Done(None)); // our copy is the same or newer
        }
    }
    let Some(board_id) = board_id else { return Ok(Applied::MissingParent) };
    let t0 = now();

    let id: i64 = match kind {
        "board" => {
            conn.execute(
                "UPDATE boards SET name = ?1, description = ?2, background = ?3, archived = ?4, default_view = ?5, list_width = ?6 WHERE id = ?7",
                params![s(d, "name"), s(d, "description"), s(d, "background"), b(d, "archived"),
                    os(d, "defaultView").unwrap_or_else(|| "kanban".into()), d["listWidth"].as_i64().unwrap_or(272), board_id],
            )?;
            board_id
        }
        "list" => match existing {
            Some((id, _)) => {
                conn.execute(
                    "UPDATE lists SET name = ?1, position = ?2, wip_limit = ?3, archived = ?4, color = ?5, is_done = ?6 WHERE id = ?7",
                    params![s(d, "name"), i(d, "position"), i(d, "wipLimit"), b(d, "archived"), s(d, "color"), b(d, "isDone"), id],
                )?;
                id
            }
            None => {
                conn.execute(
                    "INSERT INTO lists (board_id, name, position, wip_limit, archived, color, is_done, uid) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![board_id, s(d, "name"), i(d, "position"), i(d, "wipLimit"), b(d, "archived"), s(d, "color"), b(d, "isDone"), uid],
                )?;
                conn.last_insert_rowid()
            }
        },
        "label" => match existing {
            Some((id, _)) => {
                conn.execute("UPDATE labels SET name = ?1, color = ?2 WHERE id = ?3", params![s(d, "name"), s(d, "color"), id])?;
                id
            }
            None => {
                conn.execute("INSERT INTO labels (board_id, name, color, uid) VALUES (?1, ?2, ?3, ?4)", params![board_id, s(d, "name"), s(d, "color"), uid])?;
                conn.last_insert_rowid()
            }
        },
        "milestone" => match existing {
            Some((id, _)) => {
                conn.execute("UPDATE milestones SET name = ?1, due_date = ?2, completed = ?3 WHERE id = ?4", params![s(d, "name"), os(d, "dueDate"), b(d, "completed"), id])?;
                id
            }
            None => {
                conn.execute(
                    "INSERT INTO milestones (board_id, name, due_date, completed, uid) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![board_id, s(d, "name"), os(d, "dueDate"), b(d, "completed"), uid],
                )?;
                conn.last_insert_rowid()
            }
        },
        "field" => match existing {
            Some((id, _)) => {
                conn.execute(
                    "UPDATE custom_fields SET name = ?1, kind = ?2, options = ?3, position = ?4 WHERE id = ?5",
                    params![s(d, "name"), s(d, "kind"), os(d, "options").unwrap_or_else(|| "[]".into()), i(d, "position"), id],
                )?;
                id
            }
            None => {
                conn.execute(
                    "INSERT INTO custom_fields (board_id, name, kind, options, position, uid) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![board_id, s(d, "name"), s(d, "kind"), os(d, "options").unwrap_or_else(|| "[]".into()), i(d, "position"), uid],
                )?;
                conn.last_insert_rowid()
            }
        },
        "card" => {
            let Some(list_id) = id_by_uid(conn, "lists", &d["listUid"])? else { return Ok(Applied::MissingParent) };
            let milestone = id_by_uid(conn, "milestones", &d["milestoneUid"])?;
            let id = match existing {
                Some((id, _)) => {
                    conn.execute(
                        "UPDATE cards SET list_id = ?1, title = ?2, description = ?3, priority = ?4, due_date = ?5, start_date = ?6, completed = ?7, \
                         completed_at = ?8, archived = ?9, position = ?10, estimate = ?11, recurrence = ?12, milestone_id = ?13, updated_at = ?14 WHERE id = ?15",
                        params![list_id, s(d, "title"), s(d, "description"), i(d, "priority"), os(d, "dueDate"), os(d, "startDate"), b(d, "completed"),
                            d["completedAt"].as_i64(), b(d, "archived"), i(d, "position"), i(d, "estimate"), s(d, "recurrence"), milestone, t0, id],
                    )?;
                    id
                }
                None => {
                    conn.execute(
                        "INSERT INTO cards (list_id, title, description, priority, due_date, start_date, completed, completed_at, archived, position, \
                         estimate, recurrence, milestone_id, created_at, updated_at, uid) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                        params![list_id, s(d, "title"), s(d, "description"), i(d, "priority"), os(d, "dueDate"), os(d, "startDate"), b(d, "completed"),
                            d["completedAt"].as_i64(), b(d, "archived"), i(d, "position"), i(d, "estimate"), s(d, "recurrence"), milestone,
                            d["createdAt"].as_i64().unwrap_or(t0), t0, uid],
                    )?;
                    conn.last_insert_rowid()
                }
            };
            conn.execute("DELETE FROM card_labels WHERE card_id = ?1", [id])?;
            for l in d["labelUids"].as_array().into_iter().flatten() {
                if let Some(lid) = id_by_uid(conn, "labels", l)? {
                    conn.execute("INSERT OR IGNORE INTO card_labels (card_id, label_id) VALUES (?1, ?2)", [id, lid])?;
                }
            }
            // Keep local-only assignees (profiles without a community account).
            conn.execute("DELETE FROM card_members WHERE card_id = ?1 AND member_id IN (SELECT id FROM members WHERE uid IS NOT NULL)", [id])?;
            for m in d["memberUids"].as_array().into_iter().flatten() {
                if let Some(mid) = id_by_uid(conn, "members", m)? {
                    conn.execute("INSERT OR IGNORE INTO card_members (card_id, member_id) VALUES (?1, ?2)", [id, mid])?;
                }
            }
            conn.execute("DELETE FROM card_dependencies WHERE card_id = ?1", [id])?;
            for dep in d["dependsOn"].as_array().into_iter().flatten() {
                if let Some(did) = id_by_uid(conn, "cards", dep)? {
                    if did != id {
                        conn.execute("INSERT OR IGNORE INTO card_dependencies (card_id, depends_on_id) VALUES (?1, ?2)", [id, did])?;
                    }
                }
            }
            conn.execute("DELETE FROM card_field_values WHERE card_id = ?1", [id])?;
            if let Some(fields) = d["fields"].as_object() {
                for (fuid, val) in fields {
                    if let Some(fid) = id_by_uid(conn, "custom_fields", &json!(fuid))? {
                        conn.execute(
                            "INSERT OR REPLACE INTO card_field_values (card_id, field_id, value) VALUES (?1, ?2, ?3)",
                            params![id, fid, val.as_str().unwrap_or("")],
                        )?;
                    }
                }
            }
            id
        }
        "checklist" => {
            let Some(card_id) = id_by_uid(conn, "cards", &d["cardUid"])? else { return Ok(Applied::MissingParent) };
            let parent = id_by_uid(conn, "checklist_items", &d["parentUid"])?;
            if parent.is_none() && os(d, "parentUid").is_some() {
                return Ok(Applied::MissingParent);
            }
            match existing {
                Some((id, _)) => {
                    conn.execute(
                        "UPDATE checklist_items SET card_id = ?1, parent_id = ?2, text = ?3, done = ?4, position = ?5 WHERE id = ?6",
                        params![card_id, parent, s(d, "text"), b(d, "done"), i(d, "position"), id],
                    )?;
                    id
                }
                None => {
                    conn.execute(
                        "INSERT INTO checklist_items (card_id, parent_id, text, done, position, uid) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![card_id, parent, s(d, "text"), b(d, "done"), i(d, "position"), uid],
                    )?;
                    conn.last_insert_rowid()
                }
            }
        }
        "comment" => {
            let Some(card_id) = id_by_uid(conn, "cards", &d["cardUid"])? else { return Ok(Applied::MissingParent) };
            let author = id_by_uid(conn, "members", &d["authorUid"])?;
            match existing {
                Some((id, _)) => {
                    conn.execute("UPDATE comments SET body = ?1, updated_at = ?2 WHERE id = ?3", params![s(d, "body"), t0, id])?;
                    id
                }
                None => {
                    let created = d["createdAt"].as_i64().unwrap_or(t0);
                    conn.execute(
                        "INSERT INTO comments (card_id, member_id, body, created_at, updated_at, uid) VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
                        params![card_id, author, s(d, "body"), created, uid],
                    )?;
                    conn.last_insert_rowid()
                }
            }
        }
        _ => return Ok(Applied::Done(None)),
    };
    conn.execute(&format!("UPDATE {t} SET sync_at = ?1, sync_dirty = 0, synced = 1 WHERE id = ?2"), params![at, id])?;
    Ok(Applied::Done(Some(board_id)))
}

fn apply_all(conn: &Connection, mut incoming: Vec<Value>, touched: &mut HashSet<i64>, unlinked: &mut Vec<i64>) -> AppResult<()> {
    let rank = |k: &str| KIND_ORDER.iter().position(|x| *x == k).unwrap_or(99);
    incoming.sort_by_key(|e| rank(e["kind"].as_str().unwrap_or("")));
    let mut stuck = Vec::new();
    for e in incoming {
        match apply_one(conn, &e, unlinked)? {
            Applied::Done(Some(b)) => {
                touched.insert(b);
            }
            Applied::Done(None) => {}
            Applied::MissingParent => stuck.push(e),
        }
    }
    for e in &stuck {
        conn.execute(
            "INSERT OR REPLACE INTO sync_pending (kind, uid, board_uid, data, updated_at, deleted) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![s(e, "kind"), s(e, "uid"), s(e, "boardUid"), e["data"].to_string(), i(e, "updatedAt")],
        )?;
    }
    // Retry items whose parent arrived later (e.g. a card received before its list).
    loop {
        let mut st = conn.prepare("SELECT kind, uid, board_uid, data, updated_at FROM sync_pending")?;
        let pending: Vec<Value> = st
            .query_map([], |r| {
                let data: String = r.get(3)?;
                Ok(json!({ "kind": r.get::<_, String>(0)?, "uid": r.get::<_, String>(1)?, "boardUid": r.get::<_, String>(2)?,
                    "data": serde_json::from_str::<Value>(&data).unwrap_or(Value::Null), "updatedAt": r.get::<_, i64>(4)? }))
            })?
            .collect::<Result<_, _>>()?;
        let mut progress = false;
        let mut sorted = pending;
        sorted.sort_by_key(|e| rank(e["kind"].as_str().unwrap_or("")));
        for e in sorted {
            if let Applied::Done(b) = apply_one(conn, &e, unlinked)? {
                conn.execute("DELETE FROM sync_pending WHERE kind = ?1 AND uid = ?2", params![s(&e, "kind"), s(&e, "uid")])?;
                if let Some(b) = b {
                    touched.insert(b);
                }
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    Ok(())
}

/// Make community members available as local profiles on shared boards' workspaces.
fn apply_members(conn: &Connection, members: &Value, me: &Value) -> AppResult<()> {
    if let Some(me_uid) = me["uid"].as_str() {
        if let Some(cur) = db::current_member(conn) {
            let taken: Option<i64> = conn.query_row("SELECT id FROM members WHERE uid = ?1", [me_uid], |r| r.get(0)).optional()?;
            if taken.is_none() || taken == Some(cur) {
                conn.execute("UPDATE members SET uid = ?1 WHERE id = ?2", params![me_uid, cur])?;
            }
        }
        set_meta(conn, "role", me["role"].as_str().unwrap_or("member"))?;
        set_meta(conn, "userName", me["name"].as_str().unwrap_or(""))?;
    }
    let mut workspaces = conn.prepare("SELECT DISTINCT b.workspace_id FROM sync_boards s JOIN boards b ON b.id = s.board_id")?;
    let ws: Vec<i64> = workspaces.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for m in members.as_array().into_iter().flatten() {
        let Some(uid) = m["uid"].as_str() else { continue };
        let name = m["name"].as_str().unwrap_or("Member");
        let color = m["color"].as_str().unwrap_or("slate");
        let id: i64 = match conn.query_row("SELECT id FROM members WHERE uid = ?1", [uid], |r| r.get(0)).optional()? {
            Some(id) => {
                if Some(id) != db::current_member(conn) {
                    conn.execute("UPDATE members SET name = ?1, color = ?2 WHERE id = ?3", params![name, color, id])?;
                }
                id
            }
            None => {
                conn.execute("INSERT INTO members (name, email, color, created_at, uid) VALUES (?1, '', ?2, ?3, ?4)", params![name, color, now(), uid])?;
                conn.last_insert_rowid()
            }
        };
        let role = if m["role"].as_str() == Some("viewer") { "viewer" } else { "member" };
        for w in &ws {
            conn.execute("INSERT OR IGNORE INTO workspace_members (workspace_id, member_id, role) VALUES (?1, ?2, ?3)", params![w, id, role])?;
        }
    }
    Ok(())
}

/// Stop syncing a board but keep the local copy.
pub fn forget_board(conn: &Connection, board_id: i64) -> AppResult<()> {
    let uid: Option<String> = conn.query_row("SELECT uid FROM boards WHERE id = ?1", [board_id], |r| r.get(0)).optional()?.flatten();
    let _g = Applying::new(conn)?;
    conn.execute("DELETE FROM sync_boards WHERE board_id = ?1", [board_id])?;
    for kind in KIND_ORDER {
        let t = table(kind).unwrap();
        for id in board_row_ids(conn, kind, board_id)? {
            conn.execute(&format!("UPDATE {t} SET synced = 0 WHERE id = ?1"), [id])?;
        }
    }
    if let Some(uid) = uid {
        conn.execute("DELETE FROM sync_pending WHERE board_uid = ?1", [uid])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The sync round trip

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ChangedEvent {
    board_ids: Vec<i64>,
    unlinked: Vec<i64>,
}

fn sync_once(app: &AppHandle) -> AppResult<bool> {
    let db = app.state::<Db>();
    let mut any = false;
    for _ in 0..10 {
        let (sess, out) = {
            let conn = db.conn()?;
            let Some(sess) = session(&conn) else { return Ok(false) };
            (sess, collect(&conn)?)
        };
        let body = json!({ "boards": out.cursors, "changes": out.changes });
        let res = match http("POST", &format!("{}/api/v1/sync", sess.url), Some(&sess.token), Some(body)) {
            Err(AppError::Msg(m)) if m.starts_with("UNAUTHORIZED: ") => {
                let conn = db.conn()?;
                set_meta(&conn, "revoked", "1")?;
                return Err(bad(m.trim_start_matches("UNAUTHORIZED: ").to_string()));
            }
            r => r?,
        };
        let mut touched = HashSet::new();
        let mut unlinked = Vec::new();
        let mut rejected = None;
        {
            let conn = db.conn()?;
            let tx = conn.unchecked_transaction()?;
            {
                let _g = Applying::new(&tx)?;
                for r in res["results"].as_array().into_iter().flatten() {
                    let key = (s(r, "kind"), s(r, "uid"));
                    let ok = b(r, "ok");
                    if !ok && r["error"].as_str() != Some("stale") {
                        rejected = r["error"].as_str().map(String::from);
                    }
                    if let Some(d) = out.dirty.get(&key) {
                        let t = table(d.kind).unwrap();
                        tx.execute(
                            &format!("UPDATE {t} SET sync_dirty = 0, synced = 1 WHERE id = ?1 AND sync_dirty = ?2"),
                            params![d.id, d.seq],
                        )?;
                    } else {
                        tx.execute("DELETE FROM sync_tombstones WHERE kind = ?1 AND uid = ?2", params![key.0, key.1])?;
                    }
                }
                apply_members(&tx, &res["members"], &res["me"])?;
                let incoming: Vec<Value> = res["changes"].as_array().cloned().unwrap_or_default();
                apply_all(&tx, incoming, &mut touched, &mut unlinked)?;
                if let Some(cur) = res["boards"].as_object() {
                    for (uid, rev) in cur {
                        tx.execute(
                            "UPDATE sync_boards SET cursor = MAX(cursor, ?1) WHERE board_id = (SELECT id FROM boards WHERE uid = ?2)",
                            params![rev.as_i64().unwrap_or(0), uid],
                        )?;
                    }
                }
                if let Some(name) = res["community"]["name"].as_str() {
                    set_meta(&tx, "communityName", name)?;
                }
            }
            tx.commit()?;
        }
        if !touched.is_empty() || !unlinked.is_empty() {
            any = true;
            let _ = app.emit("community-changed", ChangedEvent { board_ids: touched.into_iter().collect(), unlinked });
        }
        if let Some(r) = rejected {
            STATUS.lock().unwrap().last_error = Some(format!("Some changes were not accepted: {r}"));
        }
        if !res["more"].as_bool().unwrap_or(false) {
            break;
        }
    }
    Ok(any)
}

pub fn start_loop(app: AppHandle) {
    let (tx, rx) = mpsc::channel::<()>();
    let _ = WAKE.set(Mutex::new(tx));
    {
        let db = app.state::<Db>();
        if let Ok(conn) = db.conn() {
            let _ = conn.execute("UPDATE sync_ctl SET applying = 0 WHERE id = 1", []);
            if meta(&conn, "hostEnabled").is_some() {
                let port = meta(&conn, "hostPort").and_then(|p| p.parse().ok()).unwrap_or(7420);
                if let Err(e) = host_start_impl(&app, &conn, port, None) {
                    eprintln!("community host failed to start: {e}");
                }
            }
        };
    }
    std::thread::spawn(move || loop {
        let _ = rx.recv_timeout(Duration::from_secs(LOOP_SECS));
        while rx.try_recv().is_ok() {}
        let before = STATUS.lock().map(|s| s.last_error.clone()).unwrap_or(None);
        let result = sync_once(&app);
        if let Ok(mut st) = STATUS.lock() {
            match &result {
                Ok(_) => {
                    st.last_sync = Some(now());
                    if st.last_error.as_deref().is_some_and(|e| !e.starts_with("Some changes")) {
                        st.last_error = None;
                    }
                }
                Err(e) => st.last_error = Some(e.to_string()),
            }
            if st.last_error != before {
                let _ = app.emit("community-status", ());
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Commands

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityStatus {
    connected: bool,
    revoked: bool,
    url: Option<String>,
    community_name: Option<String>,
    user_name: Option<String>,
    user_uid: Option<String>,
    role: Option<String>,
    last_sync: Option<i64>,
    last_error: Option<String>,
    linked_board_ids: Vec<i64>,
    host: HostStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    running: bool,
    port: Option<u16>,
    lan_url: Option<String>,
    public_url: Option<String>,
}

fn lan_ip() -> Option<String> {
    // Connecting a UDP socket sends nothing; it just picks the outbound interface.
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

fn host_status(conn: &Connection) -> HostStatus {
    let port = HOST.lock().ok().and_then(|h| h.as_ref().map(|r| r.port));
    HostStatus {
        running: port.is_some(),
        port,
        lan_url: port.and_then(|p| lan_ip().map(|ip| format!("http://{ip}:{p}"))),
        public_url: meta(conn, "hostPublicUrl"),
    }
}

fn status_impl(conn: &Connection) -> AppResult<CommunityStatus> {
    let st = STATUS.lock().map(|s| (s.last_sync, s.last_error.clone())).unwrap_or((None, None));
    Ok(CommunityStatus {
        connected: meta(conn, "token").is_some(),
        revoked: meta(conn, "revoked").is_some(),
        url: meta(conn, "url"),
        community_name: meta(conn, "communityName"),
        user_name: meta(conn, "userName"),
        user_uid: meta(conn, "userUid"),
        role: meta(conn, "role"),
        last_sync: st.0,
        last_error: st.1,
        linked_board_ids: db::ids(conn, "SELECT board_id FROM sync_boards", [])?,
        host: host_status(conn),
    })
}

#[tauri::command]
pub fn community_status(db: State<'_, Db>) -> AppResult<CommunityStatus> {
    let conn = db.conn()?;
    status_impl(&conn)
}

fn my_color(conn: &Connection) -> String {
    db::current_member(conn)
        .and_then(|id| conn.query_row("SELECT color FROM members WHERE id = ?1", [id], |r| r.get(0)).ok())
        .unwrap_or_else(|| "sky".into())
}

fn join_request(url: &str, code: &str, name: &str, color: &str, secs: u64) -> AppResult<Value> {
    http_t("POST", &format!("{url}/api/v1/join"), None, Some(json!({ "invite": code, "name": name, "color": color })), secs)
        .map_err(|e| bad(e.to_string().trim_start_matches("UNAUTHORIZED: ").to_string()))
}

fn save_connection(conn: &Connection, url: &str, res: &Value) -> AppResult<()> {
    let token = res["token"].as_str().ok_or_else(|| bad("The server did not return an access token"))?;
    // A new community starts with a clean slate of links.
    for b in db::ids(conn, "SELECT board_id FROM sync_boards", [])? {
        forget_board(conn, b)?;
    }
    conn.execute("DELETE FROM sync_tombstones", [])?;
    conn.execute("DELETE FROM sync_pending", [])?;
    del_meta(conn, "revoked")?;
    set_meta(conn, "url", url)?;
    set_meta(conn, "token", token)?;
    set_meta(conn, "communityName", res["community"]["name"].as_str().unwrap_or("Community"))?;
    set_meta(conn, "userUid", res["user"]["uid"].as_str().unwrap_or(""))?;
    apply_members(conn, &json!([]), &res["user"])?;
    if let Ok(mut st) = STATUS.lock() {
        st.last_error = None;
    }
    Ok(())
}

#[tauri::command]
pub async fn community_connect(db: State<'_, Db>, link: String, name: String) -> AppResult<CommunityStatus> {
    let (url, code) = parse_invite(&link)?;
    let color = my_color(&*db.conn()?);
    let res = {
        let (url, name) = (url.clone(), name.clone());
        blocking(move || join_request(&url, &code, &name, &color, 15)).await?
    };
    {
        let conn = db.conn()?;
        save_connection(&conn, &url, &res)?;
    }
    wake();
    let conn = db.conn()?;
    status_impl(&conn)
}

#[tauri::command]
pub async fn community_disconnect(db: State<'_, Db>, leave: bool) -> AppResult<()> {
    if leave {
        let uid = meta(&*db.conn()?, "userUid");
        if let Some(uid) = uid {
            api(&db, "DELETE", format!("/api/v1/members/{uid}"), None).await?;
        }
    }
    let conn = db.conn()?;
    for b in db::ids(&conn, "SELECT board_id FROM sync_boards", [])? {
        forget_board(&conn, b)?;
    }
    conn.execute("DELETE FROM sync_tombstones", [])?;
    conn.execute("DELETE FROM sync_pending", [])?;
    for k in ["url", "token", "communityName", "userUid", "userName", "role", "revoked"] {
        del_meta(&conn, k)?;
    }
    Ok(())
}

fn require_editor(conn: &Connection) -> AppResult<()> {
    if session(conn).is_none() {
        return Err(bad("Connect to a community first (Settings → Community)"));
    }
    if meta(conn, "role").as_deref() == Some("viewer") {
        return Err(bad("Viewers can't share boards"));
    }
    Ok(())
}

#[tauri::command]
pub fn community_share_board(db: State<'_, Db>, board_id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    require_editor(&conn)?;
    conn.execute("INSERT OR IGNORE INTO sync_boards (board_id, cursor, linked_at) VALUES (?1, 0, ?2)", params![board_id, now()])?;
    // Push the whole board on the next round.
    let t = now();
    let _g = Applying::new(&conn)?;
    for kind in KIND_ORDER {
        let tbl = table(kind).unwrap();
        for id in board_row_ids(&conn, kind, board_id)? {
            conn.execute(
                &format!("UPDATE {tbl} SET uid = COALESCE(uid, lower(hex(randomblob(16)))), sync_dirty = 1, sync_at = ?2 WHERE id = ?1"),
                params![id, t],
            )?;
        }
    }
    drop(_g);
    drop(conn);
    wake();
    Ok(())
}

#[tauri::command]
pub async fn community_unlink_board(db: State<'_, Db>, board_id: i64, remove_for_everyone: bool) -> AppResult<()> {
    if remove_for_everyone {
        let uid: String = db.conn()?.query_row("SELECT uid FROM boards WHERE id = ?1", [board_id], |r| r.get(0))?;
        let res = api(&db, "POST", "/api/v1/sync".into(), Some(json!({ "changes": [
            { "kind": "board", "uid": uid, "boardUid": uid, "data": {}, "updatedAt": now(), "deleted": true }
        ] })))
        .await?;
        if let Some(r) = res["results"].as_array().and_then(|a| a.first()) {
            if !b(r, "ok") {
                return Err(bad(r["error"].as_str().unwrap_or("The server refused to remove the board").to_string()));
            }
        }
    }
    let conn = db.conn()?;
    forget_board(&conn, board_id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBoard {
    uid: String,
    name: String,
    cards: i64,
    created_by: Option<String>,
    local_board_id: Option<i64>,
}

#[tauri::command]
pub async fn community_remote_boards(db: State<'_, Db>) -> AppResult<Vec<RemoteBoard>> {
    let res = api(&db, "GET", "/api/v1/boards".into(), None).await?;
    let conn = db.conn()?;
    let mut out = vec![];
    for b in res["boards"].as_array().into_iter().flatten() {
        let uid = s(b, "uid");
        out.push(RemoteBoard {
            local_board_id: linked_board(&conn, &uid)?,
            name: s(b, "name"),
            cards: i(b, "cards"),
            created_by: os(b, "createdBy"),
            uid,
        });
    }
    Ok(out)
}

#[tauri::command]
pub fn community_join_board(db: State<'_, Db>, uid: String, name: String, workspace_id: i64) -> AppResult<i64> {
    let conn = db.conn()?;
    if session(&conn).is_none() {
        return Err(bad("Not connected to a community"));
    }
    let existing: Option<i64> = conn.query_row("SELECT id FROM boards WHERE uid = ?1", [&uid], |r| r.get(0)).optional()?;
    let board_id = match existing {
        Some(id) => id,
        None => {
            let _g = Applying::new(&conn)?;
            let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM boards WHERE workspace_id = ?1", [workspace_id], |r| r.get(0))?;
            let t = now();
            conn.execute(
                "INSERT INTO boards (workspace_id, name, position, created_at, updated_at, uid, synced, sync_at) VALUES (?1, ?2, ?3, ?4, ?4, ?5, 1, 1)",
                params![workspace_id, name, pos, t, uid],
            )?;
            conn.last_insert_rowid()
        }
    };
    conn.execute("INSERT OR IGNORE INTO sync_boards (board_id, cursor, linked_at) VALUES (?1, 0, ?2)", params![board_id, now()])?;
    drop(conn);
    wake();
    Ok(board_id)
}

#[tauri::command]
pub fn community_sync_now() {
    wake();
}

#[tauri::command]
pub async fn community_members(db: State<'_, Db>) -> AppResult<Value> {
    Ok(api(&db, "GET", "/api/v1/members".into(), None).await?["members"].clone())
}

#[tauri::command]
pub async fn community_set_role(db: State<'_, Db>, uid: String, role: String) -> AppResult<()> {
    api(&db, "PATCH", format!("/api/v1/members/{uid}"), Some(json!({ "role": role }))).await?;
    Ok(())
}

#[tauri::command]
pub async fn community_remove_member(db: State<'_, Db>, uid: String) -> AppResult<()> {
    api(&db, "DELETE", format!("/api/v1/members/{uid}"), None).await?;
    Ok(())
}

#[tauri::command]
pub async fn community_rename(db: State<'_, Db>, name: String) -> AppResult<()> {
    api(&db, "PATCH", "/api/v1/community".into(), Some(json!({ "name": name }))).await?;
    let conn = db.conn()?;
    set_meta(&conn, "communityName", name.trim())?;
    Ok(())
}

/// Base address other people should use: a configured public URL, otherwise the
/// server URL, swapping loopback for this computer's network address when hosting.
fn invite_base(conn: &Connection) -> Option<String> {
    if let Some(p) = meta(conn, "hostPublicUrl").filter(|_| HOST.lock().map(|h| h.is_some()).unwrap_or(false)) {
        return Some(p.trim_end_matches('/').to_string());
    }
    let url = meta(conn, "url")?;
    if url.contains("://127.0.0.1") || url.contains("://localhost") {
        if let Some(lan) = host_status(conn).lan_url {
            return Some(lan);
        }
    }
    Some(url)
}

#[tauri::command]
pub async fn community_create_invite(db: State<'_, Db>, role: String, uses: i64, hours: i64) -> AppResult<Value> {
    let res = api(&db, "POST", "/api/v1/invites".into(), Some(json!({ "role": role, "uses": uses, "hours": hours }))).await?;
    let code = res["code"].as_str().unwrap_or("").to_string();
    let conn = db.conn()?;
    let link = match invite_base(&conn) {
        Some(base) => format!("{base}/join/{code}"),
        None => res["link"].as_str().unwrap_or("").to_string(),
    };
    Ok(json!({ "code": code, "link": link }))
}

#[tauri::command]
pub async fn community_invites(db: State<'_, Db>) -> AppResult<Value> {
    Ok(api(&db, "GET", "/api/v1/invites".into(), None).await?["invites"].clone())
}

#[tauri::command]
pub async fn community_revoke_invite(db: State<'_, Db>, id: i64) -> AppResult<()> {
    api(&db, "DELETE", format!("/api/v1/invites/{id}"), None).await?;
    Ok(())
}

fn host_start_impl(app: &AppHandle, conn: &Connection, port: u16, name: Option<String>) -> AppResult<()> {
    let mut host = HOST.lock().map_err(|_| bad("Host is busy"))?;
    if host.is_some() {
        return Ok(());
    }
    let dir = app.path().app_data_dir()?.join("community-server");
    let cfg = tallystone_server::Config { data_dir: dir, bind: format!("0.0.0.0:{port}"), name, public_url: None };
    let owner_code = tallystone_server::init(&cfg).map_err(bad)?;
    let running = tallystone_server::start(&cfg).map_err(bad)?;
    let port = running.port;
    *host = Some(running);
    drop(host);
    set_meta(conn, "hostEnabled", "1")?;
    set_meta(conn, "hostPort", &port.to_string())?;
    // If this app is connected to its own server, follow it to the new port.
    if let Some(url) = meta(conn, "url") {
        if url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:") {
            set_meta(conn, "url", &format!("http://127.0.0.1:{port}"))?;
        }
    }
    // First start: connect this app as the community owner.
    if let Some(code) = owner_code {
        let me: String = db::current_member(conn)
            .and_then(|id| conn.query_row("SELECT name FROM members WHERE id = ?1", [id], |r| r.get(0)).ok())
            .unwrap_or_else(|| "Owner".into());
        let url = format!("http://127.0.0.1:{port}");
        let res = join_request(&url, &code, &me, &my_color(conn), 5)?;
        save_connection(conn, &url, &res)?;
    }
    Ok(())
}

#[tauri::command]
pub fn community_host_start(app: AppHandle, db: State<'_, Db>, port: u16, name: String) -> AppResult<CommunityStatus> {
    let conn = db.conn()?;
    let name = Some(name.trim().to_string()).filter(|n| !n.is_empty());
    host_start_impl(&app, &conn, port, name)?;
    drop(conn);
    wake();
    status_impl(&*db.conn()?)
}

#[tauri::command]
pub fn community_host_stop(db: State<'_, Db>) -> AppResult<()> {
    let conn = db.conn()?;
    if let Some(r) = HOST.lock().map_err(|_| bad("Host is busy"))?.take() {
        r.stop();
    }
    del_meta(&conn, "hostEnabled")?;
    Ok(())
}

#[tauri::command]
pub fn community_set_public_url(db: State<'_, Db>, url: String) -> AppResult<()> {
    let conn = db.conn()?;
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        del_meta(&conn, "hostPublicUrl")
    } else if url.starts_with("http://") || url.starts_with("https://") {
        set_meta(&conn, "hostPublicUrl", url)
    } else {
        Err(bad("The address must start with http:// or https://"))
    }
}
