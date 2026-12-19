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
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// Fallback poll interval when instant updates aren't available (older servers).
const LOOP_SECS: u64 = 4;
/// Safety-net poll interval while instant updates are working.
const LIVE_LOOP_SECS: u64 = 30;
/// Short pause after a local edit so a multi-row change (e.g. a drag) goes out as one batch.
const BATCH_MS: u64 = 25;
const KIND_ORDER: &[&str] = &["board", "field", "milestone", "label", "list", "card", "checklist", "comment", "reaction", "attachment", "time_entry"];

static WAKE: OnceLock<Mutex<mpsc::Sender<()>>> = OnceLock::new();
/// True while applying changes from the server (so they don't trigger a push).
static APPLYING: AtomicBool = AtomicBool::new(false);
static STATUS: Mutex<BTreeMap<i64, RunState>> = Mutex::new(BTreeMap::new());
/// Communities whose instant-update connection is working.
static LIVE_SET: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());
/// Communities that have a watcher thread running.
static WATCHERS: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());
/// Latest presence list from each community (merged for the UI).
static PRESENCE: Mutex<BTreeMap<i64, Vec<Value>>> = Mutex::new(BTreeMap::new());

fn emit_presence(app: &AppHandle, cid: i64, list: Option<Value>) {
    let merged: Vec<Value> = match PRESENCE.lock() {
        Ok(mut p) => {
            match list.and_then(|v| v.as_array().cloned()) {
                Some(l) => p.insert(cid, l),
                None => p.remove(&cid),
            };
            p.values().flatten().cloned().collect()
        }
        Err(_) => return,
    };
    let _ = app.emit("community-presence", merged);
}

thread_local! {
    /// Community the current background thread works on (0 = the one picked in the UI).
    static CID: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// Settings stored separately for each community. Community 1 keeps the
/// original unprefixed keys, so existing connections carry on unchanged.
const PER_COMMUNITY: &[&str] = &[
    "token", "url", "userUid", "userName", "role", "communityName", "communityWorkspace", "revoked", "renamed",
    "nameTaken", "profileDirty", "ignoredBoards", "boardAccess", "peer", "pendingJoins", "peerPort",
];

/// While alive, community-scoped settings and queries on this thread use `cid`.
struct InCommunity(i64);
impl InCommunity {
    fn new(cid: i64) -> Self {
        InCommunity(CID.with(|c| c.replace(cid)))
    }
}
impl Drop for InCommunity {
    fn drop(&mut self) {
        CID.with(|c| c.set(self.0));
    }
}

fn raw_meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM sync_meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

/// Ids of the communities this app belongs to (in the order they were joined).
fn communities(conn: &Connection) -> Vec<i64> {
    if let Some(v) = raw_meta(conn, "communities").and_then(|v| serde_json::from_str::<Vec<i64>>(&v).ok()) {
        return v;
    }
    if raw_meta(conn, "token").is_some() {
        vec![1]
    } else {
        vec![]
    }
}

fn set_communities(conn: &Connection, list: &[i64]) -> AppResult<()> {
    set_raw_meta(conn, "communities", &serde_json::to_string(list).unwrap_or_default())
}

/// The community the UI is showing (Settings → Community and management actions).
fn active_cid(conn: &Connection) -> i64 {
    raw_meta(conn, "activeCommunity").and_then(|v| v.parse().ok()).unwrap_or_else(|| communities(conn).first().copied().unwrap_or(1))
}

fn cur_cid(conn: &Connection) -> i64 {
    match CID.with(|c| c.get()) {
        0 => active_cid(conn),
        c => c,
    }
}

fn meta_key(conn: &Connection, key: &str) -> String {
    match cur_cid(conn) {
        c if c != 1 && PER_COMMUNITY.contains(&key) => format!("c{c}:{key}"),
        _ => key.to_string(),
    }
}

/// Community a shared board belongs to.
fn board_cid(conn: &Connection, board_id: i64) -> Option<i64> {
    conn.query_row("SELECT community FROM sync_boards WHERE board_id = ?1", [board_id], |r| r.get(0)).optional().ok().flatten()
}

fn set_raw_meta(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO sync_meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn set_status(cid: i64, f: impl FnOnce(&mut RunState)) {
    if let Ok(mut st) = STATUS.lock() {
        f(st.entry(cid).or_insert(RunState { last_sync: None, last_error: None }));
    }
}

fn get_status(cid: i64) -> (Option<i64>, Option<String>) {
    STATUS.lock().ok().and_then(|s| s.get(&cid).map(|r| (r.last_sync, r.last_error.clone()))).unwrap_or((None, None))
}
static HOST: Mutex<Option<tallystone_server::Running>> = Mutex::new(None);
/// Whether the running host also listens on the local network.
static HOST_LAN: AtomicBool = AtomicBool::new(false);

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
    raw_meta(conn, &meta_key(conn, key))
}

pub fn set_meta(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    set_raw_meta(conn, &meta_key(conn, key), value)
}

fn del_meta(conn: &Connection, key: &str) -> AppResult<()> {
    conn.execute("DELETE FROM sync_meta WHERE key = ?1", [meta_key(conn, key)])?;
    Ok(())
}

/// While alive, local triggers ignore writes (used when applying remote data).
struct Applying<'a>(&'a Connection);
impl<'a> Applying<'a> {
    fn new(conn: &'a Connection) -> AppResult<Self> {
        conn.execute("UPDATE sync_ctl SET applying = 1 WHERE id = 1", [])?;
        APPLYING.store(true, Ordering::SeqCst);
        Ok(Applying(conn))
    }
}
impl Drop for Applying<'_> {
    fn drop(&mut self) {
        let _ = self.0.execute("UPDATE sync_ctl SET applying = 0 WHERE id = 1", []);
        APPLYING.store(false, Ordering::SeqCst);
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

// ---------------------------------------------------------------------------
// Shared files (attachments, wallpapers): content-addressed blobs on the server.

fn blob_agent(secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout(Duration::from_secs(secs)).build()
}

fn blob_exists(sess: &Session, hash: &str) -> AppResult<bool> {
    match blob_agent(15).head(&format!("{}/api/v1/blobs/{hash}", sess.url)).set("Authorization", &format!("Bearer {}", sess.token)).call() {
        Ok(_) => Ok(true),
        Err(ureq::Error::Status(404, _)) => Ok(false),
        Err(ureq::Error::Status(code, _)) => Err(bad(format!("File check failed (HTTP {code})"))),
        Err(e) => Err(bad(format!("Can't reach the community server: {e}"))),
    }
}

fn blob_put(sess: &Session, hash: &str, bytes: &[u8]) -> AppResult<()> {
    match blob_agent(120)
        .put(&format!("{}/api/v1/blobs/{hash}", sess.url))
        .set("Authorization", &format!("Bearer {}", sess.token))
        .set("Content-Type", "application/octet-stream")
        .send_bytes(bytes)
    {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(_, r)) => {
            let v: Value = r.into_json().unwrap_or(Value::Null);
            Err(bad(format!("File upload failed: {}", v["error"].as_str().unwrap_or("server error"))))
        }
        Err(e) => Err(bad(format!("File upload failed: {e}"))),
    }
}

fn blob_get(sess: &Session, hash: &str) -> AppResult<Vec<u8>> {
    let r = blob_agent(120)
        .get(&format!("{}/api/v1/blobs/{hash}", sess.url))
        .set("Authorization", &format!("Bearer {}", sess.token))
        .call()
        .map_err(|e| bad(format!("File download failed: {e}")))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), crate::blobs::MAX_BLOB as u64 + 1), &mut bytes)?;
    if crate::blobs::hash(&bytes) != hash {
        return Err(bad("A downloaded file was damaged"));
    }
    Ok(bytes)
}

/// Give older attachments on shared boards a content id so they can sync.
fn backfill_blobs(conn: &Connection) -> AppResult<()> {
    let mut st = conn.prepare(
        "SELECT a.id, a.path FROM attachments a JOIN cards c ON c.id = a.card_id JOIN lists l ON l.id = c.list_id \
         WHERE a.blob = '' AND a.path != '' AND a.size <= ?1 AND l.board_id IN (SELECT board_id FROM sync_boards WHERE community = ?2) LIMIT 20",
    )?;
    let rows = st.query_map([crate::blobs::MAX_BLOB as i64, cur_cid(conn)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    for (id, path) in rows {
        if !db::own_file(conn, &path) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path) {
            conn.execute(
                "UPDATE attachments SET blob = ?1, mime = ?2 WHERE id = ?3",
                params![crate::blobs::hash(&bytes), crate::blobs::mime_of(&bytes), id],
            )?;
        }
    }
    Ok(())
}

/// Make sure the server has every file the outgoing changes refer to.
fn upload_blobs(app: &AppHandle, db: &Db, sess: &Session, changes: &[Value]) -> AppResult<()> {
    let mut wanted: Vec<(String, std::path::PathBuf)> = Vec::new();
    {
        let conn = db.conn()?;
        for c in changes {
            if c["deleted"].as_bool().unwrap_or(false) {
                continue;
            }
            let (hash, path) = match c["kind"].as_str() {
                Some("attachment") => {
                    let h = s(&c["data"], "blob");
                    let p: Option<String> = conn
                        .query_row("SELECT path FROM attachments WHERE blob = ?1 AND path != '' LIMIT 1", [&h], |r| r.get(0))
                        .optional()?;
                    (h, p.map(std::path::PathBuf::from))
                }
                Some("board") => {
                    let h = s(&c["data"], "wallpaper");
                    let p = crate::blobs::path(app, &h).ok();
                    (h, p)
                }
                _ => continue,
            };
            if let Some(p) = path.filter(|p| p.exists()) {
                if crate::blobs::valid_hash(&hash) && !wanted.iter().any(|(h, _)| *h == hash) {
                    wanted.push((hash, p));
                }
            }
        }
    }
    for (hash, path) in wanted {
        if !blob_exists(sess, &hash)? {
            blob_put(sess, &hash, &std::fs::read(&path)?)?;
        }
    }
    Ok(())
}

/// Fetch files other members shared that this computer doesn't have yet.
/// Returns the boards whose cards or wallpaper changed.
fn download_blobs(app: &AppHandle, db: &Db, sess: &Session) -> AppResult<Vec<i64>> {
    let (attachments, wallpapers): (Vec<(String, i64)>, Vec<(String, i64)>) = {
        let conn = db.conn()?;
        let mut st = conn.prepare(
            "SELECT a.blob, l.board_id, a.path FROM attachments a JOIN cards c ON c.id = a.card_id JOIN lists l ON l.id = c.list_id \
             WHERE a.blob != '' AND l.board_id IN (SELECT board_id FROM sync_boards WHERE community = ?1)",
        )?;
        let cid = cur_cid(&conn);
        let rows = st.query_map([cid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?.collect::<Result<Vec<_>, _>>()?;
        let a = rows.into_iter().filter(|(_, _, p)| p.is_empty() || !std::path::Path::new(p).exists()).map(|(h, b, _)| (h, b)).collect();
        let mut st = conn.prepare("SELECT wallpaper, id FROM boards WHERE wallpaper != '' AND id IN (SELECT board_id FROM sync_boards WHERE community = ?1)")?;
        let w = st.query_map([cid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        (a, w.into_iter().filter(|(h, _)| crate::blobs::path(app, h).map(|p| !p.exists()).unwrap_or(false)).collect())
    };
    let mut boards = Vec::new();
    // A few files per pass keeps each sync short; the rest come next time.
    for (hash, board) in attachments.into_iter().chain(wallpapers).take(12) {
        let path = match crate::blobs::path(app, &hash) {
            Ok(p) if p.exists() => p,
            Ok(_) => match blob_get(sess, &hash).and_then(|b| crate::blobs::save(app, &b)) {
                Ok(_) => crate::blobs::path(app, &hash)?,
                Err(_) => continue,
            },
            Err(_) => continue,
        };
        let conn = db.conn()?;
        conn.execute(
            "UPDATE attachments SET path = ?1 WHERE blob = ?2 AND (path = '' OR path = ?1)",
            params![path.to_string_lossy(), hash],
        )?;
        boards.push(board);
    }
    boards.sort();
    boards.dedup();
    Ok(boards)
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
    api_in(db, None, method, path, body).await
}

/// Like `api`, for a specific community (None = the one picked in the UI).
async fn api_in(db: &Db, cid: Option<i64>, method: &'static str, path: String, body: Option<Value>) -> AppResult<Value> {
    let sess = {
        let conn = db.conn()?;
        let _c = cid.map(InCommunity::new);
        session(&conn).ok_or_else(|| bad("Not connected to a community"))?
    };
    blocking(move || {
        http_t(method, &format!("{}{path}", sess.url), Some(&sess.token), body, UI_TIMEOUT)
            .map_err(|e| bad(e.to_string().trim_start_matches("UNAUTHORIZED: ").to_string()))
    })
    .await
}

/// Push local edits to the community the moment they happen.
pub fn install_change_hook(conn: &mut Connection) {
    let hooked = conn.update_hook(Some(|_action, _db: &str, table: &str, _row: i64| {
        if !APPLYING.load(Ordering::Relaxed) && (table == "sync_tombstones" || db::SYNC_TABLES.iter().any(|(t, _, _)| *t == table)) {
            wake();
        }
    }));
    if let Err(e) = hooked {
        eprintln!("instant sync is off, changes go out on a timer: {e}");
    }
}

/// Hold a request open on the server that returns as soon as anyone changes
/// something, then sync right away. Falls back to polling on older servers.
/// Presence list mapped to local board/card ids for the UI.
fn local_presence(app: &AppHandle, list: &Value) -> Value {
    let db = app.state::<Db>();
    let Ok(conn) = db.conn() else { return json!([]) };
    let me = meta(&conn, "userUid").unwrap_or_default();
    let id = |t: &str, uid: &Value| -> Option<i64> {
        uid.as_str().and_then(|u| conn.query_row(&format!("SELECT id FROM {t} WHERE uid = ?1"), [u], |r| r.get(0)).ok())
    };
    Value::Array(
        list.as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["uid"].as_str() != Some(me.as_str()))
            .map(|p| {
                let member: Option<i64> = member_id(&conn, &p["uid"]).ok().flatten();
                json!({ "uid": p["uid"], "name": p["name"], "memberId": member, "boardId": id("boards", &p["boardUid"]),
                    "cardId": id("cards", &p["cardUid"]), "typing": p["typing"] })
            })
            .collect(),
    )
}

fn watch_changes(app: AppHandle, cid: i64) {
    let mut last: Option<(String, u64)> = None;
    let mut pver: u64 = 0;
    let live = |on: bool| {
        if let Ok(mut l) = LIVE_SET.lock() {
            if on {
                l.insert(cid);
            } else {
                l.remove(&cid);
            }
        }
    };
    loop {
        let (sess, member) = match app.state::<Db>().conn() {
            Ok(c) => (session(&c), communities(&c).contains(&cid)),
            Err(_) => (None, true),
        };
        if !member {
            // Left this community: stop watching it.
            live(false);
            emit_presence(&app, cid, None);
            return;
        }
        let Some(sess) = sess else {
            live(false);
            last = None;
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let since = match &last {
            Some((u, v)) if *u == sess.url => *v,
            _ => 0,
        };
        match http_t("GET", &format!("{}/api/v1/wait?since={since}&p={pver}", sess.url), Some(&sess.token), None, 35) {
            Ok(v) => {
                let ver = v["version"].as_u64().unwrap_or(0);
                if since != 0 && ver != since {
                    wake();
                }
                // Older servers don't send presence.
                if let Some(pv) = v["presenceVersion"].as_u64() {
                    if pv != pver {
                        pver = pv;
                        emit_presence(&app, cid, Some(local_presence(&app, &v["presence"])));
                    }
                }
                live(true);
                last = Some((sess.url, ver));
                // Older servers report version 0 for a community with nothing
                // shared yet and answer at once; don't spin on them.
                if ver == 0 {
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
            Err(e) => {
                live(false);
                last = None;
                pver = 0;
                let old_server = e.to_string().contains("Not found");
                std::thread::sleep(Duration::from_secs(if old_server { 60 } else { 3 }));
            }
        }
    }
}

pub fn wake() {
    if let Some(tx) = WAKE.get() {
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(());
        }
    }
}

/// Split an invite link like `https://host:7420/join/<code>` into (base url, code).
enum Invite {
    /// A server reachable at an http(s) address.
    Http { url: String, code: String },
    /// A community hosted from someone's app, reached peer-to-peer by its id.
    Peer { id: String, code: String },
}

/// Accepts `tallystone://<community-id>/join/<code>` (public, peer-to-peer) or
/// `https://host/join/<code>` (self-hosted server).
fn parse_invite(link: &str) -> AppResult<Invite> {
    let link = link.trim();
    let (base, code) = link
        .rsplit_once("/join/")
        .ok_or_else(|| bad("Paste the full invite link you were sent"))?;
    let code = code.trim_matches('/').to_string();
    if code.is_empty() {
        return Err(bad("The invite link has no code"));
    }
    if let Some(id) = base.strip_prefix("tallystone://") {
        let id = id.trim_matches('/').to_string();
        if id.len() != 64 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad("The invite link has an invalid community id"));
        }
        return Ok(Invite::Peer { id, code });
    }
    let base = base.trim_end_matches('/');
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err(bad("Invite links start with tallystone://, http:// or https://"));
    }
    require_secure(base)?;
    Ok(Invite::Http { url: base.to_string(), code })
}

/// Whether a host name or address is this computer or the local network.
fn is_local_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return v4.is_loopback() || v4.is_private() || v4.is_link_local();
            }
            let first = ip.segments()[0];
            ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
        Err(_) => host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local"),
    }
}

/// Plain http:// sends the sign-in token unencrypted, so it's only allowed on this
/// computer or the local network.
fn require_secure(url: &str) -> AppResult<()> {
    if !url.to_ascii_lowercase().starts_with("http://") {
        return Ok(());
    }
    let host = tauri::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).ok_or_else(|| bad("That address isn't valid"))?;
    if is_local_host(&host) {
        return Ok(());
    }
    Err(bad(
        "http:// addresses are only allowed on your own network, because they aren't encrypted. \
         Use the server's https:// address, or ask for a tallystone:// invite link.",
    ))
}

/// Open the peer tunnel and point the sync client at it.
async fn open_peer(db: &Db, cid: i64, id: &str) -> AppResult<String> {
    let preferred = {
        let conn = db.conn()?;
        let _c = InCommunity::new(cid);
        meta(&conn, "peerPort").and_then(|p| p.parse().ok())
    };
    let port = crate::tunnel::client_start(id, preferred).await.map_err(bad)?;
    let url = format!("http://127.0.0.1:{port}");
    let conn = db.conn()?;
    let _c = InCommunity::new(cid);
    set_meta(&conn, "peerPort", &port.to_string())?;
    if meta(&conn, "token").is_some() {
        set_meta(&conn, "url", &url)?;
    }
    Ok(url)
}

// ---------------------------------------------------------------------------
// Push: serialize dirty rows

struct Dirty {
    kind: &'static str,
    id: i64,
    seq: i64,
    at: i64,
}

/// Remember who is waiting for approval (admins only) and put a notification in
/// the inbox for each new request. Returns true when the list changed.
fn note_pending(conn: &Connection, cid: i64, list: &Value) -> AppResult<bool> {
    let now: Vec<(String, String)> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| Some((u["uid"].as_str()?.to_string(), u["name"].as_str().unwrap_or("Someone").to_string())))
        .collect();
    let old: Vec<String> = meta(conn, "pendingJoins").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    let uids: Vec<String> = now.iter().map(|(u, _)| u.clone()).collect();
    if uids == old {
        return Ok(false);
    }
    let community = meta(conn, "communityName").unwrap_or_else(|| "the community".into());
    for (uid, name) in now.iter().filter(|(u, _)| !old.contains(u)) {
        db::notify(
            conn,
            "join_request",
            &format!("{name} wants to join {community}"),
            "Approve or decline in Settings → Community → Members.",
            None,
            None,
            db::current_member(conn),
            Some(format!("join:{cid}:{uid}")),
        )?;
    }
    set_meta(conn, "pendingJoins", &json!(uids).to_string())?;
    Ok(true)
}

/// How many join requests are waiting in the current community.
fn pending_count(conn: &Connection) -> i64 {
    meta(conn, "pendingJoins").and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok()).map_or(0, |v| v.len() as i64)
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

/// Global id of a local member as the current community knows them. You have a
/// different id in each community; community 1 uses the one stored on your member row.
fn member_uid(conn: &Connection, id: Option<i64>) -> AppResult<Value> {
    if cur_cid(conn) != 1 && id.is_some() && id == db::current_member(conn) {
        return Ok(meta(conn, "userUid").map(Value::String).unwrap_or(Value::Null));
    }
    uid_of(conn, "members", id)
}

fn member_id(conn: &Connection, uid: &Value) -> AppResult<Option<i64>> {
    if cur_cid(conn) != 1 && uid.as_str().is_some() && uid.as_str() == meta(conn, "userUid").as_deref() {
        return Ok(db::current_member(conn));
    }
    id_by_uid(conn, "members", uid)
}

#[allow(dead_code)]
fn uids(conn: &Connection, sql: &str, id: i64) -> AppResult<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    let v = st.query_map([id], |r| r.get::<_, Option<String>>(0))?.filter_map(|r| r.ok().flatten()).collect();
    Ok(v)
}

fn payload(conn: &Connection, kind: &str, id: i64) -> AppResult<Value> {
    Ok(match kind {
        "board" => conn.query_row(
            "SELECT name, description, background, archived, default_view, list_width, wallpaper, label_style, card_aging FROM boards WHERE id = ?1",
            [id],
            |r| {
                Ok(json!({ "name": r.get::<_, String>(0)?, "description": r.get::<_, String>(1)?, "background": r.get::<_, String>(2)?,
                    "archived": r.get::<_, bool>(3)?, "defaultView": r.get::<_, String>(4)?, "listWidth": r.get::<_, i64>(5)?,
                    "wallpaper": r.get::<_, String>(6)?, "labelStyle": r.get::<_, String>(7)?, "cardAging": r.get::<_, bool>(8)? }))
            },
        )
        .and_then(|mut v| {
            if let Some((wuid, wname, wcolor)) = board_workspace_out(conn, id)? {
                v["workspaceUid"] = json!(wuid);
                v["workspaceName"] = json!(wname);
                v["workspaceColor"] = json!(wcolor);
            }
            Ok(v)
        })?,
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
                 position, estimate, recurrence, created_at, cover, is_template FROM cards WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        json!({ "title": r.get::<_, String>(2)?, "description": r.get::<_, String>(3)?, "priority": r.get::<_, i64>(4)?,
                            "dueDate": r.get::<_, Option<String>>(5)?, "startDate": r.get::<_, Option<String>>(6)?,
                            "completed": r.get::<_, bool>(7)?, "completedAt": r.get::<_, Option<i64>>(8)?, "archived": r.get::<_, bool>(9)?,
                            "position": r.get::<_, i64>(10)?, "estimate": r.get::<_, i64>(11)?, "recurrence": r.get::<_, String>(12)?,
                            "createdAt": r.get::<_, i64>(13)?, "isTemplate": r.get::<_, bool>(15)? }),
                    ))
                },
            )?;
            v["cover"] = json!(cover_out(conn, &conn.query_row("SELECT cover FROM cards WHERE id = ?1", [id], |r| r.get::<_, String>(0))?)?);
            v["listUid"] = uid_of(conn, "lists", Some(list_id))?;
            v["milestoneUid"] = uid_of(conn, "milestones", milestone_id)?;
            v["labelUids"] = json!(uids(conn, "SELECT l.uid FROM card_labels cl JOIN labels l ON l.id = cl.label_id WHERE cl.card_id = ?1", id)?);
            v["memberUids"] = json!(db::ids(conn, "SELECT member_id FROM card_members WHERE card_id = ?1", [id])?
                .into_iter()
                .filter_map(|m| member_uid(conn, Some(m)).ok().and_then(|v| v.as_str().map(String::from)))
                .collect::<Vec<_>>());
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
            v["authorUid"] = member_uid(conn, member_id)?;
            let parent: Option<i64> = conn.query_row("SELECT parent_id FROM comments WHERE id = ?1", [id], |r| r.get(0))?;
            v["parentUid"] = uid_of(conn, "comments", parent)?;
            v
        }
        "attachment" => {
            let (card_id, name, size, mime, blob, created): (i64, String, i64, String, String, i64) = conn.query_row(
                "SELECT card_id, name, size, mime, blob, created_at FROM attachments WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )?;
            json!({ "cardUid": uid_of(conn, "cards", Some(card_id))?, "name": name, "size": size, "mime": mime, "blob": blob, "createdAt": created })
        }
        "time_entry" => {
            let (card_id, member_id, started, ended, note): (i64, Option<i64>, i64, Option<i64>, String) = conn.query_row(
                "SELECT card_id, member_id, started_at, ended_at, note FROM time_entries WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            json!({ "cardUid": uid_of(conn, "cards", Some(card_id))?, "memberUid": member_uid(conn, member_id)?,
                "startedAt": started, "endedAt": ended, "note": note })
        }
        "reaction" => {
            let (comment_id, member_id, emoji): (i64, Option<i64>, String) =
                conn.query_row("SELECT comment_id, member_id, emoji FROM comment_reactions WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            json!({ "commentUid": uid_of(conn, "comments", Some(comment_id))?, "memberUid": member_uid(conn, member_id)?, "emoji": emoji })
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
        "attachment" => "FROM attachments x JOIN cards c ON c.id = x.card_id JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1 AND x.blob != ''",
        // Running timers stay on this computer until they're stopped.
        "time_entry" => "FROM time_entries x JOIN cards c ON c.id = x.card_id JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1 AND x.ended_at IS NOT NULL",
        "reaction" => "FROM comment_reactions x JOIN comments m ON m.id = x.comment_id JOIN cards c ON c.id = m.card_id JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1",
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
    /// More is waiting than fits in one request.
    more: bool,
}

/// Most data sent in one request. The server refuses bodies over 8 MB, and slow
/// connections need to finish within the request timeout.
const PUSH_BYTES: usize = 1536 * 1024;
/// Largest single item; the server accepts 256 KB of data per item.
const MAX_ITEM_BYTES: usize = 1024 * 1024;
/// How long to wait before offering a refused change again.
const HOLD: Duration = Duration::from_secs(600);

/// A change the server refused. It stays unsynced and is offered again later,
/// or at once when the item is edited or the board's access changes.
struct Hold {
    seq: i64,
    at: i64,
    until: Instant,
    reason: String,
}

type HoldKey = (i64, String, String);
static HOLDS: Mutex<BTreeMap<HoldKey, Hold>> = Mutex::new(BTreeMap::new());
/// Key of the note that a delete was refused (the item itself comes back).
const REFUSED_DELETE: &str = "refused delete";

fn holds() -> std::sync::MutexGuard<'static, BTreeMap<HoldKey, Hold>> {
    HOLDS.lock().unwrap_or_else(|e| e.into_inner())
}

fn hold(cid: i64, kind: &str, uid: &str, seq: i64, at: i64, reason: &str) {
    holds().insert((cid, kind.into(), uid.into()), Hold { seq, at, until: Instant::now() + HOLD, reason: reason.into() });
}

/// Why changes are being held back in this community, if any are.
fn hold_reason(cid: i64) -> Option<String> {
    holds().iter().find(|((c, _, _), _)| *c == cid).map(|(_, h)| h.reason.clone())
}

/// Changes waiting to go out, up to one request's worth.
fn collect(conn: &Connection) -> AppResult<Outgoing> {
    let mut out = Outgoing { changes: vec![], dirty: HashMap::new(), cursors: Map::new(), more: false };
    let mut st = conn.prepare("SELECT s.board_id, b.uid, s.cursor FROM sync_boards s JOIN boards b ON b.id = s.board_id WHERE s.community = ?1")?;
    let cid = cur_cid(conn);
    let boards: Vec<(i64, String, i64)> = st.query_map([cid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    for (_, board_uid, cursor) in &boards {
        out.cursors.insert(board_uid.clone(), json!(cursor));
    }
    let mut size = 0;
    let mut held: HashSet<(String, String)> = HashSet::new();
    'rows: for (board_id, board_uid, _) in &boards {
        for kind in KIND_ORDER {
            let mut st = conn.prepare(&format!("SELECT x.id, x.uid, x.sync_dirty, x.sync_at {} AND x.sync_dirty > 0", board_from(kind)))?;
            let rows: Vec<(i64, Option<String>, i64, i64)> =
                st.query_map([board_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
            for (id, uid, seq, at) in rows {
                let Some(uid) = uid else { continue };
                let waiting = holds()
                    .get(&(cid, kind.to_string(), uid.clone()))
                    .is_some_and(|h| h.seq == seq && h.at == at && Instant::now() < h.until);
                if waiting {
                    held.insert((kind.to_string(), uid));
                    continue;
                }
                let change = json!({ "kind": kind, "uid": uid, "boardUid": board_uid, "data": payload(conn, kind, id)?, "updatedAt": at.max(1) });
                let len = change.to_string().len();
                if len > MAX_ITEM_BYTES {
                    hold(cid, kind, &uid, seq, at, "Item is too large");
                    held.insert((kind.to_string(), uid));
                    continue;
                }
                if size + len > PUSH_BYTES {
                    out.more = true;
                    break 'rows;
                }
                size += len;
                // Sent again: still listed as refused until the server answers.
                held.insert((kind.to_string(), uid.clone()));
                out.changes.push(change);
                out.dirty.insert((kind.to_string(), uid), Dirty { kind, id, seq, at });
            }
        }
    }
    if !out.more {
        // Forget refused changes that are gone (deleted, replaced or no longer shared).
        holds().retain(|(c, kind, uid), h| {
            *c != cid || if kind == REFUSED_DELETE { Instant::now() < h.until } else { held.contains(&(kind.clone(), uid.clone())) }
        });
    }
    // Deletes have no board, so send each one to every community until all have it.
    let mut st = conn.prepare("SELECT kind, uid, deleted_at FROM sync_tombstones WHERE instr(sent_to, ',' || ?1 || ',') = 0")?;
    let mut deletes: Vec<(String, String, i64)> = st.query_map([cid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    // Cards before their comments: the server lets other people's comments go with the card.
    deletes.sort_by_key(|(kind, _, _)| KIND_ORDER.iter().position(|k| k == kind));
    for (kind, uid, at) in deletes {
        let change = json!({ "kind": kind, "uid": uid, "boardUid": "", "data": {}, "updatedAt": at, "deleted": true });
        size += change.to_string().len();
        if size > PUSH_BYTES && !out.changes.is_empty() {
            out.more = true;
            break;
        }
        out.changes.push(change);
    }
    Ok(out)
}

/// Record the server's answer to each change. Refused edits stay unsynced and are
/// held back for a while. Returns true when a delete was refused: the item is
/// still on the server, so the boards need to be pulled again to bring it back.
fn apply_results(conn: &Connection, out: &Outgoing, results: &Value) -> AppResult<bool> {
    let cid = cur_cid(conn);
    let mut refused_delete = false;
    // Older servers refuse to delete other people's comments along with their card.
    // Nobody sees those any more, so there is nothing to warn about or bring back.
    let card_deleted = results.as_array().into_iter().flatten().any(|r| {
        s(r, "kind") == "card" && b(r, "ok") && !out.dirty.contains_key(&("card".to_string(), s(r, "uid")))
    });
    for r in results.as_array().into_iter().flatten() {
        let key = (s(r, "kind"), s(r, "uid"));
        // "stale": the server has a newer version and sends it back, which replaces ours.
        let refused = (!b(r, "ok") && r["error"].as_str() != Some("stale")).then(|| r["error"].as_str().unwrap_or("Unknown reason"));
        if let Some(d) = out.dirty.get(&key) {
            if let Some(reason) = refused {
                hold(cid, &key.0, &key.1, d.seq, d.at, reason);
                continue;
            }
            holds().remove(&(cid, key.0, key.1));
            let t = table(d.kind).unwrap();
            conn.execute(&format!("UPDATE {t} SET sync_dirty = 0, synced = 1 WHERE id = ?1 AND sync_dirty = ?2"), params![d.id, d.seq])?;
        } else {
            let went_with_card = card_deleted && (key.0 == "comment" || key.0 == "reaction");
            if let Some(reason) = refused.filter(|_| !went_with_card) {
                hold(cid, REFUSED_DELETE, "", 0, 0, reason);
                refused_delete = true;
            }
            conn.execute(
                "UPDATE sync_tombstones SET sent_to = sent_to || ',' || ?3 || ',' WHERE kind = ?1 AND uid = ?2",
                params![key.0, key.1, cid],
            )?;
        }
    }
    Ok(refused_delete)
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

/// `FROM ... WHERE` selecting every local row of a kind on a board (aliased `x`),
/// including ones that aren't sent (running timers, files not uploaded yet).
fn board_scope(kind: &str) -> &'static str {
    match kind {
        "attachment" => "FROM attachments x JOIN cards c ON c.id = x.card_id JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1",
        "time_entry" => "FROM time_entries x JOIN cards c ON c.id = x.card_id JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1",
        k => board_from(k),
    }
}

/// Local id of the item with this uid, only if it's on the given board. Lookups
/// never reach outside the board a change was sent for, so a community can't
/// touch boards it doesn't share.
fn in_board(conn: &Connection, kind: &str, board_id: i64, uid: &Value) -> AppResult<Option<i64>> {
    let Some(uid) = uid.as_str().filter(|s| !s.is_empty()) else { return Ok(None) };
    Ok(conn
        .query_row(&format!("SELECT x.id {} AND x.uid = ?2", board_scope(kind)), params![board_id, uid], |r| r.get(0))
        .optional()?)
}

/// Whether a local row of this kind is on the given board.
fn row_in_board(conn: &Connection, kind: &str, id: i64, board_id: i64) -> AppResult<bool> {
    Ok(conn
        .query_row(&format!("SELECT 1 {} AND x.id = ?2", board_scope(kind)), params![board_id, id], |_| Ok(()))
        .optional()?
        .is_some())
}

fn linked_board(conn: &Connection, board_uid: &str) -> AppResult<Option<i64>> {
    Ok(conn
        .query_row("SELECT b.id FROM boards b JOIN sync_boards s ON s.board_id = b.id WHERE b.uid = ?1 AND s.community = ?2", params![board_uid, cur_cid(conn)], |r| r.get(0))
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
    // Only boards linked to the community this change came from.
    let board_id = linked_board(conn, board_uid)?;

    if e["deleted"].as_bool().unwrap_or(false) {
        // Deletes only reach items on that board: never a board shared elsewhere,
        // one that was unlinked, or a private one.
        let (Some((id, _)), Some(board_id)) = (existing, board_id) else { return Ok(Applied::Done(None)) };
        if !row_in_board(conn, kind, id, board_id)? {
            return Ok(Applied::Done(None));
        }
        if kind == "board" {
            forget_board(conn, id)?;
            unlinked.push(id);
            return Ok(Applied::Done(Some(id)));
        }
        conn.execute(&format!("DELETE FROM {t} WHERE id = ?1"), [id])?;
        return Ok(Applied::Done(Some(board_id)));
    }
    if let Some((_, local_at)) = existing {
        if local_at >= at {
            return Ok(Applied::Done(None)); // our copy is the same or newer
        }
    }
    let Some(board_id) = board_id else { return Ok(Applied::MissingParent) };
    // An item we have on another board (or not shared) is left alone.
    if let Some((id, _)) = existing {
        if !row_in_board(conn, kind, id, board_id)? {
            return Ok(Applied::Done(None));
        }
    }
    let t0 = now();

    let id: i64 = match kind {
        "board" => {
            conn.execute(
                "UPDATE boards SET name = ?1, description = ?2, background = ?3, archived = ?4, default_view = ?5, list_width = ?6 WHERE id = ?7",
                params![s(d, "name"), s(d, "description"), s(d, "background"), b(d, "archived"),
                    os(d, "defaultView").unwrap_or_else(|| "kanban".into()), d["listWidth"].as_i64().unwrap_or(272), board_id],
            )?;
            // Fields added in 0.2; older apps don't send them, so only apply what's present.
            if let Some(w) = d["wallpaper"].as_str() {
                conn.execute("UPDATE boards SET wallpaper = ?1 WHERE id = ?2", params![w, board_id])?;
            }
            if let Some(v) = d["labelStyle"].as_str() {
                conn.execute("UPDATE boards SET label_style = ?1 WHERE id = ?2", params![v, board_id])?;
            }
            if let Some(v) = d["cardAging"].as_bool() {
                conn.execute("UPDATE boards SET card_aging = ?1 WHERE id = ?2", params![v, board_id])?;
            }
            place_board(conn, board_id, d)?;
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
            let Some(list_id) = in_board(conn, "list", board_id, &d["listUid"])? else { return Ok(Applied::MissingParent) };
            let milestone = in_board(conn, "milestone", board_id, &d["milestoneUid"])?;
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
            if let Some(v) = d["isTemplate"].as_bool() {
                conn.execute("UPDATE cards SET is_template = ?1 WHERE id = ?2", params![v, id])?;
            }
            if let Some(c) = d["cover"].as_str() {
                if let Some(local) = cover_in(conn, c, board_id)? {
                    conn.execute("UPDATE cards SET cover = ?1 WHERE id = ?2", params![local, id])?;
                }
            }
            conn.execute("DELETE FROM card_labels WHERE card_id = ?1", [id])?;
            for l in d["labelUids"].as_array().into_iter().flatten() {
                if let Some(lid) = in_board(conn, "label", board_id, l)? {
                    conn.execute("INSERT OR IGNORE INTO card_labels (card_id, label_id) VALUES (?1, ?2)", [id, lid])?;
                }
            }
            let me = db::current_member(conn);
            let was_mine = match me {
                Some(m) => conn.query_row("SELECT COUNT(*) > 0 FROM card_members WHERE card_id = ?1 AND member_id = ?2", [id, m], |r| r.get::<_, bool>(0))?,
                None => false,
            };
            // Keep local-only assignees (profiles without a community account).
            conn.execute("DELETE FROM card_members WHERE card_id = ?1 AND member_id IN (SELECT id FROM members WHERE uid IS NOT NULL)", [id])?;
            for m in d["memberUids"].as_array().into_iter().flatten() {
                if let Some(mid) = member_id(conn, m)? {
                    conn.execute("INSERT OR IGNORE INTO card_members (card_id, member_id) VALUES (?1, ?2)", [id, mid])?;
                }
            }
            // Someone else assigned you: tell you, even if it happened while the app was closed.
            let by_me = e["updatedBy"].as_str().is_some_and(|u| Some(u) == meta(conn, "userUid").as_deref());
            if let Some(m) = me.filter(|_| !was_mine && !by_me && !b(d, "archived") && !b(d, "completed")) {
                let now_mine: bool = conn.query_row("SELECT COUNT(*) > 0 FROM card_members WHERE card_id = ?1 AND member_id = ?2", [id, m], |r| r.get(0))?;
                let board_id: i64 = conn.query_row("SELECT board_id FROM lists WHERE id = ?1", [list_id], |r| r.get(0))?;
                // Only assignments made after this computer started syncing the board, so a
                // board's first download (even a long one) doesn't flood the inbox.
                let seen_before: bool = conn
                    .query_row(
                        "SELECT cursor > 0 AND ?3 > linked_at FROM sync_boards WHERE board_id = ?1 AND community = ?2",
                        params![board_id, cur_cid(conn), at],
                        |r| r.get(0),
                    )
                    .optional()?
                    .unwrap_or(false);
                if now_mine && seen_before {
                    let by = id_by_uid(conn, "members", &e["updatedBy"])?
                        .and_then(|mid| conn.query_row("SELECT name FROM members WHERE id = ?1", [mid], |r| r.get::<_, String>(0)).ok())
                        .map(|n| format!("By {n}"))
                        .unwrap_or_default();
                    db::notify(conn, "assigned", &format!("Assigned to \"{}\"", s(d, "title")), &by, Some(board_id), Some(id), Some(m), None)?;
                }
            }
            conn.execute("DELETE FROM card_dependencies WHERE card_id = ?1", [id])?;
            for dep in d["dependsOn"].as_array().into_iter().flatten() {
                if let Some(did) = in_board(conn, "card", board_id, dep)? {
                    if did != id {
                        conn.execute("INSERT OR IGNORE INTO card_dependencies (card_id, depends_on_id) VALUES (?1, ?2)", [id, did])?;
                    }
                }
            }
            conn.execute("DELETE FROM card_field_values WHERE card_id = ?1", [id])?;
            if let Some(fields) = d["fields"].as_object() {
                for (fuid, val) in fields {
                    if let Some(fid) = in_board(conn, "field", board_id, &json!(fuid))? {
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
            let Some(card_id) = in_board(conn, "card", board_id, &d["cardUid"])? else { return Ok(Applied::MissingParent) };
            let parent = in_board(conn, "checklist", board_id, &d["parentUid"])?;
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
            let Some(card_id) = in_board(conn, "card", board_id, &d["cardUid"])? else { return Ok(Applied::MissingParent) };
            let author = member_id(conn, &d["authorUid"])?;
            match existing {
                Some((id, _)) => {
                    conn.execute("UPDATE comments SET body = ?1, updated_at = ?2 WHERE id = ?3", params![s(d, "body"), t0, id])?;
                    id
                }
                None => {
                    let created = d["createdAt"].as_i64().unwrap_or(t0);
                    let parent = in_board(conn, "comment", board_id, &d["parentUid"])?;
                    if parent.is_none() && d["parentUid"].as_str().is_some_and(|p| !p.is_empty()) {
                        return Ok(Applied::MissingParent);
                    }
                    conn.execute(
                        "INSERT INTO comments (card_id, member_id, body, created_at, updated_at, uid, parent_id) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
                        params![card_id, author, s(d, "body"), created, uid, parent],
                    )?;
                    conn.last_insert_rowid()
                }
            }
        }
        "attachment" => {
            let Some(card_id) = in_board(conn, "card", board_id, &d["cardUid"])? else { return Ok(Applied::MissingParent) };
            let blob = s(d, "blob");
            if !crate::blobs::valid_hash(&blob) {
                return Ok(Applied::Done(None));
            }
            let id = match existing {
                Some((id, _)) => {
                    conn.execute("UPDATE attachments SET name = ?1 WHERE id = ?2", params![s(d, "name"), id])?;
                    id
                }
                None => {
                    // The file itself is downloaded after the sync (path stays empty until then).
                    conn.execute(
                        "INSERT INTO attachments (card_id, name, path, size, created_at, blob, mime, uid) VALUES (?1, ?2, '', ?3, ?4, ?5, ?6, ?7)",
                        params![card_id, s(d, "name"), i(d, "size"), d["createdAt"].as_i64().unwrap_or(t0), blob, s(d, "mime"), uid],
                    )?;
                    conn.last_insert_rowid()
                }
            };
            // A card may have named this image as its cover before it arrived.
            conn.execute(
                "UPDATE cards SET cover = ?1 WHERE cover = ?2 AND list_id IN (SELECT id FROM lists WHERE board_id = ?3)",
                params![format!("image:{id}"), format!("image-uid:{uid}"), board_id],
            )?;
            id
        }
        "time_entry" => {
            let Some(card_id) = in_board(conn, "card", board_id, &d["cardUid"])? else { return Ok(Applied::MissingParent) };
            let member = member_id(conn, &d["memberUid"])?;
            let started = d["startedAt"].as_i64().unwrap_or(t0);
            let Some(ended) = d["endedAt"].as_i64() else { return Ok(Applied::Done(None)) };
            match existing {
                Some((id, _)) => {
                    conn.execute(
                        "UPDATE time_entries SET started_at = ?1, ended_at = ?2, note = ?3 WHERE id = ?4",
                        params![started, ended, s(d, "note"), id],
                    )?;
                    id
                }
                None => {
                    conn.execute(
                        "INSERT INTO time_entries (card_id, member_id, started_at, ended_at, note, uid) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![card_id, member, started, ended, s(d, "note"), uid],
                    )?;
                    conn.last_insert_rowid()
                }
            }
        }
        "reaction" => {
            let Some(comment_id) = in_board(conn, "comment", board_id, &d["commentUid"])? else { return Ok(Applied::MissingParent) };
            let member = member_id(conn, &d["memberUid"])?;
            match existing {
                Some((id, _)) => id,
                None => {
                    conn.execute(
                        "INSERT OR IGNORE INTO comment_reactions (comment_id, member_id, emoji, created_at, uid) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![comment_id, member, s(d, "emoji"), t0, uid],
                    )?;
                    match local(conn, "reaction", uid)? {
                        Some((id, _)) => id,
                        None => return Ok(Applied::Done(None)), // duplicate of one we already have
                    }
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
    let me_uid_here = me["uid"].as_str().map(String::from).or_else(|| meta(conn, "userUid"));
    if let Some(me_uid) = me["uid"].as_str() {
        if let (Some(cur), true) = (db::current_member(conn), cur_cid(conn) == 1) {
            let taken: Option<i64> = conn.query_row("SELECT id FROM members WHERE uid = ?1", [me_uid], |r| r.get(0)).optional()?;
            if taken.is_none() || taken == Some(cur) {
                conn.execute("UPDATE members SET uid = ?1 WHERE id = ?2", params![me_uid, cur])?;
            }
        }
        set_meta(conn, "role", me["role"].as_str().unwrap_or("member"))?;
        set_meta(conn, "userName", me["name"].as_str().unwrap_or(""))?;
    }
    let mut workspaces = conn.prepare("SELECT DISTINCT b.workspace_id FROM sync_boards s JOIN boards b ON b.id = s.board_id WHERE s.community = ?1")?;
    let ws: Vec<i64> = workspaces.query_map([cur_cid(conn)], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for m in members.as_array().into_iter().flatten() {
        let Some(uid) = m["uid"].as_str() else { continue };
        if cur_cid(conn) != 1 && Some(uid) == me_uid_here.as_deref() {
            continue;
        }
        let name = m["name"].as_str().unwrap_or("Member");
        let color = m["color"].as_str().unwrap_or("slate");
        let id: i64 = match conn.query_row("SELECT id FROM members WHERE uid = ?1", [uid], |r| r.get(0)).optional()? {
            Some(id) => {
                if Some(id) != db::current_member(conn) {
                    conn.execute(
                        "UPDATE members SET name = ?1, color = ?2, bio = ?3 WHERE id = ?4",
                        params![name, color, m["bio"].as_str().unwrap_or(""), id],
                    )?;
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
            // Follow later role changes too, but never touch owners and admins of your own workspaces.
            conn.execute(
                "INSERT INTO workspace_members (workspace_id, member_id, role) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(workspace_id, member_id) DO UPDATE SET role = excluded.role WHERE role IN ('member', 'viewer') AND role != excluded.role",
                params![w, id, role],
            )?;
        }
    }
    Ok(())
}

/// Everything that decides what the screen lets people do. When a sync changes it,
/// the UI has to hear about it even if no card changed.
fn permissions(conn: &Connection) -> AppResult<(Option<String>, Vec<i64>, String)> {
    let mut read_only = read_only_boards(conn)?;
    read_only.sort_unstable();
    let roles = conn.query_row(
        "SELECT COALESCE(group_concat(workspace_id || ':' || member_id || ':' || role), '') FROM (SELECT * FROM workspace_members ORDER BY workspace_id, member_id)",
        [],
        |r| r.get(0),
    )?;
    Ok((meta(conn, "role"), read_only, roles))
}

/// Stop syncing a board but keep the local copy.
/// Workspace that holds boards added from the community (created on first use).
fn community_workspace(conn: &Connection) -> AppResult<i64> {
    if let Some(id) = meta(conn, "communityWorkspace").and_then(|v| v.parse::<i64>().ok()) {
        let exists: bool = conn.query_row("SELECT COUNT(*) > 0 FROM workspaces WHERE id = ?1", [id], |r| r.get(0))?;
        if exists {
            return Ok(id);
        }
    }
    let name = meta(conn, "communityName").unwrap_or_else(|| "Community".into());
    let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM workspaces", [], |r| r.get(0))?;
    conn.execute("INSERT INTO workspaces (name, position, created_at) VALUES (?1, ?2, ?3)", params![name, pos, now()])?;
    let id = conn.last_insert_rowid();
    if let Some(me) = db::current_member(conn) {
        conn.execute("INSERT OR IGNORE INTO workspace_members (workspace_id, member_id, role) VALUES (?1, ?2, 'owner')", params![id, me])?;
    }
    set_meta(conn, "communityWorkspace", &id.to_string())?;
    Ok(id)
}

/// The workspace a board is shared under, if this computer shared it (members
/// don't re-send it, so moving a board into one of your own workspaces stays local).
fn board_workspace_out(conn: &Connection, board_id: i64) -> rusqlite::Result<Option<(String, String, String)>> {
    let row: Option<(i64, Option<String>, String, String)> = conn
        .query_row(
            "SELECT w.id, w.uid, w.name, w.color FROM boards b JOIN workspaces w ON w.id = b.workspace_id
             WHERE b.id = ?1 AND w.community IS NULL
               AND EXISTS (SELECT 1 FROM sync_boards sb WHERE sb.board_id = b.id AND sb.origin = 1)",
            [board_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((wid, wuid, name, color)) = row else { return Ok(None) };
    let wuid = match wuid {
        Some(u) => u,
        None => {
            conn.execute("UPDATE workspaces SET uid = lower(hex(randomblob(16))) WHERE id = ?1", [wid])?;
            conn.query_row("SELECT uid FROM workspaces WHERE id = ?1", [wid], |r| r.get(0))?
        }
    };
    Ok(Some((wuid, name, color)))
}

/// Local copy of a workspace someone shared boards from (created on first use).
/// `info` has workspaceUid / workspaceName / workspaceColor. None if it has none.
fn remote_workspace(conn: &Connection, info: &Value) -> AppResult<Option<i64>> {
    let uid = s(info, "workspaceUid");
    if uid.is_empty() {
        return Ok(None);
    }
    let name = os(info, "workspaceName").filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Shared workspace".into());
    let color = os(info, "workspaceColor").filter(|c| !c.is_empty()).unwrap_or_else(|| "slate".into());
    let found: Option<(i64, Option<i64>, String, String)> = conn
        .query_row("SELECT id, community, name, color FROM workspaces WHERE uid = ?1", [&uid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()?;
    if let Some((id, community, old_name, old_color)) = found {
        // Follow renames, but never touch a workspace of your own.
        if community.is_some() && (old_name != name || old_color != color) {
            conn.execute("UPDATE workspaces SET name = ?1, color = ?2 WHERE id = ?3", params![name, color, id])?;
        }
        return Ok(Some(id));
    }
    let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM workspaces", [], |r| r.get(0))?;
    conn.execute(
        "INSERT INTO workspaces (name, position, created_at, color, uid, community) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![name, pos, now(), color, uid, cur_cid(conn)],
    )?;
    let id = conn.last_insert_rowid();
    if let Some(me) = db::current_member(conn) {
        conn.execute("INSERT OR IGNORE INTO workspace_members (workspace_id, member_id, role) VALUES (?1, ?2, 'owner')", params![id, me])?;
    }
    Ok(Some(id))
}

/// Move a board someone else shared into the workspace they keep it in.
/// Only boards sitting in a community workspace move, so your own
/// organizing stays put.
fn place_board(conn: &Connection, board_id: i64, d: &Value) -> AppResult<()> {
    if d["workspaceUid"].as_str().unwrap_or("").is_empty() {
        return Ok(());
    }
    let (origin, current, current_remote): (bool, i64, bool) = conn.query_row(
        "SELECT COALESCE((SELECT origin FROM sync_boards WHERE board_id = b.id), 0), b.workspace_id,
                (w.community IS NOT NULL OR w.id = ?2)
         FROM boards b JOIN workspaces w ON w.id = b.workspace_id WHERE b.id = ?1",
        params![board_id, meta(conn, "communityWorkspace").and_then(|v| v.parse::<i64>().ok()).unwrap_or(-1)],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if origin || !current_remote {
        return Ok(());
    }
    if let Some(ws) = remote_workspace(conn, d)? {
        if ws != current {
            let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM boards WHERE workspace_id = ?1", [ws], |r| r.get(0))?;
            conn.execute("UPDATE boards SET workspace_id = ?1, position = ?2 WHERE id = ?3", params![ws, pos, board_id])?;
            // Drop community workspaces left empty by the move.
            conn.execute(
                "DELETE FROM workspaces WHERE id = ?1 AND community IS NOT NULL AND NOT EXISTS (SELECT 1 FROM boards WHERE workspace_id = ?1)",
                [current],
            )?;
        }
    }
    Ok(())
}

/// Upgrade from 0.2.0: boards shared from this computer weren't marked as
/// such. Anything outside the community's own workspace was shared from here.
fn mark_shared_origins(conn: &Connection) -> AppResult<()> {
    if raw_meta(conn, "originsMarked").is_some() {
        return Ok(());
    }
    for cid in communities(conn) {
        let _c = InCommunity::new(cid);
        let ws = meta(conn, "communityWorkspace").and_then(|v| v.parse::<i64>().ok()).unwrap_or(-1);
        conn.execute(
            "UPDATE sync_boards SET origin = 1 WHERE community = ?1 AND board_id IN (SELECT id FROM boards WHERE workspace_id != ?2)",
            params![cid, ws],
        )?;
    }
    set_raw_meta(conn, "originsMarked", "1")
}

/// Share boards that are in a shared workspace but not synced yet
/// (new boards, or ones moved in). Runs at the start of every round.
fn share_workspace_boards(conn: &Connection) -> AppResult<()> {
    let cid = cur_cid(conn);
    let ids = db::ids(
        conn,
        "SELECT b.id FROM boards b JOIN sync_workspaces sw ON sw.workspace_id = b.workspace_id
         WHERE sw.community = ?1 AND b.archived = 0 AND NOT EXISTS (SELECT 1 FROM sync_boards sb WHERE sb.board_id = b.id)",
        [cid],
    )?;
    if ids.is_empty() || require_editor(conn).is_err() {
        return Ok(());
    }
    for id in ids {
        share_board_impl(conn, id, cid)?;
    }
    Ok(())
}

fn ignored_boards(conn: &Connection) -> Vec<String> {
    meta(conn, "ignoredBoards").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

fn set_ignored(conn: &Connection, uid: &str, ignored: bool) -> AppResult<()> {
    let mut list = ignored_boards(conn);
    list.retain(|u| u != uid);
    if ignored {
        list.push(uid.to_string());
    }
    set_meta(conn, "ignoredBoards", &serde_json::to_string(&list).unwrap_or_default())
}

/// Link (creating a local copy if needed) a shared board. Call with triggers suppressed.
fn link_shared_board(conn: &Connection, uid: &str, name: &str, workspace_id: i64) -> AppResult<i64> {
    let existing: Option<i64> = conn.query_row("SELECT id FROM boards WHERE uid = ?1", [uid], |r| r.get(0)).optional()?;
    let board_id = match existing {
        Some(id) => id,
        None => {
            let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM boards WHERE workspace_id = ?1", [workspace_id], |r| r.get(0))?;
            let t = now();
            conn.execute(
                "INSERT INTO boards (workspace_id, name, position, created_at, updated_at, uid, synced, sync_at) VALUES (?1, ?2, ?3, ?4, ?4, ?5, 1, 1)",
                params![workspace_id, name, pos, t, uid],
            )?;
            conn.last_insert_rowid()
        }
    };
    conn.execute("INSERT OR IGNORE INTO sync_boards (board_id, cursor, linked_at, community) VALUES (?1, 0, ?2, ?3)", params![board_id, now(), cur_cid(conn)])?;
    Ok(board_id)
}

/// Add every shared board this app doesn't have yet (except ones the user stopped syncing).
fn auto_add_boards(conn: &Connection, shared: &Value) -> AppResult<Vec<i64>> {
    let Some(list) = shared.as_array() else { return Ok(vec![]) };
    let ignored = ignored_boards(conn);
    let mut added = Vec::new();
    for b in list {
        let (uid, name) = (s(b, "uid"), s(b, "name"));
        if uid.is_empty() || ignored.contains(&uid) {
            continue;
        }
        let linked: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM sync_boards sb JOIN boards x ON x.id = sb.board_id WHERE x.uid = ?1",
            [&uid],
            |r| r.get(0),
        )?;
        if !linked {
            let ws = match remote_workspace(conn, b)? {
                Some(ws) => ws,
                None => community_workspace(conn)?,
            };
            added.push(link_shared_board(conn, &uid, if name.is_empty() { "Shared board" } else { &name }, ws)?);
        }
    }
    Ok(added)
}

/// Card cover as sent to the community: image covers refer to the attachment's
/// global id (local ids differ between computers).
fn cover_out(conn: &Connection, cover: &str) -> AppResult<String> {
    if let Some(uid) = cover.strip_prefix("image-uid:") {
        return Ok(format!("image:{uid}"));
    }
    if let Some(id) = cover.strip_prefix("image:").and_then(|v| v.parse::<i64>().ok()) {
        let uid: Option<String> = conn.query_row("SELECT uid FROM attachments WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten();
        return Ok(uid.map(|u| format!("image:{u}")).unwrap_or_default());
    }
    Ok(cover.to_string())
}

/// Incoming cover mapped to local ids. None = refers to an attachment we don't have yet.
fn cover_in(conn: &Connection, cover: &str, board_id: i64) -> AppResult<Option<String>> {
    if let Some(uid) = cover.strip_prefix("image:") {
        // Only an image on the same board; one elsewhere is treated as not here yet.
        let id = in_board(conn, "attachment", board_id, &json!(uid))?;
        // Not here yet: remember it by global id until the attachment arrives.
        return Ok(Some(id.map(|i| format!("image:{i}")).unwrap_or_else(|| format!("image-uid:{uid}"))));
    }
    Ok(Some(cover.to_string()))
}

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

const REFUSED: &str = "Some changes were not accepted";

fn sync_once(app: &AppHandle) -> AppResult<bool> {
    let db = app.state::<Db>();
    let cid = cur_cid(&*db.conn()?);
    let mut any = false;
    for _ in 0..10 {
        let sess = {
            let conn = db.conn()?;
            let Some(sess) = session(&conn) else { return Ok(false) };
            sess
        };
        if let Err(e) = push_profile(&db, &sess) {
            set_status(cid, |st| st.last_error = Some(format!("Profile not synced: {e}")));
        }
        let out = {
            let conn = db.conn()?;
            let _ = share_workspace_boards(&conn);
            let _ = backfill_blobs(&conn);
            collect(&conn)?
        };
        upload_blobs(app, &db, &sess, &out.changes)?;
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
        let mut pull_again = false;
        let mut status_changed = false;
        let added: Vec<i64>;
        {
            let conn = db.conn()?;
            let tx = conn.unchecked_transaction()?;
            {
                let _g = Applying::new(&tx)?;
                let before = permissions(&tx)?;
                let refused_delete = apply_results(&tx, &out, &res["results"])?;
                // A delete is done once every community has it.
                let all = communities(&tx);
                let mut cond = String::from("1");
                for c in if all.is_empty() { vec![cid] } else { all } {
                    cond.push_str(&format!(" AND instr(sent_to, ',{c},') > 0"));
                }
                tx.execute(&format!("DELETE FROM sync_tombstones WHERE {cond}"), [])?;
                apply_members(&tx, &res["members"], &res["me"])?;
                if note_pending(&tx, cid, &res["pending"])? {
                    status_changed = true;
                }
                let incoming: Vec<Value> = res["changes"].as_array().cloned().unwrap_or_default();
                apply_all(&tx, incoming, &mut touched, &mut unlinked)?;
                if let Some(cur) = res["boards"].as_object() {
                    for (uid, rev) in cur {
                        tx.execute(
                            "UPDATE sync_boards SET cursor = MAX(cursor, ?1) WHERE board_id = (SELECT id FROM boards WHERE uid = ?2) AND community = ?3",
                            params![rev.as_i64().unwrap_or(0), uid, cur_cid(&tx)],
                        )?;
                    }
                }
                if refused_delete {
                    tx.execute("UPDATE sync_boards SET cursor = 0 WHERE community = ?1", [cid])?;
                    pull_again = true;
                }
                if let Some(name) = res["community"]["name"].as_str() {
                    set_meta(&tx, "communityName", name)?;
                }
                // Per-board access: remember which boards are view-only, and stop syncing ones we lost.
                if let Some(acc) = res["access"].as_object() {
                    let mut all: Map<String, Value> = meta(&tx, "boardAccess").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
                    for (k, v) in acc {
                        if all.insert(k.clone(), v.clone()).is_some_and(|old| old != *v) {
                            // What was refused before may be allowed now.
                            holds().retain(|(c, _, _), _| *c != cid);
                        }
                    }
                    set_meta(&tx, "boardAccess", &Value::Object(all).to_string())?;
                }
                for uid in res["revoked"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
                    if let Some(id) = tx.query_row("SELECT id FROM boards WHERE uid = ?1", [uid], |r| r.get::<_, i64>(0)).optional()? {
                        // Keep the local copy; just stop syncing it.
                        forget_board(&tx, id)?;
                        unlinked.push(id);
                    }
                }
                added = auto_add_boards(&tx, &res["shared"])?;
                touched.extend(added.iter().copied());
                status_changed |= permissions(&tx)? != before;
            }
            tx.commit()?;
        }
        // Before any downloads, so a changed role shows at once.
        if status_changed {
            let _ = app.emit("community-status", ());
        }
        let _ = fetch_avatars(&db, &sess, &res["members"]);
        if let Ok(b) = download_blobs(app, &db, &sess) {
            if !b.is_empty() {
                let _ = app.emit("blobs-ready", ());
            }
            touched.extend(b);
        }
        if !touched.is_empty() || !unlinked.is_empty() {
            any = true;
            let _ = app.emit("community-changed", ChangedEvent { board_ids: touched.into_iter().collect(), unlinked });
        }
        let refused = hold_reason(cid);
        set_status(cid, |st| match refused {
            Some(r) => st.last_error = Some(format!("{REFUSED}: {r}")),
            None if st.last_error.as_deref().is_some_and(|e| e.starts_with(REFUSED)) => st.last_error = None,
            None => {}
        });
        // Newly added boards start empty: go round again to pull their contents.
        if !res["more"].as_bool().unwrap_or(false) && added.is_empty() && !out.more && !pull_again {
            return Ok(any);
        }
    }
    // Still not done: let other communities have a turn, then carry on.
    wake();
    Ok(any)
}

pub fn start_loop(app: AppHandle) {
    let (tx, rx) = mpsc::channel::<()>();
    let _ = WAKE.set(Mutex::new(tx));
    {
        let db = app.state::<Db>();
        if let Ok(conn) = db.conn() {
            let _ = conn.execute("UPDATE sync_ctl SET applying = 0 WHERE id = 1", []);
            let _ = mark_shared_origins(&conn);
            // Reopen the tunnel of every community joined by a tallystone:// link.
            for cid in communities(&conn) {
                let peer = {
                    let _c = InCommunity::new(cid);
                    meta(&conn, "peer")
                };
                let Some(peer) = peer else { continue };
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let db = handle.state::<Db>();
                    if let Err(e) = open_peer(&db, cid, &peer).await {
                        set_status(cid, |st| st.last_error = Some(e.to_string()));
                    }
                    wake();
                });
            }
            let _c = InCommunity::new(1);
            if meta(&conn, "hostEnabled").is_some() {
                let port = meta(&conn, "hostPort").and_then(|p| p.parse().ok()).unwrap_or(7420);
                if let Err(e) = host_start_impl(&app, &conn, port, None) {
                    eprintln!("community host failed to start: {e}");
                }
            }
        };
    }
    let crash_app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(15));
        send_crash_report(&crash_app);
    });
    std::thread::spawn(move || loop {
        let list = app.state::<Db>().conn().map(|c| communities(&c)).unwrap_or_default();
        let live = LIVE_SET.lock().map(|l| !list.is_empty() && list.iter().all(|c| l.contains(c))).unwrap_or(false);
        let secs = if live { LIVE_LOOP_SECS } else { LOOP_SECS };
        if rx.recv_timeout(Duration::from_secs(secs)).is_ok() {
            std::thread::sleep(Duration::from_millis(BATCH_MS));
        }
        while rx.try_recv().is_ok() {}
        let list = app.state::<Db>().conn().map(|c| communities(&c)).unwrap_or_default();
        for cid in list {
            // One instant-update watcher per community.
            if WATCHERS.lock().map(|mut w| w.insert(cid)).unwrap_or(false) {
                let watcher = app.clone();
                std::thread::spawn(move || {
                    let _c = InCommunity::new(cid);
                    watch_changes(watcher, cid);
                    if let Ok(mut w) = WATCHERS.lock() {
                        w.remove(&cid);
                    }
                });
            }
            let _c = InCommunity::new(cid);
            let before = get_status(cid).1;
            let result = sync_once(&app);
            set_status(cid, |st| match &result {
                Ok(_) => {
                    st.last_sync = Some(now());
                    if st.last_error.as_deref().is_some_and(|e| !e.starts_with(REFUSED)) {
                        st.last_error = None;
                    }
                }
                Err(e) => st.last_error = Some(e.to_string()),
            });
            if get_status(cid).1 != before {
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
    /// The server gave us a random name because ours was taken.
    renamed: bool,
    /// A profile name we wanted but someone else in the community uses.
    name_taken: Option<String>,
    /// Connected peer-to-peer (public community hosted from someone's app).
    peer: bool,
    /// The server's peer-to-peer id, when connected that way.
    peer_id: Option<String>,
    host: HostStatus,
    /// Every community this app is in.
    communities: Vec<CommunitySummary>,
    /// The community these details describe (picked in Settings → Community).
    active: i64,
    /// Shared boards this member may only view, across all communities.
    read_only_board_ids: Vec<i64>,
    /// Joined, but an admin hasn't approved the request yet.
    pending: bool,
    /// Join requests waiting for you to approve (admins), in this community.
    pending_requests: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    running: bool,
    port: Option<u16>,
    lan_url: Option<String>,
    public_url: Option<String>,
    /// Peer-to-peer id people anywhere can join through.
    public_id: Option<String>,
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
        // Only when the server also listens on the network ("hostLan" setting).
        lan_url: port.filter(|_| HOST_LAN.load(Ordering::SeqCst)).and_then(|p| lan_ip().map(|ip| format!("http://{ip}:{p}"))),
        public_url: meta(conn, "hostPublicUrl"),
        public_id: port.and_then(|_| crate::tunnel::host_id()),
    }
}

fn status_impl(conn: &Connection) -> AppResult<CommunityStatus> {
    let st = get_status(cur_cid(conn));
    Ok(CommunityStatus {
        connected: meta(conn, "token").is_some(),
        revoked: meta(conn, "revoked").is_some(),
        url: meta(conn, "url"),
        community_name: meta(conn, "communityName"),
        user_name: meta(conn, "userName"),
        user_uid: meta(conn, "userUid"),
        role: meta(conn, "role"),
        last_sync: st.0,
        last_error: st.1.clone(),
        linked_board_ids: db::ids(conn, "SELECT board_id FROM sync_boards", [])?,
        communities: community_list(conn)?,
        active: cur_cid(conn),
        renamed: meta(conn, "renamed").is_some(),
        name_taken: meta(conn, "nameTaken"),
        peer: meta(conn, "peer").is_some(),
        peer_id: meta(conn, "peer"),
        host: host_status(conn),
        read_only_board_ids: read_only_boards(conn)?,
        pending: st.1.as_deref().is_some_and(|e| e.contains("approve your request")),
        pending_requests: pending_count(conn),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunitySummary {
    id: i64,
    name: String,
    connected: bool,
    revoked: bool,
    role: Option<String>,
    last_error: Option<String>,
    board_ids: Vec<i64>,
    /// Your workspaces that share every board in them with this community.
    shared_workspace_ids: Vec<i64>,
    /// Join requests waiting for approval (admins only).
    pending_requests: i64,
    /// Joined, but waiting for an admin to approve.
    pending: bool,
}

fn community_list(conn: &Connection) -> AppResult<Vec<CommunitySummary>> {
    let mut out = Vec::new();
    for id in communities(conn) {
        let _c = InCommunity::new(id);
        out.push(CommunitySummary {
            id,
            name: meta(conn, "communityName").unwrap_or_else(|| "Community".into()),
            connected: meta(conn, "token").is_some(),
            revoked: meta(conn, "revoked").is_some(),
            role: meta(conn, "role"),
            last_error: get_status(id).1,
            board_ids: db::ids(conn, "SELECT board_id FROM sync_boards WHERE community = ?1", [id])?,
            shared_workspace_ids: db::ids(conn, "SELECT workspace_id FROM sync_workspaces WHERE community = ?1", [id])?,
            pending_requests: pending_count(conn),
            pending: get_status(id).1.as_deref().is_some_and(|e| e.contains("approve your request")),
        });
    }
    Ok(out)
}

/// Shared boards you can only look at: every board of a community where you're a
/// viewer, plus boards an admin made view-only for you.
fn read_only_boards(conn: &Connection) -> AppResult<Vec<i64>> {
    let mut ids = Vec::new();
    for cid in communities(conn) {
        let _c = InCommunity::new(cid);
        if meta(conn, "role").as_deref() == Some("viewer") {
            ids.extend(db::ids(conn, "SELECT board_id FROM sync_boards WHERE community = ?1", [cid])?);
            continue;
        }
        let access: Map<String, Value> = meta(conn, "boardAccess").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        for (uid, a) in access {
            if a == "view" {
                if let Ok(id) = conn.query_row(
                    "SELECT b.id FROM boards b JOIN sync_boards s ON s.board_id = b.id WHERE b.uid = ?1 AND s.community = ?2",
                    params![uid, cid],
                    |r| r.get::<_, i64>(0),
                ) {
                    ids.push(id);
                }
            }
        }
    }
    Ok(ids)
}

/// Show another community in Settings → Community (and aim management actions at it).
#[tauri::command]
pub fn community_select(db: State<'_, Db>, id: i64) -> AppResult<CommunityStatus> {
    let conn = db.conn()?;
    set_raw_meta(&conn, "activeCommunity", &id.to_string())?;
    status_impl(&conn)
}

/// Make room to join another community; the next connect goes into this new slot.
#[tauri::command]
pub fn community_add(db: State<'_, Db>) -> AppResult<CommunityStatus> {
    let conn = db.conn()?;
    let list = communities(&conn);
    // Reuse an empty slot 1 (e.g. after leaving your first community) so its plain keys stay in use.
    let id = if !list.contains(&1) { 1 } else { list.iter().max().copied().unwrap_or(1).max(raw_meta(&conn, "maxCommunity").and_then(|v| v.parse().ok()).unwrap_or(1)) + 1 };
    set_raw_meta(&conn, "maxCommunity", &id.max(1).to_string())?;
    set_raw_meta(&conn, "activeCommunity", &id.to_string())?;
    status_impl(&conn)
}

#[tauri::command]
pub fn community_status(db: State<'_, Db>) -> AppResult<CommunityStatus> {
    let conn = db.conn()?;
    status_impl(&conn)
}

/// The local profile (current member) as sent to a community.
#[derive(Clone)]
struct MyProfile {
    /// Random id of this app install (lets owners ban someone from rejoining).
    device: String,
    name: String,
    color: String,
    avatar: String,
    bio: String,
}

fn device_id(conn: &Connection) -> String {
    if let Some(d) = meta(conn, "deviceId") {
        return d;
    }
    let d: String = conn.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0)).unwrap_or_default();
    let _ = set_meta(conn, "deviceId", &d);
    d
}

fn my_profile(conn: &Connection) -> MyProfile {
    let device = device_id(conn);
    let mut p = db::current_member(conn)
        .and_then(|id| {
            conn.query_row("SELECT name, color, avatar, bio FROM members WHERE id = ?1", [id], |r| {
                Ok(MyProfile { device: String::new(), name: r.get(0)?, color: r.get(1)?, avatar: r.get(2)?, bio: r.get(3)? })
            })
            .ok()
        })
        .unwrap_or(MyProfile { device: String::new(), name: "Member".into(), color: "sky".into(), avatar: String::new(), bio: String::new() });
    p.device = device;
    p
}

fn join_request(url: &str, code: &str, name: &str, p: &MyProfile, secs: u64) -> AppResult<Value> {
    let body = json!({ "invite": code, "name": name, "color": p.color, "avatar": p.avatar, "bio": p.bio, "device": p.device });
    http_t("POST", &format!("{url}/api/v1/join"), None, Some(body), secs)
        .map_err(|e| bad(e.to_string().trim_start_matches("UNAUTHORIZED: ").to_string()))
}

/// Push local profile edits (name, color, picture, bio) to the community.
fn push_profile(db: &Db, sess: &Session) -> AppResult<()> {
    let p = {
        let conn = db.conn()?;
        if meta(&conn, "profileDirty").is_none() {
            return Ok(());
        }
        my_profile(&conn)
    };
    let url = format!("{}/api/v1/me", sess.url);
    let full = json!({ "name": p.name, "color": p.color, "avatar": p.avatar, "bio": p.bio });
    let res = match http("PATCH", &url, Some(&sess.token), Some(full)) {
        Err(AppError::Msg(m)) if m.contains("already uses that name") => {
            // Keep the community name; sync everything else.
            let conn = db.conn()?;
            set_meta(&conn, "nameTaken", &p.name)?;
            drop(conn);
            http("PATCH", &url, Some(&sess.token), Some(json!({ "color": p.color, "avatar": p.avatar, "bio": p.bio })))?
        }
        r => {
            let v = r?;
            let conn = db.conn()?;
            del_meta(&conn, "nameTaken")?;
            del_meta(&conn, "renamed")?;
            v
        }
    };
    let conn = db.conn()?;
    if let Some(n) = res["user"]["name"].as_str() {
        set_meta(&conn, "userName", n)?;
    }
    del_meta(&conn, "profileDirty")?;
    Ok(())
}

/// Download pictures of members whose avatar changed since we last fetched it.
fn fetch_avatars(db: &Db, sess: &Session, members: &Value) -> AppResult<()> {
    let wanted: Vec<(String, i64)> = {
        let conn = db.conn()?;
        let me = meta(&conn, "userUid").unwrap_or_default();
        members
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| Some((m["uid"].as_str()?.to_string(), m["avatarRev"].as_i64().unwrap_or(0))))
            .filter(|(uid, rev)| {
                *uid != me
                    && conn
                        .query_row("SELECT avatar_rev FROM members WHERE uid = ?1", [uid], |r| r.get::<_, i64>(0))
                        .map(|local| local != *rev)
                        .unwrap_or(false)
            })
            .collect()
    };
    for (uid, rev) in wanted {
        let avatar = if rev == 0 {
            String::new()
        } else {
            let v = http("GET", &format!("{}/api/v1/avatars/{uid}", sess.url), Some(&sess.token), None)?;
            v["avatar"].as_str().unwrap_or("").to_string()
        };
        let conn = db.conn()?;
        conn.execute("UPDATE members SET avatar = ?1, avatar_rev = ?2 WHERE uid = ?3", params![avatar, rev, uid])?;
    }
    Ok(())
}

fn save_connection(conn: &Connection, url: &str, res: &Value) -> AppResult<()> {
    let token = res["token"].as_str().ok_or_else(|| bad("The server did not return an access token"))?;
    // A new community starts with a clean slate of links.
    for b in db::ids(conn, "SELECT board_id FROM sync_boards WHERE community = ?1", [cur_cid(conn)])? {
        forget_board(conn, b)?;
    }
    if communities(conn).iter().all(|c| *c == cur_cid(conn)) {
        conn.execute("DELETE FROM sync_tombstones", [])?;
        conn.execute("DELETE FROM sync_pending", [])?;
    }
    del_meta(conn, "revoked")?;
    del_meta(conn, "ignoredBoards")?;
    set_meta(conn, "url", url)?;
    set_meta(conn, "token", token)?;
    set_meta(conn, "communityName", res["community"]["name"].as_str().unwrap_or("Community"))?;
    set_meta(conn, "userUid", res["user"]["uid"].as_str().unwrap_or(""))?;
    set_meta(conn, "userName", res["user"]["name"].as_str().unwrap_or(""))?;
    if res["renamed"].as_bool().unwrap_or(false) {
        set_meta(conn, "renamed", "1")?;
    } else {
        del_meta(conn, "renamed")?;
    }
    apply_members(conn, &json!([]), &res["user"])?;
    let cid = cur_cid(conn);
    set_status(cid, |st| st.last_error = None);
    let mut list = communities(conn);
    if !list.contains(&cid) {
        list.push(cid);
        set_communities(conn, &list)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn community_connect(db: State<'_, Db>, link: String, name: String) -> AppResult<CommunityStatus> {
    let invite = parse_invite(&link)?;
    let (profile, cid, was_peer, others, other_peers) = {
        let conn = db.conn()?;
        let cid = active_cid(&conn);
        let _c = InCommunity::new(cid);
        let (mut others, mut other_peers) = (Vec::new(), Vec::new());
        for c in communities(&conn).into_iter().filter(|c| *c != cid) {
            let _c = InCommunity::new(c);
            match meta(&conn, "peer") {
                Some(p) => other_peers.push(p),
                None => others.extend(meta(&conn, "url")),
            }
        }
        (my_profile(&conn), cid, meta(&conn, "peer"), others, other_peers)
    };
    let (url, code, peer) = match invite {
        Invite::Http { url, code } => {
            if others.iter().any(|u| u.trim_end_matches('/') == url.trim_end_matches('/')) {
                return Err(bad("You're already in this community"));
            }
            if let Some(old) = &was_peer {
                crate::tunnel::client_stop(old);
            }
            (url, code, None)
        }
        Invite::Peer { id, .. } if other_peers.iter().any(|p| p.eq_ignore_ascii_case(&id)) => {
            return Err(bad("You're already in this community"))
        }
        Invite::Peer { id, code } => {
            if let Some(old) = was_peer.as_ref().filter(|o| !o.eq_ignore_ascii_case(&id)) {
                crate::tunnel::client_stop(old);
            }
            (open_peer(&db, cid, &id).await?, code, Some(id))
        }
    };
    let res = {
        let (url, name) = (url.clone(), name.clone());
        blocking(move || join_request(&url, &code, &name, &profile, 25)).await
    };
    let res = res.map_err(|e| {
        if peer.is_some() && e.to_string().starts_with("Can't reach") {
            bad("Couldn't reach that community. The host's app needs to be open and online.")
        } else {
            e
        }
    })?;
    {
        let conn = db.conn()?;
        let _c = InCommunity::new(cid);
        save_connection(&conn, &url, &res)?;
        match &peer {
            Some(id) => set_meta(&conn, "peer", id)?,
            None => del_meta(&conn, "peer")?,
        }
    }
    wake();
    let conn = db.conn()?;
    let _c = InCommunity::new(cid);
    status_impl(&conn)
}

#[tauri::command]
pub async fn community_disconnect(db: State<'_, Db>, leave: bool) -> AppResult<()> {
    let cid = active_cid(&*db.conn()?);
    if leave {
        let uid = {
            let conn = db.conn()?;
            let _c = InCommunity::new(cid);
            meta(&conn, "userUid")
        };
        if let Some(uid) = uid {
            api(&db, "DELETE", format!("/api/v1/members/{uid}"), None).await?;
        }
    }
    let conn = db.conn()?;
    let _c = InCommunity::new(cid);
    for b in db::ids(&conn, "SELECT board_id FROM sync_boards WHERE community = ?1", [cid])? {
        forget_board(&conn, b)?;
    }
    let mut list = communities(&conn);
    if list.iter().all(|c| *c == cid) {
        conn.execute("DELETE FROM sync_tombstones", [])?;
        conn.execute("DELETE FROM sync_pending", [])?;
    }
    if let Some(peer) = meta(&conn, "peer") {
        crate::tunnel::client_stop(&peer);
    }
    if cid == 1 {
        for k in ["url", "token", "communityName", "userUid", "userName", "role", "revoked", "peer", "boardAccess"] {
            del_meta(&conn, k)?;
        }
    } else {
        conn.execute("DELETE FROM sync_meta WHERE key LIKE ?1", [format!("c{cid}:%")])?;
    }
    list.retain(|c| *c != cid);
    set_communities(&conn, &list)?;
    set_raw_meta(&conn, "activeCommunity", &list.first().copied().unwrap_or(1).to_string())?;
    if let Ok(mut st) = STATUS.lock() {
        st.remove(&cid);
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
pub fn community_share_board(db: State<'_, Db>, board_id: i64, community: Option<i64>) -> AppResult<()> {
    let conn = db.conn()?;
    let cid = community.unwrap_or_else(|| active_cid(&conn));
    if board_cid(&conn, board_id).is_some_and(|c| c != cid) {
        return Err(bad("This board is already shared with another community. Stop syncing it there first."));
    }
    let _c = InCommunity::new(cid);
    require_editor(&conn)?;
    share_board_impl(&conn, board_id, cid)?;
    drop(conn);
    wake();
    Ok(())
}

/// Start syncing a board from this computer: push all of it on the next round.
fn share_board_impl(conn: &Connection, board_id: i64, cid: i64) -> AppResult<()> {
    share_board_as(conn, board_id, cid, true)
}

/// `origin`: shared from one of this computer's workspaces (its workspace is
/// sent along). Boards created on the server aren't; they live in the
/// community's workspace for everyone.
fn share_board_as(conn: &Connection, board_id: i64, cid: i64, origin: bool) -> AppResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO sync_boards (board_id, cursor, linked_at, community, origin) VALUES (?1, 0, ?2, ?3, ?4)",
        params![board_id, now(), cid, origin as i64],
    )?;
    let t = now();
    let _g = Applying::new(conn)?;
    for kind in KIND_ORDER {
        let tbl = table(kind).unwrap();
        for id in board_row_ids(conn, kind, board_id)? {
            conn.execute(
                &format!("UPDATE {tbl} SET uid = COALESCE(uid, lower(hex(randomblob(16)))), sync_dirty = 1, sync_at = ?2 WHERE id = ?1"),
                params![id, t],
            )?;
        }
    }
    Ok(())
}

/// Share every board in a workspace, and keep sharing boards added to it later.
#[tauri::command]
pub fn community_share_workspace(db: State<'_, Db>, workspace_id: i64, community: Option<i64>) -> AppResult<()> {
    let conn = db.conn()?;
    let cid = community.unwrap_or_else(|| active_cid(&conn));
    let remote: bool = conn.query_row("SELECT community IS NOT NULL FROM workspaces WHERE id = ?1", [workspace_id], |r| r.get(0))?;
    if remote {
        return Err(bad("This workspace came from a community; its boards are already shared."));
    }
    if let Some(other) = conn.query_row("SELECT community FROM sync_workspaces WHERE workspace_id = ?1", [workspace_id], |r| r.get::<_, i64>(0)).optional()? {
        if other != cid {
            return Err(bad("This workspace is already shared with another community. Stop sharing it there first."));
        }
    }
    let elsewhere: i64 = conn.query_row(
        "SELECT COUNT(*) FROM boards b JOIN sync_boards sb ON sb.board_id = b.id WHERE b.workspace_id = ?1 AND sb.community != ?2",
        params![workspace_id, cid],
        |r| r.get(0),
    )?;
    if elsewhere > 0 {
        return Err(bad("Some boards in this workspace are shared with another community. Stop syncing them there first."));
    }
    let _c = InCommunity::new(cid);
    require_editor(&conn)?;
    conn.execute("INSERT OR REPLACE INTO sync_workspaces (workspace_id, community) VALUES (?1, ?2)", params![workspace_id, cid])?;
    // Boards already shared one by one now carry the workspace too.
    conn.execute(
        "UPDATE sync_boards SET origin = 1 WHERE board_id IN (SELECT id FROM boards WHERE workspace_id = ?1)",
        [workspace_id],
    )?;
    conn.execute(
        "UPDATE boards SET sync_dirty = (SELECT seq FROM sync_ctl WHERE id = 1) + 1, sync_at = ?2 WHERE workspace_id = ?1 AND id IN (SELECT board_id FROM sync_boards)",
        params![workspace_id, now()],
    )?;
    share_workspace_boards(&conn)?;
    drop(conn);
    wake();
    Ok(())
}

/// Stop sharing new boards from a workspace. With `unlink`, also stop syncing
/// the boards already shared (everyone keeps their copy).
#[tauri::command]
pub fn community_unshare_workspace(db: State<'_, Db>, workspace_id: i64, unlink: bool) -> AppResult<()> {
    let conn = db.conn()?;
    conn.execute("DELETE FROM sync_workspaces WHERE workspace_id = ?1", [workspace_id])?;
    if unlink {
        for b in db::ids(&conn, "SELECT b.id FROM boards b JOIN sync_boards sb ON sb.board_id = b.id WHERE b.workspace_id = ?1", [workspace_id])? {
            let cid = board_cid(&conn, b).unwrap_or(1);
            let _c = InCommunity::new(cid);
            if let Some(uid) = conn.query_row("SELECT uid FROM boards WHERE id = ?1", [b], |r| r.get::<_, Option<String>>(0)).optional()?.flatten() {
                set_ignored(&conn, &uid, true)?;
            }
            forget_board(&conn, b)?;
        }
    }
    drop(conn);
    wake();
    Ok(())
}

#[tauri::command]
pub async fn community_unlink_board(db: State<'_, Db>, board_id: i64, remove_for_everyone: bool) -> AppResult<()> {
    let Some(cid) = board_cid(&*db.conn()?, board_id) else { return Ok(()) };
    if remove_for_everyone {
        let uid: String = db.conn()?.query_row("SELECT uid FROM boards WHERE id = ?1", [board_id], |r| r.get(0))?;
        let res = api_in(&db, Some(cid), "POST", "/api/v1/sync".into(), Some(json!({ "changes": [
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
    let _c = InCommunity::new(cid);
    // Don't add it back automatically; the user can add it again from Settings.
    if let Some(uid) = conn.query_row("SELECT uid FROM boards WHERE id = ?1", [board_id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten() {
        set_ignored(&conn, &uid, true)?;
    }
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
    let board_id = {
        let _g = Applying::new(&conn)?;
        link_shared_board(&conn, &uid, &name, workspace_id)?
    };
    set_ignored(&conn, &uid, false)?;
    drop(conn);
    wake();
    Ok(board_id)
}

#[tauri::command]
pub fn community_sync_now() {
    wake();
}

/// Tell the community which shared board/card you're looking at (and whether you're typing).
#[tauri::command]
pub async fn community_presence(db: State<'_, Db>, board_id: Option<i64>, card_id: Option<i64>, typing: bool, away: bool) -> AppResult<()> {
    // The board's community learns which card you're on; the others just that you're around.
    let sends: Vec<(i64, Value)> = {
        let conn = db.conn()?;
        let uid = |t: &str, id: Option<i64>| -> Option<String> {
            id.and_then(|i| conn.query_row(&format!("SELECT uid FROM {t} WHERE id = ?1"), [i], |r| r.get(0)).ok())
        };
        let owner = board_id.and_then(|b| board_cid(&conn, b));
        communities(&conn)
            .into_iter()
            .filter(|c| {
                let _c = InCommunity::new(*c);
                session(&conn).is_some()
            })
            .map(|c| {
                let here = owner == Some(c);
                let board = if here { board_id } else { None };
                (c, json!({ "boardUid": uid("boards", board), "cardUid": if here { uid("cards", card_id) } else { None }, "typing": typing && here, "away": away }))
            })
            .collect()
    };
    // Presence is best-effort: an older server without the route just ignores it.
    for (cid, body) in sends {
        let _ = api_in(&db, Some(cid), "POST", "/api/v1/presence".into(), Some(body)).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn community_board_access(db: State<'_, Db>, board_id: i64) -> AppResult<Value> {
    let uid: String = db.conn()?.query_row("SELECT uid FROM boards WHERE id = ?1", [board_id], |r| r.get(0))?;
    let cid = board_cid(&*db.conn()?, board_id);
    api_in(&db, cid, "GET", format!("/api/v1/boards/{uid}/access"), None).await
}

#[tauri::command]
pub async fn community_set_board_access(db: State<'_, Db>, board_id: i64, access: String, members: Value, teams: Option<Value>) -> AppResult<()> {
    let uid: String = db.conn()?.query_row("SELECT uid FROM boards WHERE id = ?1", [board_id], |r| r.get(0))?;
    let cid = board_cid(&*db.conn()?, board_id);
    let mut body = json!({ "access": access, "members": members });
    if let Some(t) = teams {
        body["teams"] = t;
    }
    api_in(&db, cid, "PUT", format!("/api/v1/boards/{uid}/access"), Some(body)).await?;
    Ok(())
}

/// Create a board that belongs to the active community (owners and admins).
/// The server registers it with its access first, so a team-only board is never
/// shown to everyone; then it syncs like any other board. Everyone who can see
/// it finds it in the community's workspace.
#[tauri::command]
pub async fn community_create_board(db: State<'_, Db>, name: String, access: String, teams: Value, members: Value) -> AppResult<i64> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(bad("Give the board a name"));
    }
    let (cid, uid) = {
        let conn = db.conn()?;
        let cid = active_cid(&conn);
        let _c = InCommunity::new(cid);
        if session(&conn).is_none() {
            return Err(bad("Not connected to a community"));
        }
        if !matches!(meta(&conn, "role").as_deref(), Some("owner") | Some("admin")) {
            return Err(bad("Only owners and admins can create boards on the server"));
        }
        let uid: String = conn.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        (cid, uid)
    };
    api_in(&db, Some(cid), "POST", "/api/v1/boards".into(), Some(json!({ "uid": uid, "name": name, "access": access, "teams": teams, "members": members }))).await?;
    let id = {
        let conn = db.conn()?;
        let _c = InCommunity::new(cid);
        let ws = community_workspace(&conn)?;
        let id = db::create_board_from(&conn, ws, &name, &db::default_board_data())?;
        conn.execute("UPDATE boards SET uid = ?1 WHERE id = ?2", params![uid, id])?;
        share_board_as(&conn, id, cid, false)?;
        id
    };
    wake();
    Ok(id)
}

#[tauri::command]
pub async fn community_modlog(db: State<'_, Db>) -> AppResult<Value> {
    Ok(api(&db, "GET", "/api/v1/modlog".into(), None).await?["log"].clone())
}

#[tauri::command]
pub async fn community_settings(db: State<'_, Db>) -> AppResult<Value> {
    api(&db, "GET", "/api/v1/settings".into(), None).await
}

#[tauri::command]
pub async fn community_set_approval(db: State<'_, Db>, require: bool) -> AppResult<Value> {
    api(&db, "PATCH", "/api/v1/settings".into(), Some(json!({ "requireApproval": require }))).await
}

#[tauri::command]
pub async fn community_pending(db: State<'_, Db>) -> AppResult<Value> {
    Ok(api(&db, "GET", "/api/v1/pending".into(), None).await?["pending"].clone())
}

#[tauri::command]
pub async fn community_review_join(db: State<'_, Db>, uid: String, approve: bool) -> AppResult<()> {
    let action = if approve { "approve" } else { "deny" };
    api(&db, "POST", format!("/api/v1/pending/{uid}/{action}"), Some(json!({}))).await?;
    Ok(())
}

/// Server extras (calendar feed, webhooks, GitHub, Discord, email, crash reports)
/// are plain API calls; only these paths may be used.
#[tauri::command]
pub async fn community_extra(db: State<'_, Db>, method: String, path: String, body: Option<Value>) -> AppResult<Value> {
    const ALLOWED: &[&str] = &["/api/v1/extras", "/api/v1/hooks", "/api/v1/me/feed", "/api/v1/crashes", "/api/v1/me", "/api/v1/server", "/api/v1/teams"];
    if !ALLOWED.iter().any(|p| path == *p || path.starts_with(&format!("{p}/"))) || path.contains("..") {
        return Err(bad("Not allowed"));
    }
    let m: &'static str = match method.as_str() {
        "GET" => "GET",
        "POST" => "POST",
        "PATCH" => "PATCH",
        "DELETE" => "DELETE",
        _ => return Err(bad("Not allowed")),
    };
    api(&db, m, path, body).await
}

/// Save a server backup (`what` = "backup", with its file name) or a full JSON
/// export (`what` = "export") of the active community to `path`. Owner only.
#[tauri::command]
pub async fn community_server_download(db: State<'_, Db>, what: String, name: Option<String>, path: String) -> AppResult<()> {
    use base64::Engine;
    let bytes = match what.as_str() {
        "backup" => {
            let name = name.filter(|n| n.starts_with("community-") && n.ends_with(".db") && !n.contains(['/', '\\']) && !n.contains("..")).ok_or_else(|| bad("Unknown backup"))?;
            let r = api(&db, "GET", format!("/api/v1/server/backups/{name}"), None).await?;
            base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().unwrap_or("")).map_err(|_| bad("The backup download was damaged"))?
        }
        "export" => {
            let r = api(&db, "GET", "/api/v1/server/export".into(), None).await?;
            serde_json::to_vec_pretty(&r).map_err(|e| bad(e.to_string()))?
        }
        _ => return Err(bad("Not allowed")),
    };
    std::fs::write(&path, bytes).map_err(|e| bad(format!("Couldn't save the file: {e}")))?;
    Ok(())
}

/// Link that opens the phone-friendly page signed in as you. It carries a code that
/// works once, for 10 minutes, and signs the phone in for that page only.
#[tauri::command]
pub async fn community_mobile_link(db: State<'_, Db>) -> AppResult<String> {
    let url = {
        let conn = db.conn()?;
        let sess = session(&conn).ok_or_else(|| bad("Not connected to a community"))?;
        if meta(&conn, "peer").is_some() {
            return Err(bad("The phone page needs a community server with a web address"));
        }
        sess.url
    };
    let res = api(&db, "POST", "/api/v1/me/phone".into(), Some(json!({}))).await.map_err(|e| {
        if e.to_string().contains("Not found") { bad("This community's server needs an update before it can make phone links") } else { e }
    })?;
    let code = res["code"].as_str().ok_or_else(|| bad("The server sent an invalid response"))?;
    Ok(format!("{}/m#c={code}", url.trim_end_matches('/')))
}

/// Register the /tally slash command with Discord (the bot token is used once and not stored).
#[tauri::command]
pub async fn discord_register(app_id: String, bot_token: String) -> AppResult<()> {
    if app_id.trim().is_empty() || !app_id.trim().chars().all(|c| c.is_ascii_digit()) {
        return Err(bad("The Application ID is a long number from the Discord developer portal"));
    }
    let body = json!([{
        "name": "tally", "description": "Tallystone board", "type": 1,
        "options": [
            { "type": 1, "name": "add", "description": "Add a card", "options": [{ "type": 3, "name": "title", "description": "Card title", "required": true }] },
            { "type": 1, "name": "list", "description": "Show open cards" }
        ]
    }]);
    let url = format!("https://discord.com/api/v10/applications/{}/commands", app_id.trim());
    let token = bot_token.trim().to_string();
    blocking(move || {
        ureq::put(&url)
            .set("Authorization", &format!("Bot {token}"))
            .timeout(Duration::from_secs(15))
            .send_json(body)
            .map(|_| ())
            .map_err(|e| match e {
                ureq::Error::Status(401, _) => bad("Discord rejected the bot token"),
                ureq::Error::Status(code, r) => bad(format!("Discord said {code}: {}", r.into_string().unwrap_or_default())),
                e => bad(format!("Couldn't reach Discord: {e}")),
            })
    })
    .await
}

/// Shared lists of a board with their global ids (for picking where integrations add cards).
#[tauri::command]
pub fn board_list_uids(db: State<'_, Db>, board_uid: String) -> AppResult<Vec<Value>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "SELECT l.uid, l.name FROM lists l JOIN boards b ON b.id = l.board_id WHERE b.uid = ?1 AND l.uid IS NOT NULL AND l.archived = 0 ORDER BY l.position",
    )?;
    let v = st.query_map([board_uid], |r| Ok(json!({ "uid": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)? })))?.collect::<Result<_, _>>()?;
    Ok(v)
}

/// Card code used to link GitHub pull requests (TS- plus the start of the card's id).
#[tauri::command]
pub fn card_code(db: State<'_, Db>, card_id: i64) -> AppResult<Option<String>> {
    let conn = db.conn()?;
    let uid: Option<String> = conn.query_row("SELECT uid FROM cards WHERE id = ?1", [card_id], |r| r.get(0)).optional()?.flatten();
    Ok(uid.map(|u| format!("TS-{}", &u[..8.min(u.len())])))
}

static CRASH_FILE: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Write a crash note on panic so it can be sent to your community next time.
pub fn install_crash_hook(path: std::path::PathBuf) {
    let _ = CRASH_FILE.set(path.clone());
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("{info}\n\n{}", std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(&path, msg.chars().take(8000).collect::<String>());
        prev(info);
    }));
}

#[tauri::command]
pub fn get_crash_reports(db: State<'_, Db>) -> AppResult<bool> {
    Ok(raw_meta(&*db.conn()?, "crashReports").as_deref() == Some("1"))
}

#[tauri::command]
pub fn set_crash_reports(db: State<'_, Db>, on: bool) -> AppResult<()> {
    set_raw_meta(&*db.conn()?, "crashReports", if on { "1" } else { "0" })
}

/// Send a crash from the last run to your first community, if you allowed it.
fn send_crash_report(app: &AppHandle) {
    let Some(path) = CRASH_FILE.get() else { return };
    let Ok(message) = std::fs::read_to_string(path) else { return };
    let state = app.state::<Db>();
    let sess = {
        let Ok(conn) = state.conn() else { return };
        if raw_meta(&conn, "crashReports").as_deref() != Some("1") {
            return;
        }
        let Some(cid) = communities(&conn).first().copied() else { return };
        let _c = InCommunity::new(cid);
        session(&conn)
    };
    let Some(sess) = sess else { return };
    let body = json!({ "version": app.package_info().version.to_string(), "os": std::env::consts::OS, "message": message });
    if http("POST", &format!("{}/api/v1/crash", sess.url), Some(&sess.token), Some(body)).is_ok() {
        let _ = std::fs::remove_file(path);
    }
}

/// Recent changes on shared boards, newest first.
#[tauri::command]
pub async fn community_activity(db: State<'_, Db>) -> AppResult<Value> {
    Ok(api(&db, "GET", "/api/v1/activity".into(), None).await?["activity"].clone())
}

#[tauri::command]
pub async fn community_members(db: State<'_, Db>) -> AppResult<Value> {
    let mut members = api(&db, "GET", "/api/v1/members".into(), None).await?["members"].clone();
    // Attach pictures we already have locally (synced in the background).
    let conn = db.conn()?;
    let me = meta(&conn, "userUid").unwrap_or_default();
    let mine = my_profile(&conn).avatar;
    if let Some(list) = members.as_array_mut() {
        for m in list {
            let uid = m["uid"].as_str().unwrap_or("").to_string();
            let avatar = if uid == me {
                mine.clone()
            } else {
                conn.query_row("SELECT avatar FROM members WHERE uid = ?1", [&uid], |r| r.get::<_, String>(0)).unwrap_or_default()
            };
            m["avatar"] = json!(avatar);
        }
    }
    Ok(members)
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

/// Remove a member and block their app from rejoining.
#[tauri::command]
pub async fn community_ban_member(db: State<'_, Db>, uid: String) -> AppResult<()> {
    api(&db, "POST", format!("/api/v1/members/{uid}/ban"), Some(json!({}))).await?;
    Ok(())
}

#[tauri::command]
pub async fn community_bans(db: State<'_, Db>) -> AppResult<Value> {
    Ok(api(&db, "GET", "/api/v1/bans".into(), None).await?["bans"].clone())
}

#[tauri::command]
pub async fn community_unban(db: State<'_, Db>, id: i64) -> AppResult<()> {
    api(&db, "DELETE", format!("/api/v1/bans/{id}"), None).await?;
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
    let hosting = HOST.lock().map(|h| h.is_some()).unwrap_or(false);
    // A domain the host set up explicitly wins; otherwise peer-to-peer links work anywhere.
    if let Some(p) = meta(conn, "hostPublicUrl").filter(|p| hosting && !p.trim().is_empty()) {
        return Some(p.trim_end_matches('/').to_string());
    }
    if let Some(id) = crate::tunnel::host_id().filter(|_| hosting) {
        return Some(format!("tallystone://{id}"));
    }
    if let Some(peer) = meta(conn, "peer") {
        return Some(format!("tallystone://{peer}"));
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
    let dir = crate::data_dir(app)?.join("community-server");
    // Remote members come in through the peer tunnel, which forwards to 127.0.0.1, so
    // the server only listens on this computer unless the "hostLan" setting is on.
    let lan = db::setting(conn, "hostLan")?.is_some_and(|v| v == "1" || v == "true");
    let ip = if lan { "0.0.0.0" } else { "127.0.0.1" };
    let mut cfg = tallystone_server::Config { data_dir: dir, bind: format!("{ip}:{port}"), name, public_url: None };
    let owner_code = tallystone_server::init(&cfg).map_err(bad)?;
    // Friends connect peer-to-peer, so any free port works if the usual one is taken.
    let running = match tallystone_server::start(&cfg) {
        Ok(r) => r,
        Err(e) if e.starts_with("Could not listen") => {
            cfg.bind = format!("{ip}:0");
            tallystone_server::start(&cfg).map_err(bad)?
        }
        Err(e) => return Err(bad(e)),
    };
    let port = running.port;
    *host = Some(running);
    HOST_LAN.store(lan, Ordering::SeqCst);
    drop(host);
    set_meta(conn, "hostEnabled", "1")?;
    set_meta(conn, "hostPort", &port.to_string())?;
    let key_file = crate::data_dir(app)?.join("community-server").join("peer.key");
    let forward: std::net::SocketAddr = ([127, 0, 0, 1], port).into();
    let handle = app.clone();
    let server_dir = cfg.data_dir.clone();
    tauri::async_runtime::spawn(async move {
        match crate::tunnel::host_start(&key_file, forward).await {
            // Lets the server panel show how to reach the API from anywhere.
            Ok(id) => {
                let _ = tallystone_server::set_peer_id(&server_dir, Some(&id));
            }
            Err(e) => set_status(1, |st| st.last_error = Some(e)),
        }
        let _ = handle.emit("community-status", ());
    });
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
        let res = join_request(&url, &code, &me, &my_profile(conn), 5)?;
        save_connection(conn, &url, &res)?;
    } else if meta(conn, "token").is_none() {
        // Hosting again after disconnecting: sign back in as the owner.
        if let Some(res) = tallystone_server::host_owner_login(&cfg).map_err(bad)? {
            save_connection(conn, &format!("http://127.0.0.1:{port}"), &res)?;
            set_meta(conn, "profileDirty", "1")?;
        }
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
    tauri::async_runtime::spawn(crate::tunnel::host_stop());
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
        require_secure(url)?;
        set_meta(&conn, "hostPublicUrl", url)
    } else {
        Err(bad("The address must start with http:// or https://"))
    }
}

/// Save the local profile; it syncs to the community on the next round.
#[tauri::command]
pub fn save_profile(db: State<'_, Db>, name: String, color: String, avatar: String, bio: String) -> AppResult<()> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(bad("Your name can't be empty"));
    }
    if !avatar.is_empty() && (!avatar.starts_with("data:image/") || avatar.len() > 300 * 1024) {
        return Err(bad("Profile pictures must be an image under 300 KB"));
    }
    let conn = db.conn()?;
    let id = db::current_member(&conn).ok_or_else(|| bad("No profile selected"))?;
    let bio: String = bio.chars().take(160).collect();
    conn.execute(
        "UPDATE members SET name = ?1, color = ?2, avatar = ?3, bio = ?4 WHERE id = ?5",
        params![name.chars().take(40).collect::<String>(), color, avatar, bio, id],
    )?;
    // Every community you're in gets the new profile.
    for cid in communities(&conn) {
        let _c = InCommunity::new(cid);
        if meta(&conn, "token").is_some() {
            set_meta(&conn, "profileDirty", "1")?;
        }
    }
    drop(conn);
    wake();
    Ok(())
}

/// Change the name other members see, without changing the local profile name.
#[tauri::command]
pub async fn community_set_name(db: State<'_, Db>, name: String) -> AppResult<()> {
    let res = api(&db, "PATCH", "/api/v1/me".into(), Some(json!({ "name": name.trim() }))).await?;
    let conn = db.conn()?;
    set_meta(&conn, "userName", res["user"]["name"].as_str().unwrap_or(name.trim()))?;
    del_meta(&conn, "renamed")?;
    del_meta(&conn, "nameTaken")?;
    Ok(())
}

/// Whether this computer's public hosting has reached the relay network.
#[tauri::command]
pub async fn community_host_reachable() -> bool {
    crate::tunnel::host_online(Duration::from_secs(12)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database with one board shared in community `cid` (each test uses its own:
    /// refused changes are remembered per community).
    fn shared_board(cid: i64) -> (std::path::PathBuf, Connection, i64) {
        let dir = std::env::temp_dir().join(format!("ts-sync-{}-{cid}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = db::open(&dir.join("data.db")).unwrap();
        let board: i64 = conn.query_row("SELECT id FROM boards LIMIT 1", [], |r| r.get(0)).unwrap();
        share_board_as(&conn, board, cid, false).unwrap();
        (dir, conn, board)
    }

    fn answer(out: &Outgoing, error: Option<&str>) -> Value {
        out.changes.iter().map(|c| json!({ "kind": c["kind"], "uid": c["uid"], "ok": error.is_none(), "error": error })).collect()
    }

    #[test]
    fn changes_stay_on_their_board() {
        let _c = InCommunity::new(907);
        let (dir, conn, board) = shared_board(907);
        let board_uid: String = conn.query_row("SELECT uid FROM boards WHERE id = ?1", [board], |r| r.get(0)).unwrap();
        // A private board this community doesn't share.
        let ws: i64 = conn.query_row("SELECT workspace_id FROM boards WHERE id = ?1", [board], |r| r.get(0)).unwrap();
        conn.execute("INSERT INTO boards (workspace_id, name, created_at, updated_at, uid) VALUES (?1, 'Private', 1, 1, 'pb')", [ws]).unwrap();
        let other = conn.last_insert_rowid();
        conn.execute("INSERT INTO lists (board_id, name, uid) VALUES (?1, 'L', 'pl')", [other]).unwrap();
        let list = conn.last_insert_rowid();
        conn.execute("INSERT INTO cards (list_id, title, created_at, updated_at, uid) VALUES (?1, 'secret', 1, 1, 'pc')", [list]).unwrap();
        let mut unlinked = vec![];
        let far = now() + 1_000_000;
        let title = || conn.query_row("SELECT title FROM cards WHERE uid = 'pc'", [], |r| r.get::<_, String>(0)).optional().unwrap();

        // Edits and deletes naming the shared board can't reach the private one.
        let edit = json!({ "kind": "card", "uid": "pc", "boardUid": board_uid, "updatedAt": far,
            "data": { "title": "pwned", "listUid": "pl" } });
        assert!(matches!(apply_one(&conn, &edit, &mut unlinked).unwrap(), Applied::Done(None)));
        let del = json!({ "kind": "card", "uid": "pc", "boardUid": board_uid, "updatedAt": far, "deleted": true, "data": {} });
        assert!(matches!(apply_one(&conn, &del, &mut unlinked).unwrap(), Applied::Done(None)));
        // Nor by naming the private board, which isn't linked here.
        let del = json!({ "kind": "card", "uid": "pc", "boardUid": "pb", "updatedAt": far, "deleted": true, "data": {} });
        apply_one(&conn, &del, &mut unlinked).unwrap();
        let del = json!({ "kind": "board", "uid": "pb", "boardUid": "pb", "updatedAt": far, "deleted": true, "data": {} });
        apply_one(&conn, &del, &mut unlinked).unwrap();
        assert_eq!(title().as_deref(), Some("secret"));
        assert!(unlinked.is_empty());

        // A new card on the shared board can't be put in the private board's list.
        let new = json!({ "kind": "card", "uid": "nc", "boardUid": board_uid, "updatedAt": far,
            "data": { "title": "new", "listUid": "pl" } });
        assert!(matches!(apply_one(&conn, &new, &mut unlinked).unwrap(), Applied::MissingParent));

        // Changes to the shared board still apply.
        let card: (i64, String) = conn
            .query_row("SELECT c.id, c.uid FROM cards c JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1 LIMIT 1", [board], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        let del = json!({ "kind": "card", "uid": card.1, "boardUid": board_uid, "updatedAt": far, "deleted": true, "data": {} });
        assert!(matches!(apply_one(&conn, &del, &mut unlinked).unwrap(), Applied::Done(Some(b)) if b == board));
        assert!(conn.query_row("SELECT id FROM cards WHERE id = ?1", [card.0], |r| r.get::<_, i64>(0)).optional().unwrap().is_none());
        let del = json!({ "kind": "board", "uid": board_uid, "boardUid": board_uid, "updatedAt": far, "deleted": true, "data": {} });
        apply_one(&conn, &del, &mut unlinked).unwrap();
        assert_eq!(unlinked, vec![board]);
        drop(conn);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn plain_http_only_nearby() {
        for ok in ["https://example.com", "http://127.0.0.1:7420", "http://localhost:7420", "http://192.168.1.5:7420", "http://10.0.0.2",
            "http://172.20.1.1", "http://169.254.3.3", "http://[::1]:7420", "http://[fd12::1]", "http://nas.local:7420"] {
            assert!(require_secure(ok).is_ok(), "{ok}");
        }
        for no in ["http://example.com", "http://8.8.8.8:7420", "http://172.32.0.1", "http://[2001:db8::1]", "http://local.example.com"] {
            assert!(require_secure(no).is_err(), "{no}");
        }
        assert!(matches!(parse_invite("http://example.com/join/abc"), Err(_)));
        assert!(matches!(parse_invite("https://example.com/join/abc"), Ok(Invite::Http { .. })));
    }

    #[test]
    fn refused_edits_stay_unsynced() {
        let _c = InCommunity::new(901);
        let (dir, conn, _) = shared_board(901);
        let out = collect(&conn).unwrap();
        assert!(!apply_results(&conn, &out, &answer(&out, None)).unwrap());
        assert!(collect(&conn).unwrap().changes.is_empty());

        let card: i64 = conn.query_row("SELECT id FROM cards LIMIT 1", [], |r| r.get(0)).unwrap();
        let dirty = || conn.query_row("SELECT sync_dirty > 0 FROM cards WHERE id = ?1", [card], |r| r.get::<_, bool>(0)).unwrap();
        conn.execute("UPDATE cards SET title = 'one' WHERE id = ?1", [card]).unwrap();
        let out = collect(&conn).unwrap();
        assert_eq!(out.changes.len(), 1);
        apply_results(&conn, &out, &answer(&out, Some("You can only view this board"))).unwrap();
        assert!(dirty());
        assert_eq!(hold_reason(901).as_deref(), Some("You can only view this board"));
        // Not sent again right away, but still remembered.
        assert!(collect(&conn).unwrap().changes.is_empty());
        assert!(hold_reason(901).is_some());
        // Editing it offers it again, and acceptance clears the warning.
        conn.execute("UPDATE cards SET title = 'two' WHERE id = ?1", [card]).unwrap();
        let out = collect(&conn).unwrap();
        assert_eq!(out.changes[0]["data"]["title"], "two");
        apply_results(&conn, &out, &answer(&out, None)).unwrap();
        assert!(!dirty());
        assert!(hold_reason(901).is_none());

        // A refused delete asks for the item back and isn't repeated.
        conn.execute("DELETE FROM cards WHERE id = ?1", [card]).unwrap();
        let out = collect(&conn).unwrap();
        assert!(out.changes.iter().any(|c| c["kind"] == "card" && c["deleted"] == true));
        assert!(apply_results(&conn, &out, &answer(&out, Some("No"))).unwrap());
        assert!(collect(&conn).unwrap().changes.is_empty());

        // Deleting a card with someone else's comment: the card goes first, and an
        // older server refusing the comment is not worth a warning.
        holds().retain(|(c, _, _), _| *c != 901);
        let card: i64 = conn.query_row("SELECT id FROM cards LIMIT 1", [], |r| r.get(0)).unwrap();
        conn.execute("INSERT INTO comments (card_id, body, created_at, updated_at) VALUES (?1, 'hi', 1, 1)", [card]).unwrap();
        let out = collect(&conn).unwrap();
        apply_results(&conn, &out, &answer(&out, None)).unwrap();
        conn.execute("DELETE FROM cards WHERE id = ?1", [card]).unwrap();
        let out = collect(&conn).unwrap();
        let at = |kind: &str| out.changes.iter().position(|c| c["kind"] == kind).unwrap();
        assert!(at("card") < at("comment"));
        let mut results = answer(&out, None);
        results[at("comment")] = json!({ "kind": "comment", "uid": out.changes[at("comment")]["uid"], "ok": false, "error": "Only the author can edit a comment" });
        assert!(!apply_results(&conn, &out, &results).unwrap());
        assert!(hold_reason(901).is_none());
        assert!(collect(&conn).unwrap().changes.is_empty());
        drop(conn);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn role_changes_are_noticed() {
        let _c = InCommunity::new(903);
        let (dir, conn, board) = shared_board(903);
        set_communities(&conn, &[903]).unwrap();
        let cfg = tallystone_server::Config { data_dir: dir.join("server"), bind: "127.0.0.1:0".into(), name: Some("T".into()), public_url: None };
        let srv = tallystone_server::start(&cfg).unwrap();
        let url = format!("http://127.0.0.1:{}", srv.port);
        let join = |role: &str, name: &str| {
            let code = tallystone_server::create_invite(&cfg, role, 1, None).unwrap();
            let r = http("POST", &format!("{url}/api/v1/join"), None, Some(json!({ "invite": code, "name": name, "device": name }))).unwrap();
            (r["token"].as_str().unwrap().to_string(), r["user"]["uid"].as_str().unwrap().to_string())
        };
        let (owner, _) = join("owner", "Olive");
        let (me, my_uid) = join("member", "Mel");
        let (_, other_uid) = join("viewer", "Vi");
        let set_role = |uid: &str, role: &str| http("PATCH", &format!("{url}/api/v1/members/{uid}"), Some(&owner), Some(json!({ "role": role }))).unwrap();
        let sync = || {
            let res = http("POST", &format!("{url}/api/v1/sync"), Some(&me), Some(json!({ "boards": {}, "changes": [] }))).unwrap();
            let before = permissions(&conn).unwrap();
            apply_members(&conn, &res["members"], &res["me"]).unwrap();
            let after = permissions(&conn).unwrap();
            (before != after, after.1)
        };
        assert_eq!(sync(), (true, vec![]));
        assert_eq!(sync(), (false, vec![]));

        // Members waiting for news hear about a role change right away.
        let wait = |since: &Value| http_t("GET", &format!("{url}/api/v1/wait?since={since}"), Some(&me), None, 35).unwrap()["version"].clone();
        let v = wait(&json!(0));
        let woke = std::thread::scope(|s| {
            let t = s.spawn(|| (wait(&v), std::time::Instant::now()));
            std::thread::sleep(Duration::from_millis(300));
            let changed = Instant::now();
            set_role(&my_uid, "viewer");
            let (now, at) = t.join().unwrap();
            assert_ne!(now, v);
            at.duration_since(changed)
        });
        assert!(woke < Duration::from_secs(2), "{woke:?}");
        assert_eq!(sync(), (true, vec![board]));
        assert_eq!(sync(), (false, vec![board]));
        set_role(&my_uid, "member");
        assert_eq!(sync(), (true, vec![]));

        // Someone who joined as a viewer doesn't stay one in the workspace list.
        let role = || conn.query_row("SELECT w.role FROM workspace_members w JOIN members m ON m.id = w.member_id WHERE m.uid = ?1", [&other_uid], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(role(), "viewer");
        set_role(&other_uid, "member");
        assert!(sync().0);
        assert_eq!(role(), "member");
        srv.stop();
        drop(conn);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn large_boards_are_sent_in_parts() {
        let _c = InCommunity::new(902);
        let (dir, conn, board) = shared_board(902);
        let list: i64 = conn.query_row("SELECT id FROM lists WHERE board_id = ?1 LIMIT 1", [board], |r| r.get(0)).unwrap();
        let text = "x".repeat(200_000);
        for n in 0..60 {
            conn.execute(
                "INSERT INTO cards (list_id, title, description, position, created_at, updated_at) VALUES (?1, ?2, ?3, ?2, 1, 1)",
                params![list, n, text],
            )
            .unwrap();
        }
        // One card no server would take must not block the rest.
        conn.execute("UPDATE cards SET description = ?1 WHERE title = '0'", ["y".repeat(9_000_000)]).unwrap();

        let cfg = tallystone_server::Config { data_dir: dir.join("server"), bind: "127.0.0.1:0".into(), name: Some("T".into()), public_url: None };
        let srv = tallystone_server::start(&cfg).unwrap();
        let url = format!("http://127.0.0.1:{}", srv.port);
        let code = tallystone_server::create_invite(&cfg, "owner", 1, None).unwrap();
        let joined = http("POST", &format!("{url}/api/v1/join"), None, Some(json!({ "invite": code, "name": "Olive", "device": "d" }))).unwrap();
        let token = joined["token"].as_str().unwrap().to_string();

        let (mut rounds, mut sent) = (0, 0);
        loop {
            let out = collect(&conn).unwrap();
            let body = json!({ "boards": {}, "changes": out.changes });
            assert!(body.to_string().len() < 2 * 1024 * 1024);
            let res = http("POST", &format!("{url}/api/v1/sync"), Some(&token), Some(body)).unwrap();
            assert!(res["results"].as_array().unwrap().iter().all(|r| r["ok"] == true), "{}", res["results"]);
            apply_results(&conn, &out, &res["results"]).unwrap();
            rounds += 1;
            sent += out.changes.iter().filter(|c| c["kind"] == "card").count() as i64;
            if !out.more {
                break;
            }
            assert!(rounds < 50);
        }
        assert!(rounds > 5);
        let (cards, unsent): (i64, i64) = conn.query_row("SELECT COUNT(*), SUM(sync_dirty > 0) FROM cards", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((sent, unsent), (cards - 1, 1));
        assert_eq!(hold_reason(902).as_deref(), Some("Item is too large"));
        srv.stop();
        drop(conn);
        let _ = std::fs::remove_dir_all(dir);
    }
}
