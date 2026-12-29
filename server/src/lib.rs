//! Tallystone community server.
//!
//! One server hosts one community. People join with an invite link, share boards
//! from their desktop app, and every member's app keeps those boards in sync.
//! Run it standalone (`tallystone-server`) or embedded inside the desktop app.

pub mod store;
mod ext;
mod extras;
mod mcp;
mod owner;
mod teams;

pub use owner::{backups_dir, config_for, configure, set_standalone, set_update_status, take_restart, take_update_check, ConfigPatch, ServerConfig};

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use store::{Change, Outcome, User};
use tiny_http::{Header, Method, Request, Response, Server};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_BODY: usize = 8 * 1024 * 1024;
const WORKERS: usize = 4;
/// Requests handled at once for signed-in members, and for everyone else. Kept apart
/// so strangers with slow or stalled requests can't hold up the members.
const MEMBER_THREADS: usize = 64;
const PUBLIC_THREADS: usize = 256;
/// Requests from people who aren't signed in: largest body, and time to send it.
const PUBLIC_BODY: usize = 1024 * 1024;
const PUBLIC_BODY_TIME: Duration = Duration::from_secs(30);
/// How long a `wait` request is held open before returning "no news".
const WAIT_SECS: u64 = 20;
/// Cap on simultaneous `wait` requests (each holds a thread), and on one person's,
/// so nobody can take every slot and leave the others without instant sync.
const MAX_WAITERS: usize = 512;
const MAX_WAITERS_PER_USER: usize = 8;
/// Requests waiting for a free thread in one lane; past this, new ones get 503.
const MAX_QUEUE: usize = 1024;
/// Changes accepted in one `/sync` (apps send at most about 15,000 small ones). Each
/// request holds the database for its whole length.
const MAX_SYNC_CHANGES: usize = 20_000;

#[derive(Clone, Debug)]
pub struct Config {
    /// Folder holding `community.db`.
    pub data_dir: PathBuf,
    /// Address to listen on, e.g. `0.0.0.0:7420`.
    pub bind: String,
    /// Community name used when the database is first created.
    pub name: Option<String>,
    /// Public base URL used in invite links (otherwise derived from the request's Host header).
    pub public_url: Option<String>,
}

pub struct Running {
    server: Arc<Server>,
    ctx: Arc<Ctx>,
    threads: Vec<std::thread::JoinHandle<()>>,
    pub port: u16,
}

impl Running {
    pub fn stop(self) {
        self.ctx.stopped.store(true, Ordering::SeqCst);
        self.ctx.changed.notify_all();
        self.server.unblock();
        for _ in 1..self.threads.len() {
            self.server.unblock();
        }
        for t in self.threads {
            let _ = t.join();
        }
        // Let members' requests finish (but don't wait for stalled ones).
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while self.ctx.members.busy() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Requests served by up to `max` threads, started when needed.
struct Lane {
    /// Waiting requests and running threads.
    state: Mutex<(VecDeque<Request>, usize)>,
    max: usize,
    max_body: usize,
}

impl Lane {
    fn new(max: usize, max_body: usize) -> Self {
        Lane { state: Mutex::new((VecDeque::new(), 0)), max, max_body }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (VecDeque<Request>, usize)> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn busy(&self) -> bool {
        self.lock().1 > 0
    }

    fn submit(ctx: &Arc<Ctx>, lane: fn(&Ctx) -> &Lane, req: Request) {
        {
            let mut s = lane(ctx).lock();
            if s.0.len() >= MAX_QUEUE {
                drop(s);
                let _ = req.respond(Response::from_string(json!({ "error": "Server is busy; try again shortly" }).to_string()).with_status_code(503));
                return;
            }
            s.0.push_back(req);
            if s.1 >= lane(ctx).max {
                return; // a running thread picks it up
            }
            s.1 += 1;
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || loop {
            let next = {
                let mut s = lane(&ctx).lock();
                let next = s.0.pop_front();
                if next.is_none() {
                    s.1 -= 1;
                }
                next
            };
            let Some(req) = next else { return };
            // A panic must not take the thread with it: the lane would count it as running forever.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serve(&ctx, req, lane(&ctx).max_body)));
        });
    }
}

struct Ctx {
    conn: Mutex<Connection>,
    data_dir: PathBuf,
    public_url: Option<String>,
    /// Bumped whenever shared data or membership changes; `wait` requests sleep on it.
    version: Mutex<u64>,
    changed: Condvar,
    waiters: AtomicUsize,
    /// Open `wait` requests per member.
    user_waiters: Mutex<HashMap<String, usize>>,
    members: Lane,
    public: Lane,
    stopped: AtomicBool,
    /// Who is looking at which board/card right now (memory only).
    presence: Mutex<HashMap<String, Presence>>,
    /// Bumped when presence changes; separate from `version` so it doesn't trigger syncs.
    presence_version: AtomicU64,
}

#[derive(Clone)]
struct Presence {
    name: String,
    board: Option<String>,
    card: Option<String>,
    typing: bool,
    at: std::time::Instant,
}

/// Presence older than this is dropped (apps send a heartbeat every ~25 s).
const PRESENCE_TTL: Duration = Duration::from_secs(70);
/// Typing indicators clear on their own after this long.
const TYPING_TTL: Duration = Duration::from_secs(8);

impl Ctx {
    /// The database. A panic while it was held (one bad request) must not make every
    /// later request fail, so a poisoned lock is taken over: SQLite rolls back what
    /// the panicking request left unfinished.
    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn bump(&self) {
        *self.version.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.changed.notify_all();
    }

    fn bump_presence(&self) {
        let _v = self.version.lock().unwrap_or_else(|e| e.into_inner());
        self.presence_version.fetch_add(1, Ordering::SeqCst);
        self.changed.notify_all();
    }

    /// Who's online, as `user` may see it: boards they can't open are left out.
    fn presence_json(&self, user: &User) -> Value {
        if user.status != "active" {
            return json!([]);
        }
        let now = std::time::Instant::now();
        let p = self.presence.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let boards: HashSet<&String> = p.values().filter_map(|x| x.board.as_ref()).collect();
        let visible: HashSet<&String> = {
            let c = self.db();
            boards.into_iter().filter(|b| store::board_access(&c, user, b).is_some()).collect()
        };
        Value::Array(
            p.iter()
                .filter(|(_, x)| now.duration_since(x.at) < PRESENCE_TTL)
                .map(|(uid, x)| {
                    let shown = x.board.as_ref().is_some_and(|b| visible.contains(b));
                    json!({ "uid": uid, "name": x.name, "boardUid": x.board.as_ref().filter(|_| shown), "cardUid": x.card.as_ref().filter(|_| shown),
                        "typing": shown && x.typing && now.duration_since(x.at) < TYPING_TTL })
                })
                .collect(),
        )
    }
}

/// Open (or create) the community database. Returns a one-time owner invite code
/// when the community has no members yet.
pub fn init(cfg: &Config) -> Result<Option<String>, String> {
    let conn = store::open(&cfg.data_dir).map_err(|e| e.to_string())?;
    if store::meta(&conn, "name").is_none() {
        store::set_meta(&conn, "name", cfg.name.as_deref().unwrap_or("Tallystone Community")).map_err(|e| e.to_string())?;
    }
    owner_invite(&conn)
}

fn owner_invite(conn: &Connection) -> Result<Option<String>, String> {
    if store::user_count(conn) > 0 {
        return Ok(None);
    }
    // Reuse a pending owner invite so restarts don't pile up codes.
    if let Some(code) = store::owner_invite_code(conn) {
        let live: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM invites WHERE code_hash = ?1 AND uses_left > 0",
                [store::hash(&code)],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if live > 0 {
            return Ok(Some(code));
        }
    }
    let code = store::create_invite(conn, "owner", 1, None, None).map_err(|e| e.to_string())?;
    store::set_owner_invite_code(conn, &code).map_err(|e| e.to_string())?;
    Ok(Some(code))
}

/// The id tallystone:// links and `tallystone-server connect` use to reach this server
/// (None when peer-to-peer links are off).
pub fn set_peer_id(data_dir: &std::path::Path, id: Option<&str>) -> Result<(), String> {
    let conn = store::open(data_dir).map_err(|e| e.to_string())?;
    match id {
        Some(id) => store::set_meta(&conn, "peerId", id),
        None => conn.execute("DELETE FROM meta WHERE key = 'peerId'", []).map(|_| ()),
    }
    .map_err(|e| e.to_string())
}

/// Community name and member count, for the standalone program's tray menu.
pub fn summary(cfg: &Config) -> Result<(String, i64), String> {
    let conn = store::open(&cfg.data_dir).map_err(|e| e.to_string())?;
    Ok((store::meta(&conn, "name").unwrap_or_default(), store::user_count(&conn)))
}

/// Create an invite from the command line / host app.
pub fn create_invite(cfg: &Config, role: &str, uses: i64, hours: Option<i64>) -> Result<String, String> {
    if store::role_rank(role) < 0 {
        return Err("Role must be owner, admin, member or viewer".into());
    }
    let conn = store::open(&cfg.data_dir).map_err(|e| e.to_string())?;
    store::create_invite(&conn, role, uses, hours, None).map_err(|e| e.to_string())
}

/// Sign the hosting app back in as the community's first owner (it owns the data
/// files, so this grants nothing new). Returns a join-style response, or None if
/// nobody has joined yet.
pub fn host_owner_login(cfg: &Config) -> Result<Option<serde_json::Value>, String> {
    let conn = store::open(&cfg.data_dir).map_err(|e| e.to_string())?;
    let uid: Option<String> = conn
        .query_row("SELECT uid FROM users WHERE role = 'owner' ORDER BY created_at LIMIT 1", [], |r| r.get(0))
        .ok();
    let Some(uid) = uid else { return Ok(None) };
    let token = format!("ts_{}", store::random_hex(32));
    conn.execute("UPDATE users SET token_hash = ?1 WHERE uid = ?2", rusqlite::params![store::hash(&token), uid]).map_err(|e| e.to_string())?;
    let user = store::user(&conn, &uid).ok_or("owner vanished")?;
    let name = store::meta(&conn, "name").unwrap_or_default();
    Ok(Some(serde_json::json!({ "token": token, "user": user, "community": { "name": name }, "renamed": false })))
}

/// Start serving in background threads.
pub fn start(cfg: &Config) -> Result<Running, String> {
    init(cfg)?;
    let conn = store::open(&cfg.data_dir).map_err(|e| e.to_string())?;
    let server = Arc::new(Server::http(&cfg.bind).map_err(|e| format!("Could not listen on {}: {e}", cfg.bind))?);
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
    // Never 0: apps treat 0 as "don't know yet" and wouldn't wait.
    let version = store::meta(&conn, "rev").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).max(1);
    let ctx = Arc::new(Ctx {
        conn: Mutex::new(conn),
        data_dir: cfg.data_dir.clone(),
        public_url: cfg.public_url.clone(),
        version: Mutex::new(version),
        changed: Condvar::new(),
        waiters: AtomicUsize::new(0),
        user_waiters: Mutex::new(HashMap::new()),
        members: Lane::new(MEMBER_THREADS, MAX_BODY),
        public: Lane::new(PUBLIC_THREADS, PUBLIC_BODY),
        stopped: AtomicBool::new(false),
        presence: Mutex::new(HashMap::new()),
        presence_version: AtomicU64::new(1),
    });
    let threads = (0..WORKERS)
        .map(|_| {
            let server = server.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                while !ctx.stopped.load(Ordering::SeqCst) {
                    let Ok(req) = server.recv() else { continue };
                    // Reading a body can take as long as the sender likes, so it never
                    // happens on these threads.
                    let has_body = req.body_length().is_some_and(|n| n > 0) || header(&req, "Transfer-Encoding").is_some();
                    if !has_body && req.url().starts_with("/api/v1/wait") {
                        if ctx.waiters.fetch_add(1, Ordering::SeqCst) >= MAX_WAITERS {
                            ctx.waiters.fetch_sub(1, Ordering::SeqCst);
                            // Apps try again in a few seconds (a 404 would make them think
                            // the server is too old for instant sync).
                            let _ = req.respond(Response::from_string(json!({ "error": "Too many open connections; try again shortly" }).to_string()).with_status_code(429));
                            continue;
                        }
                        // Long-poll on its own thread so it never blocks normal requests.
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wait(&ctx, req)));
                            ctx.waiters.fetch_sub(1, Ordering::SeqCst);
                        });
                    } else if signed_in(&ctx, &req) {
                        Lane::submit(&ctx, |c| &c.members, req);
                    } else if has_body || req.url().starts_with("/api/v1/blobs/") || req.url().starts_with("/ical/") {
                        req.set_body_deadline(std::time::Instant::now() + PUBLIC_BODY_TIME);
                        Lane::submit(&ctx, |c| &c.public, req);
                    } else {
                        serve(&ctx, req, 0);
                    }
                }
            })
        })
        .collect();
    extras::digest_loop(ctx.clone());
    owner::backup_loop(ctx.clone());
    owner::mark_started(port);
    Ok(Running { server, ctx, threads, port })
}

// ---------------------------------------------------------------------------
// HTTP handling

struct Reply {
    status: u16,
    body: String,
    ctype: &'static str,
}

const JSON: &str = "application/json";
const HTML: &str = "text/html; charset=utf-8";
const ICS: &str = "text/calendar; charset=utf-8";

fn ok(v: Value) -> Reply {
    Reply { status: 200, body: v.to_string(), ctype: JSON }
}
fn err(status: u16, msg: &str) -> Reply {
    Reply { status, body: json!({ "error": msg }).to_string(), ctype: JSON }
}

fn header(req: &Request, name: &str) -> Option<String> {
    req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str().to_string())
}

fn base_url(ctx: &Ctx, req: &Request) -> String {
    if let Some(u) = &ctx.public_url {
        return u.trim_end_matches('/').to_string();
    }
    let host = header(req, "Host").unwrap_or_else(|| "localhost".into());
    let proto = header(req, "X-Forwarded-Proto").unwrap_or_else(|| "http".into());
    format!("{proto}://{host}")
}

/// Whether the request carries an active member's token. Only decides who handles it.
fn signed_in(ctx: &Ctx, req: &Request) -> bool {
    let Some(token) = header(req, "Authorization").and_then(|h| h.strip_prefix("Bearer ").map(|t| t.trim().to_string())) else { return false };
    let c = ctx.db();
    store::active_token(&c, &token) || ext::valid_key(&c, &token)
}

fn serve(ctx: &Ctx, req: Request, max_body: usize) {
    if req.url().starts_with("/api/v1/blobs/") {
        blob(ctx, req);
    } else {
        handle(ctx, req, max_body);
    }
}

fn handle(ctx: &Ctx, mut req: Request, max_body: usize) {
    let method = req.method().clone();
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").trim_end_matches('/').to_string();
    let mut body = String::new();
    let too_big = req.body_length().is_some_and(|n| n > max_body);
    let reply = if too_big || req.as_reader().take(max_body as u64 + 1).read_to_string(&mut body).is_err() || body.len() > max_body {
        err(413, "Request body is too large or not valid UTF-8")
    } else {
        let before = rev_now(ctx);
        let reply = route(ctx, &req, &method, &path, &body);
        // Wake waiting members when shared data changed, or after membership/profile edits.
        let wrote = method != Method::Get && reply.status < 300;
        if (wrote && !path.ends_with("/sync") && !path.ends_with("/presence") && !path.ends_with("/mcp")) || rev_now(ctx) != before {
            ctx.bump();
        }
        reply
    };
    let ctype = reply.ctype;
    let mut resp = Response::from_string(reply.body)
        .with_status_code(reply.status)
        .with_header(Header::from_bytes("Content-Type", ctype).unwrap())
        .with_header(Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap());
    // The server API can be called from web pages: it uses keys, never cookies.
    if path.starts_with(ext::BASE) {
        for (k, v) in [
            ("Access-Control-Allow-Origin", "*"),
            ("Access-Control-Allow-Methods", "GET, POST, PATCH, DELETE, OPTIONS"),
            ("Access-Control-Allow-Headers", "Authorization, Content-Type, X-Api-Key, MCP-Protocol-Version, Mcp-Method, Mcp-Name"),
            ("Access-Control-Max-Age", "600"),
        ] {
            resp.add_header(Header::from_bytes(k, v).unwrap());
        }
    }
    let _ = req.respond(resp);
}

/// Largest shared file (attachment or wallpaper).
const MAX_BLOB: usize = 25 * 1024 * 1024;

/// `GET/HEAD/PUT /api/v1/blobs/{sha256}`: content-addressed files for shared boards.
/// Uploads must hash to their name, so a member can't overwrite someone else's file.
fn blob(ctx: &Ctx, mut req: Request) {
    let hash = req.url().trim_start_matches("/api/v1/blobs/").split('?').next().unwrap_or("").to_lowercase();
    let nosniff = || Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap();
    let send = |req: Request, r: Reply| {
        let resp = Response::from_string(r.body).with_status_code(r.status).with_header(Header::from_bytes("Content-Type", "application/json").unwrap()).with_header(nosniff());
        let _ = req.respond(resp);
    };
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return send(req, err(400, "Invalid file id"));
    }
    let user = auth(&ctx.db(), &req);
    let user = match user {
        Ok(u) => u,
        Err(e) => return send(req, e),
    };
    let dir = ctx.data_dir.join("blobs");
    let path = dir.join(&hash);
    match req.method() {
        // Only files used on a board the member can open (or that they uploaded).
        Method::Get | Method::Head if !store::blob_visible(&ctx.db(), &user, &hash) => send(req, err(404, "File not found")),
        Method::Get | Method::Head => match std::fs::File::open(&path) {
            Ok(f) => {
                let head = *req.method() == Method::Head;
                let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                if head {
                    let _ = req.respond(Response::empty(200).with_header(Header::from_bytes("Content-Length", len.to_string()).unwrap()));
                } else {
                    let resp = Response::from_file(f).with_header(Header::from_bytes("Content-Type", "application/octet-stream").unwrap()).with_header(nosniff());
                    let _ = req.respond(resp);
                }
            }
            Err(_) => send(req, err(404, "File not found")),
        },
        Method::Put => {
            if store::role_rank(&user.role) < 1 {
                return send(req, err(403, "Viewers cannot upload files"));
            }
            if req.body_length().is_some_and(|n| n > MAX_BLOB) {
                return send(req, err(413, "File is larger than 25 MB"));
            }
            let mut bytes = Vec::new();
            if req.as_reader().take(MAX_BLOB as u64 + 1).read_to_end(&mut bytes).is_err() || bytes.len() > MAX_BLOB {
                return send(req, err(413, "File is larger than 25 MB"));
            }
            use sha2::Digest;
            let got = format!("{:x}", sha2::Sha256::digest(&bytes));
            if got != hash {
                return send(req, err(400, "File content doesn't match its id"));
            }
            if !path.exists() {
                let room = store::reserve_file(&ctx.db(), &user, &hash, bytes.len() as i64);
                if let Err(e) = room {
                    return send(req, err(507, &e));
                }
                let tmp = dir.join(format!("{hash}.part"));
                if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&tmp, &bytes)).and_then(|_| std::fs::rename(&tmp, &path)).is_err() {
                    let _ = ctx.db().execute("DELETE FROM files WHERE hash = ?1", [&hash]);
                    return send(req, err(500, "Could not store the file"));
                }
            }
            send(req, ok(json!({ "ok": true, "size": bytes.len() })))
        }
        _ => send(req, err(405, "Method not allowed")),
    }
}

fn rev_now(ctx: &Ctx) -> i64 {
    store::meta(&ctx.db(), "rev").and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// `GET /api/v1/wait?since=N`: returns as soon as the community changes after
/// version N (or after WAIT_SECS with the same version), so apps sync instantly.
fn wait(ctx: &Ctx, req: Request) {
    let param = |name: &str| -> Option<u64> {
        req.url().split_once('?').and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix(name).and_then(|v| v.strip_prefix('=')))).and_then(|v| v.parse().ok())
    };
    let since: u64 = param("since").unwrap_or(0);
    // Apps that know about presence pass p=; older apps only wake on data changes.
    let psince: Option<u64> = param("p");
    // Members waiting for approval wait too, so they hear the moment they're let in.
    let authed = auth_any(&ctx.db(), &req);
    let reply = match authed {
        Err(e) => e,
        Ok(user) => match WaitSlot::take(ctx, &user.uid) {
            None => err(429, "Too many open connections for one member; try again shortly"),
            Some(_slot) => {
                let mut v = ctx.version.lock().unwrap_or_else(|e| e.into_inner());
                let deadline = std::time::Instant::now() + Duration::from_secs(WAIT_SECS);
                let same_p = || psince.is_none_or(|p| p == ctx.presence_version.load(Ordering::SeqCst));
                while *v == since && since != 0 && same_p() && !ctx.stopped.load(Ordering::SeqCst) {
                    let left = deadline.saturating_duration_since(std::time::Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    v = ctx.changed.wait_timeout(v, left).unwrap_or_else(|e| e.into_inner()).0;
                }
                let version = *v;
                drop(v);
                ok(json!({ "version": version, "presenceVersion": ctx.presence_version.load(Ordering::SeqCst), "presence": ctx.presence_json(&user) }))
            }
        },
    };
    let resp = Response::from_string(reply.body)
        .with_status_code(reply.status)
        .with_header(Header::from_bytes("Content-Type", "application/json").unwrap());
    let _ = req.respond(resp);
}

/// One member's open `wait` request; gives the slot back when dropped.
struct WaitSlot<'a> {
    ctx: &'a Ctx,
    uid: String,
}

impl<'a> WaitSlot<'a> {
    fn take(ctx: &'a Ctx, uid: &str) -> Option<Self> {
        let mut m = ctx.user_waiters.lock().unwrap_or_else(|e| e.into_inner());
        let n = m.entry(uid.to_string()).or_insert(0);
        if *n >= MAX_WAITERS_PER_USER {
            return None;
        }
        *n += 1;
        Some(WaitSlot { ctx, uid: uid.to_string() })
    }
}

impl Drop for WaitSlot<'_> {
    fn drop(&mut self) {
        let mut m = self.ctx.user_waiters.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = m.get_mut(&self.uid) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.uid);
            }
        }
    }
}

/// Signed-in member (pending members are refused until approved).
fn auth(conn: &Connection, req: &Request) -> Result<User, Reply> {
    let u = auth_any(conn, req)?;
    if u.status == "pending" {
        return Err(err(403, "Waiting for an admin to approve your request to join."));
    }
    Ok(u)
}

/// Any token holder, including members waiting for approval.
fn auth_any(conn: &Connection, req: &Request) -> Result<User, Reply> {
    let token = header(req, "Authorization")
        .and_then(|h| h.strip_prefix("Bearer ").map(|t| t.trim().to_string()))
        .ok_or_else(|| err(401, "Missing access token"))?;
    if token.starts_with(store::PHONE_PREFIX) {
        // Phone sign-ins only do what the phone page needs.
        let path = req.url().split('?').next().unwrap_or("").trim_end_matches('/');
        let allowed = matches!((req.method(), path), (Method::Get, "/api/v1/me" | "/api/v1/wait") | (Method::Post, "/api/v1/sync"));
        if !allowed {
            return Err(err(403, "Not available from the phone page"));
        }
        return store::user_by_phone_token(conn, &token).ok_or_else(|| err(401, "This phone was signed out. Get a new phone link in Tallystone on your computer."));
    }
    store::user_by_token(conn, &token).ok_or_else(|| err(401, "Access token is not valid. You may have been removed from the community."))
}

fn from_phone(req: &Request) -> bool {
    header(req, "Authorization").is_some_and(|h| h.trim_start_matches("Bearer ").trim().starts_with(store::PHONE_PREFIX))
}

fn admin(conn: &Connection, req: &Request) -> Result<User, Reply> {
    let u = auth(conn, req)?;
    if store::role_rank(&u.role) < 2 {
        return Err(err(403, "Only admins can do that"));
    }
    Ok(u)
}

fn parse<T: for<'de> Deserialize<'de>>(body: &str) -> Result<T, Reply> {
    serde_json::from_str(body).map_err(|e| err(400, &format!("Invalid request: {e}")))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn page(title: &str, inner: &str) -> Reply {
    let body = format!(
        "<!doctype html><html><head><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'>\
         <title>{t}</title><style>body{{background:#111;color:#e6e6e6;font:15px/1.5 system-ui,sans-serif;display:flex;\
         justify-content:center;padding:12vh 20px}}main{{max-width:520px}}h1{{font-size:20px;margin:0 0 8px}}\
         p{{color:#a3a3a3}}code{{display:block;background:#1c1c1c;border:1px solid #2e2e2e;border-radius:8px;padding:10px 12px;\
         color:#fafafa;word-break:break-all;margin:12px 0}}ol{{color:#a3a3a3;padding-left:20px}}</style></head>\
         <body><main>{inner}</main></body></html>",
        t = esc(title)
    );
    Reply { status: 200, body, ctype: HTML }
}

#[derive(Deserialize)]
struct AccessMember {
    uid: String,
    role: String,
}

#[derive(Deserialize)]
struct AccessReq {
    access: String,
    #[serde(default)]
    members: Vec<AccessMember>,
    /// `[{uid, role}]`; left out by older apps, which keeps the board's teams.
    #[serde(default)]
    teams: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsReq {
    require_approval: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PresenceReq {
    #[serde(default)]
    board_uid: Option<String>,
    #[serde(default)]
    card_uid: Option<String>,
    #[serde(default)]
    typing: bool,
    /// The app is closing or idle.
    #[serde(default)]
    away: bool,
}

#[derive(Deserialize)]
struct JoinReq {
    invite: String,
    name: String,
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    bio: Option<String>,
}

#[derive(Deserialize)]
struct InviteReq {
    role: String,
    #[serde(default)]
    uses: Option<i64>,
    #[serde(default)]
    hours: Option<i64>,
}

#[derive(Deserialize)]
struct RoleReq {
    role: String,
}

#[derive(Deserialize)]
struct ProfileReq {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    bio: Option<String>,
    /// Address for the daily email digest ("" to stop).
    #[serde(default)]
    email: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangeIn {
    kind: String,
    uid: String,
    board_uid: String,
    #[serde(default)]
    data: Value,
    updated_at: i64,
    #[serde(default)]
    deleted: bool,
}

#[derive(Deserialize)]
struct SyncReq {
    /// board uid -> last revision the client has seen
    #[serde(default)]
    boards: std::collections::HashMap<String, i64>,
    #[serde(default)]
    changes: Vec<ChangeIn>,
}

fn route(ctx: &Ctx, req: &Request, method: &Method, path: &str, body: &str) -> Reply {
    let conn = ctx.db();
    let conn = &*conn;
    let seg: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if let Some(r) = ext::route(conn, req, method, &seg, body, &base_url(ctx, req)) {
        return r.unwrap_or_else(|e| e);
    }
    if let Some(r) = extras::route(ctx, conn, req, method, &seg, body) {
        return r.unwrap_or_else(|e| e);
    }
    if let Some(r) = owner::route(ctx, conn, req, method, &seg, body) {
        return r.unwrap_or_else(|e| e);
    }
    if let Some(r) = teams::route(ctx, conn, req, method, &seg, body) {
        return r.unwrap_or_else(|e| e);
    }
    let result: Result<Reply, Reply> = (|| {
        match (method, seg.as_slice()) {
            (Method::Get, []) => {
                let name = store::community_name(conn);
                Ok(page(&name, &format!(
                    "<h1>{}</h1><p>This is a Tallystone community server (v{VERSION}). Members connect to it from the Tallystone desktop app with an invite link.</p>",
                    esc(&name)
                )))
            }
            (Method::Get, ["join", code]) => {
                let name = store::community_name(conn);
                let link = format!("{}/join/{}", base_url(ctx, req), code);
                Ok(page(&format!("Join {name}"), &format!(
                    "<h1>Join {}</h1><p>You've been invited to a Tallystone community.</p>\
                     <ol><li>Open Tallystone on your computer.</li><li>Go to <b>Settings → Community</b>.</li>\
                     <li>Paste this invite link and choose a display name.</li></ol><code>{}</code>",
                    esc(&name), esc(&link)
                )))
            }
            (Method::Get, ["api", "v1", "info"]) => Ok(ok(json!({
                "name": store::community_name(conn),
                "version": VERSION,
                "members": store::user_count(conn),
            }))),
            (Method::Post, ["api", "v1", "join"]) => {
                let r: JoinReq = parse(body)?;
                let color = r.color.unwrap_or_else(|| "sky".into());
                let profile = store::Profile {
                    device: r.device.as_deref().unwrap_or(""),
                    name: &r.name,
                    color: &color,
                    avatar: r.avatar.as_deref().unwrap_or(""),
                    bio: r.bio.as_deref().unwrap_or(""),
                };
                let (user, token, renamed) = store::redeem(conn, &r.invite, &profile).map_err(|e| err(400, &e))?;
                let pending = user.status == "pending";
                Ok(ok(json!({ "token": token, "user": user, "renamed": renamed, "pending": pending, "community": { "name": store::community_name(conn), "version": VERSION } })))
            }
            (Method::Post, ["api", "v1", "me", "phone"]) => {
                let u = auth(conn, req)?;
                Ok(ok(json!({ "code": store::create_phone_code(conn, &u.uid).map_err(db)? })))
            }
            (Method::Delete, ["api", "v1", "me", "phone"]) => {
                let u = auth(conn, req)?;
                conn.execute("DELETE FROM phone_tokens WHERE user_uid = ?1", [&u.uid]).map_err(db)?;
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Post, ["api", "v1", "phone"]) => {
                let r: Value = parse(body)?;
                let token = store::redeem_phone_code(conn, r["code"].as_str().unwrap_or("")).map_err(db)?;
                let token = token.ok_or_else(|| err(400, "This phone link was already used or has expired. Copy a new one in Tallystone on your computer."))?;
                Ok(ok(json!({ "token": token })))
            }
            (Method::Get, ["api", "v1", "me"]) => {
                let u = auth_any(conn, req)?;
                let email: String = conn.query_row("SELECT email FROM users WHERE uid = ?1", [&u.uid], |r| r.get(0)).unwrap_or_default();
                Ok(ok(json!({ "user": u, "email": email, "community": { "name": store::community_name(conn), "version": VERSION } })))
            }
            (Method::Patch, ["api", "v1", "me"]) => {
                let u = auth(conn, req)?;
                let r: ProfileReq = parse(body)?;
                if let Some(n) = r.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    let n = store::clean_name(n);
                    if store::name_taken(conn, &n, Some(&u.uid)) {
                        return Err(err(409, "Someone in this community already uses that name"));
                    }
                    conn.execute("UPDATE users SET name = ?1 WHERE uid = ?2", [&n, &u.uid]).map_err(db)?;
                }
                if let Some(c) = r.color.as_deref().filter(|c| c.len() <= 20) {
                    conn.execute("UPDATE users SET color = ?1 WHERE uid = ?2", [c, &u.uid]).map_err(db)?;
                }
                if let Some(e) = r.email.as_deref().map(str::trim) {
                    if !e.is_empty() && (!e.contains('@') || e.len() > 200 || e.contains(char::is_whitespace)) {
                        return Err(err(400, "That doesn't look like an email address"));
                    }
                    conn.execute("UPDATE users SET email = ?1 WHERE uid = ?2", [e, &u.uid]).map_err(db)?;
                }
                if let Some(b) = r.bio.as_deref() {
                    let b: String = b.chars().take(160).collect();
                    conn.execute("UPDATE users SET bio = ?1 WHERE uid = ?2", [&b, &u.uid]).map_err(db)?;
                }
                if let Some(a) = r.avatar.as_deref() {
                    if !store::valid_avatar(a) {
                        return Err(err(400, "Profile pictures must be an image under 300 KB"));
                    }
                    conn.execute(
                        "UPDATE users SET avatar = ?1, avatar_rev = ?2 WHERE uid = ?3",
                        rusqlite::params![a, if a.is_empty() { 0 } else { store::now() }, u.uid],
                    )
                    .map_err(db)?;
                }
                Ok(ok(json!({ "user": store::user(conn, &u.uid) })))
            }
            (Method::Patch, ["api", "v1", "community"]) => {
                let u = auth(conn, req)?;
                if u.role != "owner" {
                    return Err(err(403, "Only owners can rename the community"));
                }
                let r: ProfileReq = parse(body)?;
                let name = r.name.unwrap_or_default();
                let name = name.trim();
                if name.is_empty() {
                    return Err(err(400, "Name is required"));
                }
                store::set_meta(conn, "name", name).map_err(db)?;
                store::log(conn, &u, "renamed the community", name, "");
                Ok(ok(json!({ "name": name })))
            }
            (Method::Get, ["api", "v1", "avatars", uid]) => {
                auth(conn, req)?;
                let a: Option<(String, i64)> = conn
                    .query_row("SELECT avatar, avatar_rev FROM users WHERE uid = ?1", [uid], |r| Ok((r.get(0)?, r.get(1)?)))
                    .ok();
                let (avatar, rev) = a.ok_or_else(|| err(404, "Member not found"))?;
                Ok(ok(json!({ "avatar": avatar, "avatarRev": rev })))
            }
            (Method::Post, ["api", "v1", "presence"]) => {
                let u = auth(conn, req)?;
                let r: PresenceReq = parse(body)?;
                let clean = |v: Option<String>| v.filter(|s| !s.is_empty() && s.len() <= 64);
                let next = Presence { name: u.name.clone(), board: clean(r.board_uid), card: clean(r.card_uid), typing: r.typing, at: std::time::Instant::now() };
                let changed = {
                    let mut p = ctx.presence.lock().unwrap_or_else(|e| e.into_inner());
                    let now = std::time::Instant::now();
                    let before = p.len();
                    p.retain(|_, x| now.duration_since(x.at) < PRESENCE_TTL);
                    let expired = p.len() != before;
                    let same = p.get(&u.uid).is_some_and(|x| x.board == next.board && x.card == next.card && x.typing == next.typing && !next.typing);
                    if r.away {
                        p.remove(&u.uid).is_some() || expired
                    } else {
                        p.insert(u.uid.clone(), next);
                        !same || expired
                    }
                };
                if changed {
                    ctx.bump_presence();
                }
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Get, ["api", "v1", "activity"]) => {
                let u = auth(conn, req)?;
                Ok(ok(json!({ "activity": store::activity(conn, &u, 80).map_err(db)? })))
            }
            (Method::Get, ["api", "v1", "members"]) => {
                auth(conn, req)?;
                Ok(ok(json!({ "members": store::users(conn).map_err(db)? })))
            }
            (Method::Patch, ["api", "v1", "members", uid]) => {
                let u = auth(conn, req)?;
                let r: RoleReq = parse(body)?;
                let target = store::user(conn, uid).ok_or_else(|| err(404, "Member not found"))?;
                let (mine, theirs, new) = (store::role_rank(&u.role), store::role_rank(&target.role), store::role_rank(&r.role));
                if new < 0 {
                    return Err(err(400, "Role must be owner, admin, member or viewer"));
                }
                if mine < 2 || theirs > mine || new > mine {
                    return Err(err(403, "You can't change this member's role"));
                }
                if target.role == "owner" && r.role != "owner" && store::owner_count(conn) <= 1 {
                    return Err(err(400, "A community needs at least one owner"));
                }
                conn.execute("UPDATE users SET role = ?1 WHERE uid = ?2", [&r.role, &target.uid]).map_err(db)?;
                if r.role != "owner" {
                    // Only owners hold API keys; a former owner's keys end with their role.
                    ext::drop_keys_of(conn, &target.uid).map_err(db)?;
                }
                store::log(conn, &u, "changed role", &target.name, &format!("{} → {}", target.role, r.role));
                Ok(ok(json!({ "member": store::user(conn, uid) })))
            }
            (Method::Delete, ["api", "v1", "members", uid]) => {
                let u = auth(conn, req)?;
                let target = store::user(conn, uid).ok_or_else(|| err(404, "Member not found"))?;
                let leaving = target.uid == u.uid;
                if !leaving && (store::role_rank(&u.role) < 2 || store::role_rank(&target.role) > store::role_rank(&u.role)) {
                    return Err(err(403, "You can't remove this member"));
                }
                if target.role == "owner" && store::owner_count(conn) <= 1 {
                    return Err(err(400, "The last owner can't leave. Make someone else an owner first."));
                }
                conn.execute("DELETE FROM users WHERE uid = ?1", [&target.uid]).map_err(db)?;
                conn.execute("DELETE FROM board_members WHERE user_uid = ?1", [&target.uid]).map_err(db)?;
                conn.execute("DELETE FROM team_members WHERE user_uid = ?1", [&target.uid]).map_err(db)?;
                ext::drop_keys_of(conn, &target.uid).map_err(db)?;
                if !leaving {
                    store::log(conn, &u, "removed member", &target.name, "");
                }
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Post, ["api", "v1", "members", uid, "ban"]) => {
                let u = auth(conn, req)?;
                let target = store::user(conn, uid).ok_or_else(|| err(404, "Member not found"))?;
                if target.uid == u.uid {
                    return Err(err(400, "You can't ban yourself"));
                }
                if store::role_rank(&u.role) < 2 || store::role_rank(&target.role) > store::role_rank(&u.role) {
                    return Err(err(403, "You can't ban this member"));
                }
                if target.role == "owner" && store::owner_count(conn) <= 1 {
                    return Err(err(400, "The last owner can't be banned"));
                }
                store::ban(conn, &target.uid, &u.uid).map_err(db)?;
                store::log(conn, &u, "banned member", &target.name, "");
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Get, ["api", "v1", "bans"]) => {
                let u = auth(conn, req)?;
                if store::role_rank(&u.role) < 2 {
                    return Err(err(403, "Only admins can view bans"));
                }
                Ok(ok(json!({ "bans": store::bans(conn).map_err(db)? })))
            }
            (Method::Delete, ["api", "v1", "bans", id]) => {
                let u = auth(conn, req)?;
                if store::role_rank(&u.role) < 2 {
                    return Err(err(403, "Only admins can lift bans"));
                }
                let id: i64 = id.parse().map_err(|_| err(400, "Invalid ban id"))?;
                let name: String = conn.query_row("SELECT name FROM bans WHERE id = ?1", [id], |r| r.get(0)).unwrap_or_default();
                conn.execute("DELETE FROM bans WHERE id = ?1", [id]).map_err(db)?;
                store::log(conn, &u, "lifted ban", &name, "");
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Get, ["api", "v1", "invites"]) => {
                let u = auth(conn, req)?;
                if store::role_rank(&u.role) < 2 {
                    return Err(err(403, "Only admins can view invites"));
                }
                Ok(ok(json!({ "invites": store::invites(conn).map_err(db)? })))
            }
            (Method::Post, ["api", "v1", "invites"]) => {
                let u = auth(conn, req)?;
                let r: InviteReq = parse(body)?;
                let (mine, want) = (store::role_rank(&u.role), store::role_rank(&r.role));
                if want < 0 {
                    return Err(err(400, "Role must be owner, admin, member or viewer"));
                }
                if mine < 2 || want > mine {
                    return Err(err(403, "You can't create invites for this role"));
                }
                let uses = r.uses.unwrap_or(1).clamp(1, 1000);
                let code = store::create_invite(conn, &r.role, uses, r.hours.or(Some(72)), Some(&u.uid)).map_err(db)?;
                store::log(conn, &u, "created invite", &r.role, &format!("{uses} use{}", if uses == 1 { "" } else { "s" }));
                Ok(ok(json!({ "code": code, "link": format!("{}/join/{}", base_url(ctx, req), code) })))
            }
            (Method::Delete, ["api", "v1", "invites", id]) => {
                let u = auth(conn, req)?;
                if store::role_rank(&u.role) < 2 {
                    return Err(err(403, "Only admins can revoke invites"));
                }
                let id: i64 = id.parse().map_err(|_| err(400, "Invalid invite id"))?;
                conn.execute("DELETE FROM invites WHERE id = ?1", [id]).map_err(db)?;
                store::log(conn, &u, "revoked invite", "", "");
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Get, ["api", "v1", "boards"]) => {
                let u = auth(conn, req)?;
                Ok(ok(json!({ "boards": store::boards_for(conn, &u).map_err(db)? })))
            }
            (Method::Get, ["api", "v1", "boards", uid, "access"]) => {
                let u = auth(conn, req)?;
                if store::board_access(conn, &u, uid).is_none() {
                    return Err(err(404, "Board not found"));
                }
                let (access, members) = store::board_access_list(conn, uid).map_err(|_| err(404, "Board not found"))?;
                let creator: Option<String> = conn.query_row("SELECT created_by FROM boards WHERE uid = ?1", [uid], |r| r.get(0)).ok().flatten();
                let can_manage = store::role_rank(&u.role) >= 2 || creator.as_deref() == Some(u.uid.as_str());
                let teams = teams::board_teams(conn, uid).map_err(db)?;
                Ok(ok(json!({ "access": access, "members": members, "teams": teams, "createdBy": creator, "canManage": can_manage })))
            }
            (Method::Put, ["api", "v1", "boards", uid, "access"]) => {
                let u = auth(conn, req)?;
                let r: AccessReq = parse(body)?;
                let (creator, name): (Option<String>, String) = conn
                    .query_row("SELECT created_by, name FROM boards WHERE uid = ?1 AND deleted = 0", [uid], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(|_| err(404, "Board not found"))?;
                if store::role_rank(&u.role) < 2 && creator.as_deref() != Some(u.uid.as_str()) {
                    return Err(err(403, "Only admins or the board's owner can change who has access"));
                }
                if !["everyone", "restricted"].contains(&r.access.as_str()) {
                    return Err(err(400, "Access must be everyone or restricted"));
                }
                let mut members = Vec::new();
                for m in r.members {
                    if !["editor", "viewer"].contains(&m.role.as_str()) || store::user(conn, &m.uid).is_none() {
                        return Err(err(400, "Each person needs the editor or viewer role"));
                    }
                    members.push((m.uid, m.role));
                }
                let team_list = match &r.teams {
                    Some(t) => Some(teams::parse_board_teams(conn, t)?),
                    None => None,
                };
                store::set_board_access(conn, uid, &r.access, &members).map_err(db)?;
                if let Some(t) = &team_list {
                    teams::set_board_teams(conn, uid, t).map_err(db)?;
                }
                let n_teams = teams::board_teams(conn, uid).map(|t| t.len()).unwrap_or(0);
                let summary = if r.access == "everyone" {
                    "everyone".to_string()
                } else if n_teams > 0 {
                    format!("{}, {}", teams::count(n_teams, "team", "teams"), teams::count(members.len(), "person", "people"))
                } else {
                    format!("{} people", members.len())
                };
                store::log(conn, &u, "changed board access", &name, &summary);
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Get, ["api", "v1", "modlog"]) => {
                admin(conn, req)?;
                Ok(ok(json!({ "log": store::mod_log(conn, 200).map_err(db)? })))
            }
            (Method::Get, ["api", "v1", "settings"]) => {
                admin(conn, req)?;
                Ok(ok(json!({ "requireApproval": store::meta(conn, "requireApproval").as_deref() == Some("1") })))
            }
            (Method::Patch, ["api", "v1", "settings"]) => {
                let u = admin(conn, req)?;
                let r: SettingsReq = parse(body)?;
                if let Some(v) = r.require_approval {
                    store::set_meta(conn, "requireApproval", if v { "1" } else { "0" }).map_err(db)?;
                    store::log(conn, &u, if v { "turned on join approval" } else { "turned off join approval" }, "", "");
                }
                Ok(ok(json!({ "requireApproval": store::meta(conn, "requireApproval").as_deref() == Some("1") })))
            }
            (Method::Get, ["api", "v1", "pending"]) => {
                admin(conn, req)?;
                Ok(ok(json!({ "pending": store::pending_users(conn).map_err(db)? })))
            }
            (Method::Post, ["api", "v1", "pending", uid, "approve"]) => {
                let u = admin(conn, req)?;
                let target = store::user(conn, uid).filter(|t| t.status == "pending").ok_or_else(|| err(404, "No pending request from that person"))?;
                conn.execute("UPDATE users SET status = 'active' WHERE uid = ?1", [uid]).map_err(db)?;
                store::log(conn, &u, "approved join", &target.name, &target.role);
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Post, ["api", "v1", "pending", uid, "deny"]) => {
                let u = admin(conn, req)?;
                let target = store::user(conn, uid).filter(|t| t.status == "pending").ok_or_else(|| err(404, "No pending request from that person"))?;
                conn.execute("DELETE FROM users WHERE uid = ?1", [uid]).map_err(db)?;
                store::log(conn, &u, "denied join", &target.name, "");
                Ok(ok(json!({ "ok": true })))
            }
            (Method::Post, ["api", "v1", "sync"]) => {
                let u = auth(conn, req)?;
                let r: SyncReq = parse(body)?;
                if r.changes.len() > MAX_SYNC_CHANGES {
                    return Err(err(413, &format!("Send at most {MAX_SYNC_CHANGES} changes at a time")));
                }
                if from_phone(req) && r.changes.iter().any(|c| c.kind != "card" || c.deleted) {
                    return Err(err(403, "The phone page can only add and edit cards"));
                }
                sync(conn, &u, r)
            }
            _ => Err(err(404, "Not found")),
        }
    })();
    result.unwrap_or_else(|e| e)
}

/// Database errors are logged here; their text (table names, SQL) isn't sent out.
fn db(e: rusqlite::Error) -> Reply {
    eprintln!("database error: {e}");
    err(500, "Database error. The server's log has the details.")
}

fn sync(conn: &Connection, user: &User, r: SyncReq) -> Result<Reply, Reply> {
    let mut results = Vec::with_capacity(r.changes.len());
    let mut stale = Vec::new();
    let tx = conn.unchecked_transaction().map_err(db)?;
    let full = !r.changes.is_empty() && store::storage_full(conn, 0);
    for c in r.changes {
        let mut ch = Change { kind: c.kind, uid: c.uid, board_uid: c.board_uid, data: c.data, updated_at: c.updated_at, deleted: c.deleted };
        // Clients may not know the board of an item they deleted; use the server's copy.
        if ch.deleted && ch.board_uid.is_empty() {
            match store::entity(&tx, &ch.kind, &ch.uid) {
                Some(e) => ch.board_uid = e.board_uid,
                None => {
                    results.push(json!({ "kind": ch.kind, "uid": ch.uid, "ok": true, "rev": 0 }));
                    continue;
                }
            }
        }
        if full && !ch.deleted {
            results.push(json!({ "kind": ch.kind, "uid": ch.uid, "ok": false, "error": store::FULL }));
            continue;
        }
        let res = match store::apply(&tx, user, &ch).map_err(db)? {
            Outcome::Accepted(rev) => json!({ "kind": ch.kind, "uid": ch.uid, "ok": true, "rev": rev }),
            Outcome::Stale(e) => {
                stale.push(e);
                json!({ "kind": ch.kind, "uid": ch.uid, "ok": false, "error": "stale" })
            }
            Outcome::Rejected(msg) => json!({ "kind": ch.kind, "uid": ch.uid, "ok": false, "error": msg }),
        };
        results.push(res);
    }
    tx.commit().map_err(db)?;

    let mut boards = serde_json::Map::new();
    let mut changes: Vec<store::Entity> = stale;
    let mut more = false;
    let mut revoked = Vec::new();
    let mut access = serde_json::Map::new();
    for (uid, since) in r.boards {
        if !store::valid_uid(&uid) {
            continue;
        }
        match store::board_access(conn, user, &uid) {
            None => {
                // Tell the app to stop syncing a board it can no longer see (if the board exists).
                let exists: bool = conn.query_row("SELECT COUNT(*) > 0 FROM boards WHERE uid = ?1 AND deleted = 0", [&uid], |r| r.get(0)).unwrap_or(false);
                if exists {
                    revoked.push(uid);
                }
                continue;
            }
            Some(a) => {
                access.insert(uid.clone(), json!(a));
            }
        }
        let items = store::pull(conn, &uid, since).map_err(db)?;
        if items.len() as i64 >= store::PULL_LIMIT {
            more = true;
        }
        let cursor = items.last().map(|e| e.rev).unwrap_or(since);
        boards.insert(uid, json!(cursor));
        changes.extend(items);
    }
    Ok(ok(json!({
        "results": results,
        "boards": boards,
        "changes": changes,
        "more": more,
        "revoked": revoked,
        "access": access,
        "members": store::users(conn).map_err(db)?,
        "me": store::user(conn, &user.uid),
        // Every shared board, so apps can add new ones automatically.
        "shared": store::boards_for(conn, user).map_err(db)?.into_iter().map(|b| json!({ "uid": b.uid, "name": b.name })).collect::<Vec<_>>(),
        "community": { "name": store::community_name(conn), "version": VERSION },
        // Join requests waiting for approval, for the people who can approve them.
        "pending": if store::role_rank(&user.role) >= 2 { json!(store::pending_users(conn).map_err(db)?) } else { Value::Null },
    })))
}
