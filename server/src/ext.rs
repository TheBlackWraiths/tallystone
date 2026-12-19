//! The server API: a small REST API for scripts and other tools, under `/api/ext/v1`.
//!
//! The owner makes keys in the server panel. A key belongs to this server only and
//! can read (and with write access, change) every shared board, but nothing about
//! members' accounts or the server itself. Keys are stored hashed and shown once.

use super::{err, header, ok, store, Reply};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use store::User;
use tiny_http::{Method, Request};

pub(crate) const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS api_keys (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  key_hash TEXT NOT NULL UNIQUE,
  -- start of the key, so the owner can tell keys apart
  hint TEXT NOT NULL,
  can_write INTEGER NOT NULL,
  created_by TEXT,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER
);
"#;

pub const KEY_PREFIX: &str = "tsk_";
pub const BASE: &str = "/api/ext/v1";
/// Requests one key may make per minute.
const PER_MINUTE: u32 = 240;

struct Key {
    id: i64,
    name: String,
    can_write: bool,
}

/// A key works only while the owner who made it is still an active owner: it acts as
/// an admin on every board, so it must not outlast its maker's role (or membership).
fn key_by_secret(conn: &Connection, secret: &str) -> Option<Key> {
    conn.query_row(
        "SELECT k.id, k.name, k.can_write FROM api_keys k JOIN users u ON u.uid = k.created_by \
         WHERE k.key_hash = ?1 AND u.role = 'owner' AND u.status = 'active'",
        [store::hash(secret)],
        |r| Ok(Key { id: r.get(0)?, name: r.get(1)?, can_write: r.get(2)? }),
    )
    .optional()
    .ok()
    .flatten()
}

/// Whether a token is a working API key (decides which threads serve it).
pub fn valid_key(conn: &Connection, token: &str) -> bool {
    token.starts_with(KEY_PREFIX) && key_by_secret(conn, token).is_some()
}

fn secret_of(req: &Request) -> Option<String> {
    header(req, "Authorization")
        .and_then(|h| h.strip_prefix("Bearer ").map(|t| t.trim().to_string()))
        .or_else(|| header(req, "X-Api-Key").map(|t| t.trim().to_string()))
        .filter(|t| t.starts_with(KEY_PREFIX))
}

/// Changes made with a key are saved in the key's name, with access to every board.
fn acting_user(k: &Key) -> User {
    User {
        uid: format!("apikey_{}", k.id),
        name: k.name.clone(),
        color: "slate".into(),
        role: "admin".into(),
        created_at: 0,
        last_seen: 0,
        avatar_rev: 0,
        bio: String::new(),
        status: "active".into(),
    }
}

static USAGE: Mutex<Option<HashMap<i64, (i64, u32)>>> = Mutex::new(None);

/// True while the key is within its requests for this minute.
fn within_limit(id: i64) -> bool {
    let minute = store::now() / 60_000;
    let mut u = USAGE.lock().unwrap_or_else(|e| e.into_inner());
    let e = u.get_or_insert_with(HashMap::new).entry(id).or_insert((minute, 0));
    if e.0 != minute {
        *e = (minute, 0);
    }
    e.1 += 1;
    e.1 <= PER_MINUTE
}

// ---------------------------------------------------------------------------
// Keys, managed by the owner in the server panel

pub fn list_keys(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT k.id, k.name, k.hint, k.can_write, k.created_at, k.last_used_at, u.name FROM api_keys k LEFT JOIN users u ON u.uid = k.created_by ORDER BY k.id DESC",
    )?;
    let v = st
        .query_map([], |r| {
            Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "hint": r.get::<_, String>(2)?,
                "access": if r.get::<_, bool>(3)? { "write" } else { "read" }, "createdAt": r.get::<_, i64>(4)?,
                "lastUsedAt": r.get::<_, Option<i64>>(5)?, "createdBy": r.get::<_, Option<String>>(6)? }))
        })?
        .collect();
    v
}

/// Revoke every key a member made (they were removed, banned or are no longer an owner).
pub fn drop_keys_of(conn: &Connection, uid: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM api_keys WHERE created_by = ?1", [uid])?;
    Ok(())
}

/// Returns the new key; only its hash is kept.
pub fn create_key(conn: &Connection, name: &str, write: bool, by: &str) -> rusqlite::Result<String> {
    let secret = format!("{KEY_PREFIX}{}", store::random_hex(24));
    conn.execute(
        "INSERT INTO api_keys (name, key_hash, hint, can_write, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![name, store::hash(&secret), &secret[..KEY_PREFIX.len() + 6], write, by, store::now()],
    )?;
    Ok(secret)
}

// ---------------------------------------------------------------------------
// Reading boards

struct Item {
    uid: String,
    data: Value,
    updated_at: i64,
}

fn items(conn: &Connection, board: &str, kind: &str) -> rusqlite::Result<Vec<Item>> {
    let mut st = conn.prepare("SELECT uid, data, updated_at FROM entities WHERE board_uid = ?1 AND kind = ?2 AND deleted = 0")?;
    let v = st
        .query_map([board, kind], |r| {
            Ok(Item { uid: r.get(0)?, data: serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(Value::Null), updated_at: r.get(2)? })
        })?
        .collect();
    v
}

fn pos(d: &Value) -> i64 {
    d["position"].as_i64().unwrap_or(0)
}

fn text(d: &Value, k: &str) -> Value {
    d[k].as_str().map(Value::from).unwrap_or(Value::Null)
}

/// Names for the ids cards refer to.
struct Names {
    labels: HashMap<String, Value>,
    people: HashMap<String, String>,
}

fn names(conn: &Connection, board: &str) -> rusqlite::Result<Names> {
    let labels = items(conn, board, "label")?
        .into_iter()
        .map(|l| (l.uid.clone(), json!({ "id": l.uid, "name": text(&l.data, "name"), "color": text(&l.data, "color") })))
        .collect();
    let people = store::users(conn)?.into_iter().map(|u| (u.uid, u.name)).collect();
    Ok(Names { labels, people })
}

fn card_json(c: &Item, board: &str, n: &Names) -> Value {
    let d = &c.data;
    let ids = |k: &str| d[k].as_array().cloned().unwrap_or_default().into_iter().filter_map(|v| v.as_str().map(String::from));
    json!({
        "id": c.uid,
        "boardId": board,
        "listId": text(d, "listUid"),
        "title": text(d, "title"),
        "description": d["description"].as_str().unwrap_or(""),
        "priority": d["priority"].as_i64().unwrap_or(0),
        "startDate": text(d, "startDate"),
        "dueDate": text(d, "dueDate"),
        "completed": d["completed"].as_bool().unwrap_or(false),
        "archived": d["archived"].as_bool().unwrap_or(false),
        "position": pos(d),
        "labels": ids("labelUids").filter_map(|l| n.labels.get(&l).cloned()).collect::<Vec<_>>(),
        "assignees": ids("memberUids").map(|m| json!({ "id": m, "name": n.people.get(&m) })).collect::<Vec<_>>(),
        "createdAt": d["createdAt"].as_i64(),
        "updatedAt": c.updated_at,
    })
}

fn live_board(conn: &Connection, uid: &str) -> Result<Value, Reply> {
    conn.query_row("SELECT uid, name, workspace_name FROM boards WHERE uid = ?1 AND deleted = 0", [uid], |r| {
        Ok(json!({ "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "workspace": r.get::<_, String>(2)? }))
    })
    .optional()
    .map_err(super::db)?
    .ok_or_else(|| err(404, "No shared board with that id"))
}

/// A card and its board, or 404.
fn find_card(conn: &Connection, uid: &str) -> Result<(Item, String), Reply> {
    let e = store::entity(conn, "card", uid).filter(|e| !e.deleted).ok_or_else(|| err(404, "No card with that id"))?;
    live_board(conn, &e.board_uid)?;
    Ok((Item { uid: e.uid, data: e.data, updated_at: e.updated_at }, e.board_uid))
}

// ---------------------------------------------------------------------------
// Changing boards

fn parse(body: &str) -> Result<Value, Reply> {
    let v: Value = serde_json::from_str(body).map_err(|_| err(400, "The body must be a JSON object"))?;
    if !v.is_object() {
        return Err(err(400, "The body must be a JSON object"));
    }
    Ok(v)
}

/// Turn the fields of a request into card data, checking each one.
fn card_fields(conn: &Connection, board: &str, b: &Value, out: &mut Map<String, Value>) -> Result<(), Reply> {
    if let Some(v) = b.get("title") {
        let t: String = v.as_str().ok_or_else(|| err(400, "title must be text"))?.trim().chars().take(300).collect();
        if t.is_empty() {
            return Err(err(400, "title can't be empty"));
        }
        out.insert("title".into(), t.into());
    }
    if let Some(v) = b.get("description") {
        let t: String = v.as_str().ok_or_else(|| err(400, "description must be text"))?.chars().take(20_000).collect();
        out.insert("description".into(), t.into());
    }
    if let Some(v) = b.get("priority") {
        let p = v.as_i64().filter(|p| (0..=4).contains(p)).ok_or_else(|| err(400, "priority must be 0 (none) to 4 (urgent)"))?;
        out.insert("priority".into(), p.into());
    }
    for k in ["dueDate", "startDate"] {
        if let Some(v) = b.get(k) {
            let ok_date = |s: &str| s.len() == 10 && s.as_bytes().iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() });
            match v {
                Value::Null => out.insert(k.into(), Value::Null),
                Value::String(s) if ok_date(s) => out.insert(k.into(), v.clone()),
                _ => return Err(err(400, &format!("{k} must be a date like 2027-03-01, or null"))),
            };
        }
    }
    for k in ["completed", "archived"] {
        if let Some(v) = b.get(k) {
            let on = v.as_bool().ok_or_else(|| err(400, &format!("{k} must be true or false")))?;
            out.insert(k.into(), on.into());
            if k == "completed" {
                out.insert("completedAt".into(), if on { store::now().into() } else { Value::Null });
            }
        }
    }
    if let Some(v) = b.get("listId") {
        let list = v.as_str().ok_or_else(|| err(400, "listId must be text"))?;
        if !items(conn, board, "list").map_err(super::db)?.iter().any(|l| l.uid == list) {
            return Err(err(400, "listId isn't a list on this board"));
        }
        out.insert("listUid".into(), list.into());
        out.insert("position".into(), super::extras::next_position(conn, board, list).into());
    }
    if let Some(v) = b.get("labels") {
        let all = items(conn, board, "label").map_err(super::db)?;
        let mut ids = Vec::new();
        for l in v.as_array().ok_or_else(|| err(400, "labels must be a list of label names or ids"))? {
            let l = l.as_str().unwrap_or("");
            let found = all.iter().find(|x| x.uid == l || x.data["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(l)));
            ids.push(found.ok_or_else(|| err(400, &format!("No label \"{l}\" on this board")))?.uid.clone());
        }
        out.insert("labelUids".into(), json!(ids));
    }
    Ok(())
}

fn save_card(conn: &Connection, user: &User, uid: &str, board: &str, data: Map<String, Value>) -> Result<Value, Reply> {
    super::extras::put(conn, user, "card", uid, board, Value::Object(data)).map_err(|e| err(400, &e))?;
    let (c, b) = find_card(conn, uid)?;
    Ok(card_json(&c, &b, &names(conn, &b).map_err(super::db)?))
}

// ---------------------------------------------------------------------------
// Routes

/// `base`: this server's address as the caller reached it.
pub fn route(conn: &Connection, req: &Request, method: &Method, seg: &[&str], body: &str, base: &str) -> Option<Result<Reply, Reply>> {
    let ["api", "ext", "v1", rest @ ..] = seg else { return None };
    Some((|| {
        // Browsers ask before sending the key from a web page (the answer allows it).
        if *method == Method::Options {
            return Ok(Reply { status: 204, body: String::new(), ctype: super::JSON });
        }
        // The API's description, for code generators and API tools. Needs no key.
        if *method == Method::Get && rest == ["openapi.json"] {
            let mut spec: Value = serde_json::from_str(include_str!("openapi.json")).map_err(|_| err(500, "Broken API description"))?;
            spec["servers"] = json!([{ "url": format!("{base}{BASE}") }]);
            return Ok(ok(spec));
        }
        let secret = secret_of(req).ok_or_else(|| err(401, "Send your API key as \"Authorization: Bearer tsk_...\""))?;
        let key = key_by_secret(conn, &secret).ok_or_else(|| err(401, "This API key isn't valid. It may have been revoked."))?;
        if !within_limit(key.id) {
            return Err(err(429, &format!("Too many requests: up to {PER_MINUTE} a minute per key")));
        }
        let _ = conn.execute("UPDATE api_keys SET last_used_at = ?1 WHERE id = ?2", params![store::now(), key.id]);
        let writing = *method != Method::Get;
        if writing && !key.can_write {
            return Err(err(403, "This API key can only read. Make a key with write access to change things."));
        }
        let user = acting_user(&key);
        let db = super::db;
        match (method, rest) {
            (Method::Get, []) => Ok(ok(json!({
                "community": store::community_name(conn), "version": super::VERSION,
                "key": { "name": key.name, "access": if key.can_write { "write" } else { "read" } },
            }))),
            (Method::Get, ["boards"]) => {
                let boards: Vec<Value> = store::boards(conn)
                    .map_err(db)?
                    .into_iter()
                    .map(|b| json!({ "id": b.uid, "name": b.name, "workspace": b.workspace_name, "cards": b.cards }))
                    .collect();
                Ok(ok(json!({ "boards": boards })))
            }
            (Method::Get, ["boards", b]) => {
                let mut board = live_board(conn, b)?;
                let n = names(conn, b).map_err(db)?;
                let mut cards: Vec<Item> = items(conn, b, "card").map_err(db)?;
                cards.sort_by_key(|c| pos(&c.data));
                let mut lists = items(conn, b, "list").map_err(db)?;
                lists.retain(|l| !l.data["archived"].as_bool().unwrap_or(false));
                lists.sort_by_key(|l| pos(&l.data));
                board["lists"] = lists
                    .iter()
                    .map(|l| {
                        let mine: Vec<Value> = cards
                            .iter()
                            .filter(|c| c.data["listUid"].as_str() == Some(&l.uid) && !c.data["archived"].as_bool().unwrap_or(false))
                            .map(|c| card_json(c, b, &n))
                            .collect();
                        json!({ "id": l.uid, "name": text(&l.data, "name"), "done": l.data["isDone"].as_bool().unwrap_or(false), "cards": mine })
                    })
                    .collect();
                board["labels"] = n.labels.values().cloned().collect();
                Ok(ok(board))
            }
            (Method::Get, ["boards", b, "cards"]) => {
                live_board(conn, b)?;
                let q = |name: &str| {
                    req.url().split_once('?').and_then(|(_, qs)| qs.split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=').map(|v| v.replace('+', " ").replace("%20", " "))))
                };
                let (list, search, done) = (q("listId"), q("q").map(|s| s.to_lowercase()), q("completed"));
                let n = names(conn, b).map_err(db)?;
                let mut cards = items(conn, b, "card").map_err(db)?;
                cards.retain(|c| {
                    let d = &c.data;
                    list.as_deref().is_none_or(|l| d["listUid"].as_str() == Some(l))
                        && done.as_deref().is_none_or(|v| d["completed"].as_bool().unwrap_or(false) == (v == "true"))
                        && search.as_deref().is_none_or(|s| d["title"].as_str().unwrap_or("").to_lowercase().contains(s) || d["description"].as_str().unwrap_or("").to_lowercase().contains(s))
                });
                cards.sort_by_key(|c| pos(&c.data));
                Ok(ok(json!({ "cards": cards.iter().map(|c| card_json(c, b, &n)).collect::<Vec<_>>() })))
            }
            (Method::Post, ["boards", b, "cards"]) => {
                live_board(conn, b)?;
                let body = parse(body)?;
                if body.get("title").is_none() {
                    return Err(err(400, "title is required"));
                }
                let list = match body["listId"].as_str() {
                    Some(l) => l.to_string(),
                    None => super::extras::first_list(conn, b).ok_or_else(|| err(400, "The board has no lists"))?,
                };
                let mut fields = body.as_object().cloned().unwrap_or_default();
                fields.insert("listId".into(), list.into());
                let mut out = Map::new();
                card_fields(conn, b, &Value::Object(fields), &mut out)?;
                out.insert("createdAt".into(), store::now().into());
                for (k, v) in [("description", json!("")), ("priority", json!(0)), ("completed", json!(false)), ("archived", json!(false))] {
                    out.entry(k).or_insert(v);
                }
                let card = save_card(conn, &user, &store::random_hex(16), b, out)?;
                Ok(Reply { status: 201, ..ok(card) })
            }
            (Method::Get, ["cards", c]) => {
                let (card, b) = find_card(conn, c)?;
                let n = names(conn, &b).map_err(db)?;
                let mut out = card_json(&card, &b, &n);
                let of_card = |kind: &str| -> Result<Vec<Item>, Reply> {
                    let mut v = items(conn, &b, kind).map_err(db)?;
                    v.retain(|x| x.data["cardUid"].as_str() == Some(c));
                    Ok(v)
                };
                let mut checklist = of_card("checklist")?;
                checklist.sort_by_key(|x| pos(&x.data));
                out["checklist"] = checklist.iter().map(|x| json!({ "id": x.uid, "text": text(&x.data, "text"), "done": x.data["done"].as_bool().unwrap_or(false) })).collect();
                let mut comments = of_card("comment")?;
                comments.sort_by_key(|x| x.data["createdAt"].as_i64().unwrap_or(0));
                out["comments"] = comments
                    .iter()
                    .map(|x| {
                        let who = x.data["authorUid"].as_str();
                        json!({ "id": x.uid, "body": text(&x.data, "body"), "createdAt": x.data["createdAt"].as_i64(),
                            "author": who.and_then(|w| n.people.get(w)).map(|name| json!({ "id": who, "name": name })) })
                    })
                    .collect();
                Ok(ok(out))
            }
            (Method::Patch, ["cards", c]) => {
                let (_, b) = find_card(conn, c)?;
                let mut out = Map::new();
                card_fields(conn, &b, &parse(body)?, &mut out)?;
                if out.is_empty() {
                    return Err(err(400, "Nothing to change"));
                }
                Ok(ok(save_card(conn, &user, c, &b, out)?))
            }
            (Method::Delete, ["cards", c]) => {
                let (_, b) = find_card(conn, c)?;
                let change = store::Change { kind: "card".into(), uid: c.to_string(), board_uid: b, data: json!({}), updated_at: store::now(), deleted: true };
                match store::apply(conn, &user, &change).map_err(db)? {
                    store::Outcome::Accepted(_) => Ok(ok(json!({ "deleted": true }))),
                    store::Outcome::Rejected(m) => Err(err(400, &m)),
                    store::Outcome::Stale(_) => Err(err(409, "Someone changed this card at the same moment; try again")),
                }
            }
            (Method::Post, ["cards", c, "comments"]) => {
                let (_, b) = find_card(conn, c)?;
                let text: String = parse(body)?["body"].as_str().unwrap_or("").trim().chars().take(10_000).collect();
                if text.is_empty() {
                    return Err(err(400, "body is required"));
                }
                let uid = store::random_hex(16);
                let at = store::now();
                let data = json!({ "cardUid": c, "authorUid": user.uid, "body": text, "createdAt": at });
                super::extras::put(conn, &user, "comment", &uid, &b, data).map_err(|e| err(400, &e))?;
                Ok(Reply { status: 201, ..ok(json!({ "id": uid, "body": text, "createdAt": at, "author": { "id": user.uid, "name": key.name } })) })
            }
            (Method::Get, ["members"]) => {
                let people: Vec<Value> = store::users(conn).map_err(db)?.into_iter().map(|u| json!({ "id": u.uid, "name": u.name, "role": u.role })).collect();
                Ok(ok(json!({ "members": people })))
            }
            _ => Err(err(404, &format!("Unknown API address. See {BASE} in the server panel's API guide."))),
        }
    })())
}
