//! Extras for servers with a public address: calendar feeds, incoming webhooks,
//! GitHub pull-request links, a Discord slash command, email digests, crash
//! reports and a phone-friendly page. None of these run unless an admin sets them up.

use super::{auth, base_url, err, ok, store, Ctx, Reply, ICS, HTML};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use store::{Change, Outcome, User};
use tiny_http::{Method, Request};

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS hooks (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL,
  secret TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL DEFAULT '',
  board_uid TEXT NOT NULL,
  list_uid TEXT NOT NULL DEFAULT '',
  done_list_uid TEXT NOT NULL DEFAULT '',
  created_by TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS crash_reports (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_name TEXT NOT NULL,
  version TEXT NOT NULL,
  os TEXT NOT NULL,
  message TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
"#;

/// Settings an admin can change for the extras (secrets are never sent back).
const SETTINGS: &[&str] = &[
    "discordPublicKey", "discordBoard", "discordList", "smtpHost", "smtpPort", "smtpUser", "smtpPass", "smtpFrom", "digestHour",
];
const SECRET_SETTINGS: &[&str] = &["smtpPass"];
const DISCORD_SETTINGS: &[&str] = &["discordPublicKey", "discordBoard", "discordList"];

pub fn settings_json(conn: &Connection) -> Value {
    let mut m = serde_json::Map::new();
    for k in SETTINGS {
        let v = store::meta(conn, k).unwrap_or_default();
        if SECRET_SETTINGS.contains(k) {
            m.insert(format!("{k}Set"), json!(store::smtp_pass(conn).is_some()));
        } else {
            m.insert((*k).into(), json!(v));
        }
    }
    Value::Object(m)
}

pub fn save_settings(conn: &Connection, body: &Value) -> rusqlite::Result<()> {
    // The saved password only goes to the mail server it was entered for. Otherwise an
    // admin could have it sent to a server of their own.
    let moved = ["smtpHost", "smtpPort"].iter().any(|k| {
        body.get(*k).and_then(|v| v.as_str()).is_some_and(|v| v.trim() != store::meta(conn, k).unwrap_or_default())
    });
    if moved {
        store::set_smtp_pass(conn, "")?;
    }
    for k in SETTINGS {
        if let Some(v) = body.get(*k).and_then(|v| v.as_str()) {
            // An empty secret means "keep the current one".
            if SECRET_SETTINGS.contains(k) {
                if !v.is_empty() {
                    store::set_smtp_pass(conn, v.trim())?;
                }
                continue;
            }
            store::set_meta(conn, k, v.trim())?;
        }
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.iter().map(|b| b ^ 0x36).collect::<Vec<_>>());
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.iter().map(|b| b ^ 0x5c).collect::<Vec<_>>());
    outer.update(inner.finalize());
    outer.finalize().to_vec()
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn header(req: &Request, name: &str) -> Option<String> {
    super::header(req, name)
}

// ---------------------------------------------------------------------------
// Writing cards and comments on behalf of an integration

fn new_uid() -> String {
    store::random_hex(16)
}

pub(crate) fn next_position(conn: &Connection, board_uid: &str, list_uid: &str) -> i64 {
    conn.query_row(
        "SELECT COALESCE(MAX(CAST(json_extract(data, '$.position') AS INTEGER)), -1) + 1 FROM entities \
         WHERE kind = 'card' AND board_uid = ?1 AND deleted = 0 AND json_extract(data, '$.listUid') = ?2",
        params![board_uid, list_uid],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

pub(crate) fn put(conn: &Connection, user: &User, kind: &str, uid: &str, board_uid: &str, data: Value) -> Result<(), String> {
    if store::storage_full(conn, 0) {
        return Err(store::FULL.into());
    }
    let c = Change { kind: kind.into(), uid: uid.into(), board_uid: board_uid.into(), data, updated_at: store::now(), deleted: false };
    match store::apply(conn, user, &c).map_err(|e| e.to_string())? {
        Outcome::Accepted(_) => Ok(()),
        Outcome::Stale(_) => Err("Someone changed this at the same moment; try again".into()),
        Outcome::Rejected(m) => Err(m),
    }
}

pub fn create_card(conn: &Connection, user: &User, board_uid: &str, list_uid: &str, title: &str, description: &str) -> Result<String, String> {
    let uid = new_uid();
    let title: String = title.trim().chars().take(300).collect();
    if title.is_empty() {
        return Err("A title is required".into());
    }
    let data = json!({
        "listUid": list_uid, "title": title, "description": description.chars().take(20_000).collect::<String>(),
        "priority": 0, "position": next_position(conn, board_uid, list_uid), "createdAt": store::now(),
        "completed": false, "archived": false,
    });
    put(conn, user, "card", &uid, board_uid, data)?;
    Ok(uid)
}

fn add_comment(conn: &Connection, user: &User, board_uid: &str, card_uid: &str, body: &str) -> Result<(), String> {
    let data = json!({ "cardUid": card_uid, "authorUid": user.uid, "body": body, "createdAt": store::now() });
    put(conn, user, "comment", &new_uid(), board_uid, data)
}

struct Hook {
    kind: String,
    board_uid: String,
    list_uid: String,
    done_list_uid: String,
    created_by: String,
}

fn hook_by_secret(conn: &Connection, secret: &str) -> Option<Hook> {
    conn.query_row(
        "SELECT kind, board_uid, list_uid, done_list_uid, created_by FROM hooks WHERE secret = ?1",
        [store::hash(secret)],
        |r| Ok(Hook { kind: r.get(0)?, board_uid: r.get(1)?, list_uid: r.get(2)?, done_list_uid: r.get(3)?, created_by: r.get(4)? }),
    )
    .optional()
    .ok()
    .flatten()
}

/// The member an integration acts as (whoever set it up), if they're still here.
fn acting_user(conn: &Connection, uid: &str) -> Result<User, Reply> {
    store::user(conn, uid).filter(|u| u.status == "active").ok_or_else(|| err(410, "The person who set up this integration has left the community"))
}

// ---------------------------------------------------------------------------
// Routes

pub fn route(ctx: &Ctx, conn: &Connection, req: &Request, method: &Method, seg: &[&str], body: &str) -> Option<Result<Reply, Reply>> {
    Some(match (method, seg) {
        (Method::Get, ["m"]) => Ok(Reply { status: 200, body: include_str!("mobile.html").into(), ctype: HTML }),
        (Method::Get, ["ical", file]) => ical(conn, file.trim_end_matches(".ics")),
        (Method::Post, ["api", "v1", "me", "feed"]) => (|| {
            let u = auth(conn, req)?;
            let token = store::random_hex(20);
            conn.execute("UPDATE users SET feed_token = ?1 WHERE uid = ?2", params![store::hash(&token), u.uid]).map_err(super::db)?;
            Ok(ok(json!({ "url": format!("{}/ical/{token}.ics", base_url(ctx, req)) })))
        })(),
        (Method::Get, ["api", "v1", "hooks"]) => (|| {
            admin(conn, req)?;
            let mut st = conn
                .prepare("SELECT h.id, h.kind, h.name, h.board_uid, h.list_uid, h.done_list_uid, u.name, h.created_at FROM hooks h LEFT JOIN users u ON u.uid = h.created_by ORDER BY h.id DESC")
                .map_err(super::db)?;
            let rows: Vec<Value> = st
                .query_map([], |r| {
                    Ok(json!({ "id": r.get::<_, i64>(0)?, "kind": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?, "boardUid": r.get::<_, String>(3)?,
                        "listUid": r.get::<_, String>(4)?, "doneListUid": r.get::<_, String>(5)?, "by": r.get::<_, Option<String>>(6)?, "createdAt": r.get::<_, i64>(7)? }))
                })
                .map_err(super::db)?
                .filter_map(|r| r.ok())
                .collect();
            Ok(ok(json!({ "hooks": rows })))
        })(),
        (Method::Post, ["api", "v1", "hooks"]) => (|| {
            let u = admin(conn, req)?;
            let r: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid request"))?;
            let kind = r["kind"].as_str().unwrap_or("");
            if !["incoming", "github"].contains(&kind) {
                return Err(err(400, "Kind must be incoming or github"));
            }
            let board = r["boardUid"].as_str().unwrap_or("");
            let exists: bool = conn.query_row("SELECT COUNT(*) > 0 FROM boards WHERE uid = ?1 AND deleted = 0", [board], |r| r.get(0)).unwrap_or(false);
            if !exists {
                return Err(err(400, "Pick a shared board"));
            }
            let secret = store::random_hex(20);
            conn.execute(
                "INSERT INTO hooks (kind, secret, name, board_uid, list_uid, done_list_uid, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![kind, store::hash(&secret), r["name"].as_str().unwrap_or(""), board, r["listUid"].as_str().unwrap_or(""),
                    r["doneListUid"].as_str().unwrap_or(""), u.uid, store::now()],
            )
            .map_err(super::db)?;
            store::log(conn, &u, if kind == "github" { "added GitHub link" } else { "added incoming webhook" }, r["name"].as_str().unwrap_or(""), "");
            let path = if kind == "github" { "github" } else { "hooks" };
            Ok(ok(json!({ "url": format!("{}/{path}/{secret}", base_url(ctx, req)), "secret": secret })))
        })(),
        (Method::Delete, ["api", "v1", "hooks", id]) => (|| {
            let u = admin(conn, req)?;
            let id: i64 = id.parse().map_err(|_| err(400, "Invalid id"))?;
            conn.execute("DELETE FROM hooks WHERE id = ?1", [id]).map_err(super::db)?;
            store::log(conn, &u, "removed integration", "", "");
            Ok(ok(json!({ "ok": true })))
        })(),
        (Method::Post, ["hooks", secret]) => incoming(conn, secret, body),
        (Method::Post, ["github", secret]) => github(conn, req, secret, body),
        (Method::Post, ["discord"]) => discord(conn, req, body),
        (Method::Get, ["api", "v1", "extras"]) => (|| {
            admin(conn, req)?;
            Ok(ok(settings_json(conn)))
        })(),
        (Method::Patch, ["api", "v1", "extras"]) => (|| {
            let u = admin(conn, req)?;
            let r: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid request"))?;
            // The Discord bridge adds cards as the first owner, so only owners set it up.
            if u.role != "owner" && DISCORD_SETTINGS.iter().any(|k| r.get(*k).is_some()) {
                return Err(err(403, "Only owners can set up the Discord bridge"));
            }
            save_settings(conn, &r).map_err(super::db)?;
            store::log(conn, &u, "changed server extras", "", "");
            Ok(ok(settings_json(conn)))
        })(),
        (Method::Post, ["api", "v1", "extras", "test-email"]) => (|| {
            let u = admin(conn, req)?;
            let to: String = conn.query_row("SELECT email FROM users WHERE uid = ?1", [&u.uid], |r| r.get(0)).unwrap_or_default();
            if to.is_empty() {
                return Err(err(400, "Add your email address first"));
            }
            let smtp = Smtp::load(conn).map_err(|e| err(400, &e))?;
            // Send off the request thread without holding the database.
            let dest = to.clone();
            std::thread::spawn(move || {
                if let Err(e) = smtp.send(&dest, "Tallystone test email", "Email from your community server works.") {
                    eprintln!("test email: {e}");
                }
            });
            Ok(ok(json!({ "ok": true, "to": to })))
        })(),
        (Method::Post, ["api", "v1", "crash"]) => (|| {
            let u = auth(conn, req)?;
            let r: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid request"))?;
            let cut = |k: &str, n: usize| r[k].as_str().unwrap_or("").chars().take(n).collect::<String>();
            conn.execute(
                "INSERT INTO crash_reports (user_name, version, os, message, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![u.name, cut("version", 40), cut("os", 80), cut("message", 8000), store::now()],
            )
            .map_err(super::db)?;
            let _ = conn.execute("DELETE FROM crash_reports WHERE id NOT IN (SELECT id FROM crash_reports ORDER BY id DESC LIMIT 200)", []);
            Ok(ok(json!({ "ok": true })))
        })(),
        (Method::Get, ["api", "v1", "crashes"]) => (|| {
            admin(conn, req)?;
            let mut st = conn.prepare("SELECT id, user_name, version, os, message, created_at FROM crash_reports ORDER BY id DESC LIMIT 100").map_err(super::db)?;
            let rows: Vec<Value> = st
                .query_map([], |r| {
                    Ok(json!({ "id": r.get::<_, i64>(0)?, "user": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?, "os": r.get::<_, String>(3)?,
                        "message": r.get::<_, String>(4)?, "at": r.get::<_, i64>(5)? }))
                })
                .map_err(super::db)?
                .filter_map(|r| r.ok())
                .collect();
            Ok(ok(json!({ "crashes": rows })))
        })(),
        _ => return None,
    })
}

fn admin(conn: &Connection, req: &Request) -> Result<User, Reply> {
    let u = auth(conn, req)?;
    if store::role_rank(&u.role) < 2 {
        return Err(err(403, "Only admins can do that"));
    }
    Ok(u)
}

// ---------------------------------------------------------------------------
// Calendar feed

fn ics_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n").replace('\r', "")
}

fn ical(conn: &Connection, token: &str) -> Result<Reply, Reply> {
    let u = conn
        .query_row("SELECT uid FROM users WHERE feed_token = ?1", [store::hash(token)], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|uid| store::user(conn, &uid))
        .ok_or_else(|| err(404, "This calendar link is no longer valid"))?;
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Tallystone//Community//EN\r\nCALSCALE:GREGORIAN\r\n");
    out.push_str(&format!("X-WR-CALNAME:{}\r\n", ics_text(&store::community_name(conn))));
    let mut st = conn
        .prepare(
            "SELECT e.uid, e.board_uid, json_extract(e.data, '$.title'), json_extract(e.data, '$.dueDate'), b.name FROM entities e \
             JOIN boards b ON b.uid = e.board_uid AND b.deleted = 0 \
             WHERE e.kind = 'card' AND e.deleted = 0 AND json_extract(e.data, '$.dueDate') IS NOT NULL AND json_extract(e.data, '$.dueDate') != '' \
               AND COALESCE(json_extract(e.data, '$.archived'), 0) = 0",
        )
        .map_err(super::db)?;
    let rows: Vec<(String, String, Option<String>, String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .map_err(super::db)?
        .filter_map(|r| r.ok())
        .collect();
    for (uid, board, title, due, board_name) in rows {
        if store::board_access(conn, &u, &board).is_none() {
            continue;
        }
        let digits: String = due.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() < 8 {
            continue;
        }
        let date = &digits[..8];
        out.push_str("BEGIN:VEVENT\r\n");
        out.push_str(&format!("UID:{uid}@tallystone\r\n"));
        if digits.len() >= 12 {
            out.push_str(&format!("DTSTART:{date}T{}00\r\n", &digits[8..12]));
        } else {
            out.push_str(&format!("DTSTART;VALUE=DATE:{date}\r\n"));
        }
        out.push_str(&format!("SUMMARY:{}\r\n", ics_text(title.as_deref().unwrap_or("Card"))));
        out.push_str(&format!("DESCRIPTION:{}\r\n", ics_text(&format!("Board: {board_name}"))));
        out.push_str("END:VEVENT\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    Ok(Reply { status: 200, body: out, ctype: ICS })
}

// ---------------------------------------------------------------------------
// Incoming webhooks: POST JSON {title, description} (also accepts {text} or {content}).

fn incoming(conn: &Connection, secret: &str, body: &str) -> Result<Reply, Reply> {
    let hook = hook_by_secret(conn, secret).filter(|h| h.kind == "incoming").ok_or_else(|| err(404, "Unknown webhook"))?;
    let user = acting_user(conn, &hook.created_by)?;
    let v: Value = serde_json::from_str(body).unwrap_or_else(|_| json!({ "title": body }));
    let title = ["title", "text", "content", "name"].iter().find_map(|k| v[*k].as_str()).unwrap_or("").to_string();
    let description = v["description"].as_str().or(v["body"].as_str()).unwrap_or("");
    let list = if hook.list_uid.is_empty() { first_list(conn, &hook.board_uid).ok_or_else(|| err(400, "The board has no lists"))? } else { hook.list_uid };
    let uid = create_card(conn, &user, &hook.board_uid, &list, &title, description).map_err(|e| err(400, &e))?;
    Ok(ok(json!({ "ok": true, "cardUid": uid })))
}

pub(crate) fn first_list(conn: &Connection, board_uid: &str) -> Option<String> {
    conn.query_row(
        "SELECT uid FROM entities WHERE kind = 'list' AND board_uid = ?1 AND deleted = 0 AND COALESCE(json_extract(data, '$.archived'), 0) = 0 \
         ORDER BY CAST(json_extract(data, '$.position') AS INTEGER) LIMIT 1",
        [board_uid],
        |r| r.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

// ---------------------------------------------------------------------------
// GitHub: mention a card code (TS-1a2b3c4d) in a pull request's title, body or
// branch to link it; when the pull request is merged the card moves to the done list.

/// Card codes look like TS-<first 8 characters of the card's id>.
fn card_codes(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    let mut rest = lower.as_str();
    while let Some(i) = rest.find("ts-") {
        let code: String = rest[i + 3..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if code.len() >= 6 && !out.contains(&code) {
            out.push(code);
        }
        rest = &rest[i + 3..];
    }
    out
}

fn github(conn: &Connection, req: &Request, secret: &str, body: &str) -> Result<Reply, Reply> {
    let hook = hook_by_secret(conn, secret).filter(|h| h.kind == "github").ok_or_else(|| err(404, "Unknown webhook"))?;
    // GitHub signs each delivery with the webhook secret (the last part of the URL).
    // That's the same secret as in the URL, so the signature only proves the sender
    // knows the URL. A separate signing secret would break every GitHub hook already
    // set up (they were told to use this one), so it stays until hooks can be migrated.
    let sig = header(req, "X-Hub-Signature-256").unwrap_or_default();
    let want = format!("sha256={}", hex(&hmac_sha256(secret.as_bytes(), body.as_bytes())));
    if !same(sig.as_bytes(), want.as_bytes()) {
        return Err(err(401, "Signature doesn't match. Set the webhook secret to the last part of the URL."));
    }
    let event = header(req, "X-GitHub-Event").unwrap_or_default();
    if event == "ping" {
        return Ok(ok(json!({ "ok": true, "pong": true })));
    }
    if event != "pull_request" {
        return Ok(ok(json!({ "ok": true, "ignored": event })));
    }
    let user = acting_user(conn, &hook.created_by)?;
    let v: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid JSON"))?;
    let action = v["action"].as_str().unwrap_or("");
    let pr = &v["pull_request"];
    let merged = action == "closed" && pr["merged"].as_bool().unwrap_or(false);
    if action != "opened" && !merged {
        return Ok(ok(json!({ "ok": true, "ignored": action })));
    }
    let text = format!("{} {} {}", pr["title"].as_str().unwrap_or(""), pr["body"].as_str().unwrap_or(""), pr["head"]["ref"].as_str().unwrap_or(""));
    let (title, url) = (pr["title"].as_str().unwrap_or("Pull request"), pr["html_url"].as_str().unwrap_or(""));
    let mut linked = 0;
    for code in card_codes(&text) {
        let card: Option<(String, String)> = conn
            .query_row(
                "SELECT uid, data FROM entities WHERE kind = 'card' AND board_uid = ?1 AND deleted = 0 AND uid LIKE ?2 LIMIT 1",
                params![hook.board_uid, format!("{code}%")],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(super::db)?;
        let Some((card_uid, data)) = card else { continue };
        linked += 1;
        let note = if merged { format!("✅ Pull request merged: {title}\n{url}") } else { format!("🔗 Pull request opened: {title}\n{url}") };
        add_comment(conn, &user, &hook.board_uid, &card_uid, &note).map_err(|e| err(400, &e))?;
        if merged && !hook.done_list_uid.is_empty() {
            let mut d: Value = serde_json::from_str(&data).unwrap_or(json!({}));
            d["listUid"] = json!(hook.done_list_uid);
            d["position"] = json!(next_position(conn, &hook.board_uid, &hook.done_list_uid));
            put(conn, &user, "card", &card_uid, &hook.board_uid, d).map_err(|e| err(400, &e))?;
        }
    }
    Ok(ok(json!({ "ok": true, "linked": linked })))
}

// ---------------------------------------------------------------------------
// Discord slash command (/tally add <title>, /tally list) through the
// Interactions Endpoint URL. Requests are signed with the app's public key.

fn discord(conn: &Connection, req: &Request, body: &str) -> Result<Reply, Reply> {
    let key = store::meta(conn, "discordPublicKey").unwrap_or_default();
    let (Some(key), Some(sig), Some(ts)) =
        (unhex(&key), header(req, "X-Signature-Ed25519").and_then(|s| unhex(&s)), header(req, "X-Signature-Timestamp"))
    else {
        return Err(err(401, "invalid request signature"));
    };
    let (Ok(key), Ok(sig)) = (<[u8; 32]>::try_from(key.as_slice()), <[u8; 64]>::try_from(sig.as_slice())) else {
        return Err(err(401, "invalid request signature"));
    };
    let verified = ed25519_dalek::VerifyingKey::from_bytes(&key)
        .map(|k| k.verify_strict(format!("{ts}{body}").as_bytes(), &ed25519_dalek::Signature::from_bytes(&sig)).is_ok())
        .unwrap_or(false);
    if !verified {
        return Err(err(401, "invalid request signature"));
    }
    let v: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid JSON"))?;
    if v["type"].as_i64() == Some(1) {
        return Ok(ok(json!({ "type": 1 })));
    }
    let say = |text: String| Ok(ok(json!({ "type": 4, "data": { "content": text, "flags": 64 } })));
    let board = store::meta(conn, "discordBoard").unwrap_or_default();
    if board.is_empty() {
        return say("This community hasn't picked a board for Discord yet.".into());
    }
    let sub = &v["data"]["options"][0];
    match sub["name"].as_str() {
        Some("add") => {
            let title = sub["options"].as_array().and_then(|o| o.iter().find(|x| x["name"] == "title")).and_then(|x| x["value"].as_str()).unwrap_or("");
            let who = v["member"]["user"]["global_name"].as_str().or(v["member"]["user"]["username"].as_str()).unwrap_or("someone");
            // Cards from Discord are added as the community's first owner.
            let owner: Option<String> = conn.query_row("SELECT uid FROM users WHERE role = 'owner' AND status = 'active' ORDER BY created_at LIMIT 1", [], |r| r.get(0)).optional().ok().flatten();
            let Some(user) = owner.and_then(|o| store::user(conn, &o)) else { return say("No owner to add cards as.".into()) };
            let list = store::meta(conn, "discordList").filter(|l| !l.is_empty()).or_else(|| first_list(conn, &board));
            let Some(list) = list else { return say("The board has no lists.".into()) };
            match create_card(conn, &user, &board, &list, title, &format!("Added from Discord by {who}")) {
                Ok(_) => Ok(ok(json!({ "type": 4, "data": { "content": format!("Added **{}** to the board.", title.replace('*', "")) } }))),
                Err(e) => say(e),
            }
        }
        Some("list") => {
            let mut st = conn
                .prepare(
                    "SELECT json_extract(data, '$.title') FROM entities WHERE kind = 'card' AND board_uid = ?1 AND deleted = 0 \
                     AND COALESCE(json_extract(data, '$.completed'), 0) = 0 AND COALESCE(json_extract(data, '$.archived'), 0) = 0 ORDER BY updated_at DESC LIMIT 15",
                )
                .map_err(super::db)?;
            let titles: Vec<String> = st.query_map([&board], |r| r.get::<_, Option<String>>(0)).map_err(super::db)?.filter_map(|r| r.ok().flatten()).collect();
            say(if titles.is_empty() { "No open cards.".into() } else { titles.iter().map(|t| format!("• {t}")).collect::<Vec<_>>().join("\n") })
        }
        _ => say("Try /tally add or /tally list.".into()),
    }
}

// ---------------------------------------------------------------------------
// Email digest

/// Email settings, read under the database lock and used after it's released.
pub struct Smtp {
    host: String,
    port: u16,
    from: String,
    user: Option<String>,
    pass: Option<String>,
}

impl Smtp {
    pub fn load(conn: &Connection) -> Result<Smtp, String> {
        let host = store::meta(conn, "smtpHost").filter(|h| !h.is_empty()).ok_or("Set up email (SMTP) first")?;
        Ok(Smtp {
            host,
            port: store::meta(conn, "smtpPort").and_then(|p| p.parse().ok()).unwrap_or(587),
            from: store::meta(conn, "smtpFrom").filter(|f| !f.is_empty()).or_else(|| store::meta(conn, "smtpUser")).ok_or("Set the From address")?,
            user: store::meta(conn, "smtpUser").filter(|u| !u.is_empty()),
            pass: store::smtp_pass(conn),
        })
    }

    pub fn send(&self, to: &str, subject: &str, text: &str) -> Result<(), String> {
        use lettre::message::{header::ContentType, Mailbox};
        use lettre::transport::smtp::authentication::Credentials;
        use lettre::{Message, SmtpTransport, Transport};
        let msg = Message::builder()
            .from(self.from.parse::<Mailbox>().map_err(|e| format!("From address: {e}"))?)
            .to(to.parse::<Mailbox>().map_err(|e| format!("Recipient: {e}"))?)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(text.to_string())
            .map_err(|e| e.to_string())?;
        // 465: TLS from the start; 25: plain (local relays); anything else: STARTTLS.
        let builder = match self.port {
            465 => SmtpTransport::relay(&self.host).map_err(|e| e.to_string())?,
            25 => SmtpTransport::builder_dangerous(&self.host),
            _ => SmtpTransport::starttls_relay(&self.host).map_err(|e| e.to_string())?,
        };
        let mut builder = builder.port(self.port).timeout(Some(std::time::Duration::from_secs(20)));
        if let (Some(u), Some(p)) = (&self.user, &self.pass) {
            builder = builder.credentials(Credentials::new(u.clone(), p.clone()));
        }
        builder.build().send(&msg).map(|_| ()).map_err(|e| format!("Couldn't send email: {e}"))
    }
}

/// What's due for one member over the next day, and what changed yesterday.
fn digest_for(conn: &Connection, user: &User) -> Option<String> {
    let now = store::now();
    let today = civil(now);
    let tomorrow = civil(now + 86_400_000);
    let mut st = conn
        .prepare(
            "SELECT e.board_uid, json_extract(e.data, '$.title'), json_extract(e.data, '$.dueDate'), b.name FROM entities e JOIN boards b ON b.uid = e.board_uid AND b.deleted = 0 \
             WHERE e.kind = 'card' AND e.deleted = 0 AND COALESCE(json_extract(e.data, '$.completed'), 0) = 0 AND COALESCE(json_extract(e.data, '$.archived'), 0) = 0 \
               AND json_extract(e.data, '$.dueDate') IS NOT NULL AND json_extract(e.data, '$.dueDate') != '' AND substr(json_extract(e.data, '$.dueDate'), 1, 10) <= ?1 \
               AND EXISTS (SELECT 1 FROM json_each(json_extract(e.data, '$.memberUids')) WHERE value = ?2)",
        )
        .ok()?;
    let due: Vec<(String, String, String, String)> = st
        .query_map(params![tomorrow, user.uid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, String>(2)?, r.get::<_, String>(3)?)))
        .ok()?
        .filter_map(|r| r.ok())
        .filter(|(b, ..)| store::board_access(conn, user, b).is_some())
        .collect();
    let changed: i64 = conn
        .query_row("SELECT COUNT(*) FROM entities WHERE updated_at > ?1 AND (updated_by IS NULL OR updated_by != ?2)", params![now - 86_400_000, user.uid], |r| r.get(0))
        .unwrap_or(0);
    if due.is_empty() && changed == 0 {
        return None;
    }
    let mut text = format!("Hi {},\n\nHere's your daily summary from {}.\n\n", user.name, store::community_name(conn));
    if !due.is_empty() {
        text.push_str("Your cards that are due:\n");
        for (_, title, d, board) in &due {
            // A member's app sends this text: cut it by characters, never mid-character.
            let when = if d.get(..10).unwrap_or(d) < today.as_str() { "overdue" } else if d.starts_with(&today) { "today" } else { "tomorrow" };
            text.push_str(&format!("  • {title} ({board}, {when})\n"));
        }
        text.push('\n');
    }
    if changed > 0 {
        text.push_str(&format!("{changed} change{} by others in the last day.\n", if changed == 1 { "" } else { "s" }));
    }
    text.push_str("\nYou get this because you added your email in Tallystone. Remove it in Settings → Community to stop.\n");
    Some(text)
}

/// "YYYY-MM-DD" (UTC) for a millisecond timestamp.
pub(crate) fn civil(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

/// Background thread: once a day at the chosen hour (UTC), email each member who added an address.
pub fn digest_loop(ctx: std::sync::Arc<Ctx>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        if ctx.stopped.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let conn = ctx.db();
        let Some(hour) = store::meta(&conn, "digestHour").and_then(|h| h.parse::<i64>().ok()) else { continue };
        if store::meta(&conn, "smtpHost").unwrap_or_default().is_empty() {
            continue;
        }
        let now = store::now();
        let today = civil(now);
        let hour_now = now.div_euclid(3_600_000).rem_euclid(24);
        if hour_now != hour || store::meta(&conn, "digestSent").as_deref() == Some(today.as_str()) {
            continue;
        }
        let _ = store::set_meta(&conn, "digestSent", &today);
        let Ok(smtp) = Smtp::load(&conn) else { continue };
        let name = store::community_name(&conn);
        let mails: Vec<(String, String, String)> = store::users(&conn)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|u| {
                let email: String = conn.query_row("SELECT email FROM users WHERE uid = ?1", [&u.uid], |r| r.get(0)).ok()?;
                if email.is_empty() {
                    return None;
                }
                Some((u.name.clone(), email, digest_for(&conn, &u)?))
            })
            .collect();
        drop(conn);
        for (who, email, text) in mails {
            if let Err(e) = smtp.send(&email, &format!("Your day in {name}"), &text) {
                eprintln!("digest to {who}: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc4231() {
        let mac = hmac_sha256(b"key", b"The quick brown fox jumps over the lazy dog");
        assert_eq!(hex(&mac), "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8");
    }

    #[test]
    fn finds_card_codes() {
        assert_eq!(card_codes("Fix login (TS-1a2b3c4d) and ts-ABCDEF12"), vec!["1a2b3c4d", "abcdef12"]);
        assert!(card_codes("ts-12 is too short").is_empty());
    }

    #[test]
    fn digest_survives_odd_dates() {
        let dir = std::env::temp_dir().join(format!("tallystone-digest-{}", store::random_hex(4)));
        let conn = store::open(&dir).unwrap();
        let u = User { uid: "u1".into(), name: "U".into(), color: "sky".into(), role: "owner".into(), created_at: 0, last_seen: 0, avatar_rev: 0, bio: String::new(), status: "active".into() };
        conn.execute("INSERT INTO boards (uid, name, created_by, created_at) VALUES ('b', 'B', 'u1', 0)", []).unwrap();
        for (uid, due) in [("c1", "000000000é"), ("c2", "é"), ("c3", "2000-01-01")] {
            let data = json!({ "title": uid, "dueDate": due, "memberUids": ["u1"] }).to_string();
            conn.execute("INSERT INTO entities (kind, uid, board_uid, data, updated_at, rev) VALUES ('card', ?1, 'b', ?2, 0, 1)", params![uid, data]).unwrap();
        }
        let text = digest_for(&conn, &u).expect("a digest");
        assert!(text.contains("c3 (B, overdue)"), "{text}");
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(1_797_000_000_000), "2026-12-11");
    }
}
