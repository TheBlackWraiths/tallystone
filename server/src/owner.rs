//! The server owner's panel: server settings, restart, updates, backups and data.
//!
//! Only the community's owner (the first person to join) can use these routes.
//! Some actions (restart, restore, updates) only make sense for the standalone
//! program; the copy embedded in the app reports `standalone: false`.

use super::{auth, db, err, ok, store, Ctx, Reply};
use base64::Engine;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tiny_http::{Method, Request};

static STANDALONE: AtomicBool = AtomicBool::new(false);
static RESTART: AtomicBool = AtomicBool::new(false);
static CHECK_UPDATE: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicU64 = AtomicU64::new(0);
static PORT: AtomicU64 = AtomicU64::new(0);
/// Automatic updates were turned off on the command line (overrides the setting).
static NO_AUTO_UPDATE_FLAG: AtomicBool = AtomicBool::new(false);
static UPDATE: Mutex<Option<Value>> = Mutex::new(None);

/// Called by the standalone program so the panel offers restart and updates.
/// `no_auto_update_flag`: started with `--no-auto-update`.
pub fn set_standalone(no_auto_update_flag: bool) {
    STANDALONE.store(true, Ordering::SeqCst);
    NO_AUTO_UPDATE_FLAG.store(no_auto_update_flag, Ordering::SeqCst);
}

/// True once after the owner asked for a restart.
pub fn take_restart() -> bool {
    RESTART.swap(false, Ordering::SeqCst)
}

/// True once after the owner asked to check for updates now.
pub fn take_update_check() -> bool {
    CHECK_UPDATE.swap(false, Ordering::SeqCst)
}

/// What the updater last did, shown in the panel.
pub fn set_update_status(v: Value) {
    *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
}

pub(crate) fn mark_started(port: u16) {
    STARTED.store((store::now() / 1000) as u64, Ordering::SeqCst);
    PORT.store(port as u64, Ordering::SeqCst);
}

/// Server settings the owner can change. Stored in the database so they move
/// with backups; the standalone program reads them at start.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub auto_update: bool,
    pub peer: bool,
    pub ip_lookup: bool,
    pub port: Option<u16>,
    pub public_url: Option<String>,
    pub auto_backup: bool,
    pub keep_backups: usize,
}

fn flag(conn: &Connection, key: &str, default: bool) -> bool {
    store::meta(conn, key).map(|v| v == "1").unwrap_or(default)
}

pub fn read_config(conn: &Connection) -> ServerConfig {
    ServerConfig {
        auto_update: flag(conn, "cfg.autoUpdate", true),
        peer: flag(conn, "cfg.peer", true),
        ip_lookup: flag(conn, "cfg.ipLookup", true),
        port: store::meta(conn, "cfg.port").and_then(|p| p.parse().ok()),
        public_url: store::meta(conn, "cfg.publicUrl").filter(|u| !u.trim().is_empty()),
        auto_backup: flag(conn, "backup.auto", true),
        keep_backups: store::meta(conn, "backup.keep").and_then(|v| v.parse().ok()).unwrap_or(7).clamp(1, 100),
    }
}

/// Read the owner's settings straight from a data folder (for the standalone program).
pub fn config_for(data_dir: &Path) -> Option<ServerConfig> {
    store::open(data_dir).ok().map(|c| read_config(&c))
}

/// Settings given on the command line when installing (`None` leaves a value alone).
#[derive(Default)]
pub struct ConfigPatch {
    pub name: Option<String>,
    pub port: Option<u16>,
    pub public_url: Option<String>,
    pub peer: Option<bool>,
    pub ip_lookup: Option<bool>,
}

pub fn configure(data_dir: &Path, p: &ConfigPatch) -> Result<(), String> {
    let conn = store::open(data_dir).map_err(|e| e.to_string())?;
    let set = |k: &str, v: &str| store::set_meta(&conn, k, v).map_err(|e| e.to_string());
    if let Some(n) = p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        if store::user_count(&conn) == 0 {
            set("name", n)?;
        }
    }
    if let Some(port) = p.port {
        set("cfg.port", &port.to_string())?;
    }
    if let Some(u) = &p.public_url {
        set("cfg.publicUrl", u.trim().trim_end_matches('/'))?;
    }
    if let Some(v) = p.peer {
        set("cfg.peer", if v { "1" } else { "0" })?;
    }
    if let Some(v) = p.ip_lookup {
        set("cfg.ipLookup", if v { "1" } else { "0" })?;
    }
    Ok(())
}

/// Replace the live database's contents with a backup, in one step.
///
/// Apps only take items with a higher revision and a newer time than their own
/// copy, so everything the restore changes gets both. The copy is prepared in a
/// separate file first: the live database is never half restored.
fn restore(conn: &Connection, data_dir: &Path, name: &str) -> Result<(), String> {
    let tmp = data_dir.join("restore-tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let result = prepare_restore(data_dir, &tmp, name).and_then(|_| {
        // A second connection does the copy; the caller holds the server's lock, so
        // nothing else writes meanwhile, and `conn` sees the new contents afterwards.
        let mut dst = Connection::open(data_dir.join("community.db")).map_err(|e| e.to_string())?;
        dst.busy_timeout(std::time::Duration::from_secs(10)).map_err(|e| e.to_string())?;
        dst.restore(rusqlite::MAIN_DB, tmp.join("community.db"), None::<fn(rusqlite::backup::Progress)>)
            .map_err(|e| format!("Couldn't restore {name}: {e}"))
    });
    let _ = std::fs::remove_dir_all(&tmp);
    result?;
    store::meta(conn, "rev").map(|_| ()).ok_or_else(|| format!("{name} was restored but can't be read"))
}

/// Tables a restore keeps from the live database rather than the backup.
const LIVE_TABLES: &[&str] = &["users", "bans", "invites", "phone_tokens", "api_keys", "hooks"];

/// Copy the backup to `tmp` and adjust it so every app picks up the differences
/// from the live database.
fn prepare_restore(data_dir: &Path, tmp: &Path, name: &str) -> Result<(), String> {
    let fail = |e: rusqlite::Error| format!("Couldn't restore {name}: {e}");
    std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    std::fs::copy(backups_dir(data_dir).join(name), tmp.join("community.db")).map_err(|e| e.to_string())?;
    // Opening also brings a backup from an older version up to date.
    let new = store::open(tmp).map_err(fail)?;
    new.execute("ATTACH DATABASE ?1 AS live", [data_dir.join("community.db").to_string_lossy().to_string()]).map_err(fail)?;
    let tx = new.unchecked_transaction().map_err(fail)?;
    // Boards shared after the backup stop being shared (members keep their copy).
    // Other items added since are deleted for everyone.
    tx.execute_batch(
        "INSERT INTO main.boards (uid, name, created_by, created_at, deleted)
           SELECT uid, name, created_by, created_at, 1 FROM live.boards WHERE uid NOT IN (SELECT uid FROM main.boards);
         INSERT INTO main.entities (kind, uid, board_uid, data, updated_at, rev, deleted, created_by, updated_by)
           SELECT l.kind, l.uid, l.board_uid, '{}', l.updated_at, 0, 1, l.created_by, l.updated_by FROM live.entities l
           WHERE NOT EXISTS (SELECT 1 FROM main.entities e WHERE e.kind = l.kind AND e.uid = l.uid)
             AND (l.kind = 'board' OR l.board_uid IN (SELECT uid FROM main.boards WHERE deleted = 0));
         INSERT OR IGNORE INTO main.files SELECT * FROM live.files;
         INSERT OR REPLACE INTO main.meta SELECT key, value FROM live.meta WHERE key IN ('storageLimitGb', 'backupsCleaned');
         CREATE TEMP TABLE changed AS
           SELECT e.kind AS kind, e.uid AS uid, COALESCE(l.updated_at, 0) AS live_at
           FROM main.entities e LEFT JOIN live.entities l ON l.kind = e.kind AND l.uid = e.uid
           WHERE l.uid IS NULL OR l.rev != e.rev OR l.updated_at != e.updated_at OR l.deleted != e.deleted OR l.data != e.data
           ORDER BY e.rev;",
    )
    .map_err(fail)?;
    // Who may sign in and what's been revoked always comes from the live database:
    // restoring old boards must not bring back banned or removed members, revoked API
    // keys, deleted webhooks or used invites (and nobody gets signed out).
    for table in LIVE_TABLES {
        let cols: Vec<String> = tx
            .prepare(&format!("PRAGMA main.table_info({table})"))
            .and_then(|mut st| st.query_map([], |r| r.get(1))?.collect())
            .map_err(fail)?;
        let cols = cols.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
        tx.execute_batch(&format!("DELETE FROM main.{table}; INSERT INTO main.{table} ({cols}) SELECT {cols} FROM live.{table};")).map_err(fail)?;
    }
    let live_rev: i64 = tx
        .query_row("SELECT COALESCE((SELECT CAST(value AS INTEGER) FROM live.meta WHERE key = 'rev'), 0)", [], |r| r.get(0))
        .map_err(fail)?;
    let base = live_rev.max(store::meta(&tx, "rev").and_then(|v| v.parse().ok()).unwrap_or(0));
    let n = tx
        .execute(
            "UPDATE main.entities SET rev = ?1 + c.rowid, updated_at = MAX(?2, c.live_at + 1, main.entities.updated_at)
             FROM temp.changed c WHERE c.kind = main.entities.kind AND c.uid = main.entities.uid",
            [base, store::now()],
        )
        .map_err(fail)?;
    store::set_meta(&tx, "rev", &(base + n as i64 + 1).to_string()).map_err(fail)?;
    tx.commit().map_err(fail)?;
    // Back to a single file, so the copy into the live database is complete.
    new.execute_batch("DETACH DATABASE live; PRAGMA journal_mode = DELETE;").map_err(fail)
}

pub fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

fn valid_backup_name(name: &str) -> bool {
    name.starts_with("community-") && name.ends_with(".db") && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && !name.contains("..")
}

fn stamp(t: i64) -> String {
    let rem = (t / 1000).rem_euclid(86_400);
    format!("{}-{:02}{:02}{:02}", super::extras::civil(t).replace('-', ""), rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Copy the live database into `backups/` (consistent even while serving).
pub fn backup_now(conn: &Connection, data_dir: &Path, reason: &str) -> Result<String, String> {
    let dir = backups_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = format!("community-{}", stamp(store::now()));
    let suffix = if reason == "auto" { "-auto" } else { "" };
    let mut name = format!("{base}{suffix}.db");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{base}-{n}{suffix}.db");
        n += 1;
    }
    let path = dir.join(&name);
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy().to_string()]).map_err(|e| format!("Backup failed: {e}"))?;
    store::set_meta(conn, "backup.lastAt", &store::now().to_string()).map_err(|e| e.to_string())?;
    Ok(name)
}

/// Keep only the newest `keep` automatic backups (manual ones are kept).
fn prune(data_dir: &Path, keep: usize) {
    let mut autos: Vec<String> = list_backups(data_dir).into_iter().map(|b| b.0).filter(|n| n.ends_with("-auto.db")).collect();
    autos.sort();
    while autos.len() > keep {
        let old = autos.remove(0);
        let _ = std::fs::remove_file(backups_dir(data_dir).join(old));
    }
}

/// (name, bytes, modified ms), newest first.
fn list_backups(data_dir: &Path) -> Vec<(String, u64, i64)> {
    let mut out: Vec<(String, u64, i64)> = std::fs::read_dir(backups_dir(data_dir))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !valid_backup_name(&name) {
                return None;
            }
            let md = e.metadata().ok()?;
            let at = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
            Some((name, md.len(), at))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

/// Daily automatic backups. Runs for the life of the server.
pub(crate) fn backup_loop(ctx: std::sync::Arc<Ctx>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(300));
        if ctx.stopped.load(Ordering::SeqCst) {
            return;
        }
        let conn = ctx.db();
        let c = read_config(&conn);
        if !c.auto_backup {
            continue;
        }
        let last: i64 = store::meta(&conn, "backup.lastAt").and_then(|v| v.parse().ok()).unwrap_or(0);
        if store::now() - last < 24 * 3600 * 1000 {
            continue;
        }
        if backup_now(&conn, &ctx.data_dir, "auto").is_ok() {
            prune(&ctx.data_dir, c.keep_backups);
        }
    });
}

fn owner(conn: &Connection, req: &Request) -> Result<store::User, Reply> {
    let u = auth(conn, req)?;
    if u.role != "owner" {
        return Err(err(403, "Only the server's owner can do that"));
    }
    Ok(u)
}

/// Where tools reach the API, and from how far. The panel's own connection may go
/// through this computer or a tunnel, so that address isn't always the one to give out.
fn api_address(ctx: &Ctx, conn: &Connection, req: &Request) -> Value {
    let base = super::ext::BASE;
    let peer = store::meta(conn, "peerId");
    let routes = |v: Value| -> Value {
        let mut v = v;
        v["peerId"] = json!(peer);
        v["localPort"] = json!(PORT.load(Ordering::SeqCst));
        v
    };
    let public = ctx.public_url.clone().or_else(|| read_config(conn).public_url);
    if let Some(u) = public.map(|u| u.trim_end_matches('/').to_string()) {
        return routes(json!({ "url": format!("{u}{base}"), "reach": "internet" }));
    }
    let host = super::header(req, "Host").unwrap_or_default();
    let local = host.starts_with("127.") || host.starts_with("localhost") || host.starts_with("[::1]");
    let port = PORT.load(Ordering::SeqCst);
    if !local {
        return routes(json!({ "url": format!("http://{host}{base}"), "reach": "network" }));
    }
    // The address other computers on this network use (no packets are sent).
    let lan = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|_| s.local_addr())).ok().map(|a| a.ip());
    routes(match lan.filter(|ip| !ip.is_loopback() && !ip.is_unspecified()) {
        Some(ip) => json!({ "url": format!("http://{ip}:{port}{base}"), "reach": "network" }),
        None => json!({ "url": format!("http://127.0.0.1:{port}{base}"), "reach": "computer" }),
    })
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0)
}

fn overview(ctx: &Ctx, conn: &Connection) -> Value {
    let c = read_config(conn);
    let db_bytes = ["community.db", "community.db-wal"].iter().map(|f| std::fs::metadata(ctx.data_dir.join(f)).map(|m| m.len()).unwrap_or(0)).sum::<u64>();
    let backups: Vec<Value> = list_backups(&ctx.data_dir).into_iter().map(|(name, bytes, at)| json!({ "name": name, "bytes": bytes, "at": at, "auto": name.ends_with("-auto.db") })).collect();
    json!({
        "name": store::community_name(conn),
        "version": super::VERSION,
        "standalone": STANDALONE.load(Ordering::SeqCst),
        "startedAt": STARTED.load(Ordering::SeqCst),
        "listenPort": PORT.load(Ordering::SeqCst),
        "autoUpdateFlagOff": NO_AUTO_UPDATE_FLAG.load(Ordering::SeqCst),
        "dataDir": ctx.data_dir.display().to_string().trim_start_matches(r"\\?\").to_string(),
        "storage": {
            "database": db_bytes,
            "files": dir_size(&ctx.data_dir.join("files")) + dir_size(&ctx.data_dir.join("blobs")),
            "backups": dir_size(&backups_dir(&ctx.data_dir)),
        },
        "stats": {
            "members": count(conn, "SELECT COUNT(*) FROM users WHERE status = 'active'"),
            "pending": count(conn, "SELECT COUNT(*) FROM users WHERE status = 'pending'"),
            "boards": count(conn, "SELECT COUNT(*) FROM boards WHERE deleted = 0"),
            "cards": count(conn, "SELECT COUNT(*) FROM entities WHERE kind = 'card' AND deleted = 0"),
            "comments": count(conn, "SELECT COUNT(*) FROM entities WHERE kind = 'comment' AND deleted = 0"),
            "invites": count(conn, "SELECT COUNT(*) FROM invites WHERE uses_left > 0"),
        },
        "config": {
            "autoUpdate": c.auto_update,
            "peer": c.peer,
            "ipLookup": c.ip_lookup,
            "port": c.port,
            "publicUrl": c.public_url,
            "requireApproval": flag(conn, "requireApproval", false),
            "autoBackup": c.auto_backup,
            "keepBackups": c.keep_backups,
            "storageLimitGb": store::storage_limit_gb(conn),
        },
        "update": UPDATE.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        "backups": backups,
        "lastBackupAt": store::meta(conn, "backup.lastAt").and_then(|v| v.parse::<i64>().ok()),
    })
}

fn set_flag(conn: &Connection, key: &str, v: bool) -> Result<(), Reply> {
    store::set_meta(conn, key, if v { "1" } else { "0" }).map_err(db)
}

pub(crate) fn route(ctx: &Ctx, conn: &Connection, req: &Request, method: &Method, seg: &[&str], body: &str) -> Option<Result<Reply, Reply>> {
    let ["api", "v1", "server", rest @ ..] = seg else { return None };
    Some((|| match (method, rest) {
        (Method::Get, []) => {
            owner(conn, req)?;
            Ok(ok(overview(ctx, conn)))
        }
        (Method::Patch, []) => {
            let u = owner(conn, req)?;
            let r: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid request"))?;
            let before = read_config(conn);
            let mut changed = Vec::new();
            if let Some(name) = r["name"].as_str() {
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 60 {
                    return Err(err(400, "Name must be 1–60 characters"));
                }
                store::set_meta(conn, "name", name).map_err(db)?;
                changed.push("name");
            }
            for (k, key) in [("autoUpdate", "cfg.autoUpdate"), ("peer", "cfg.peer"), ("ipLookup", "cfg.ipLookup"), ("requireApproval", "requireApproval"), ("autoBackup", "backup.auto")] {
                if let Some(v) = r[k].as_bool() {
                    set_flag(conn, key, v)?;
                    changed.push(k);
                }
            }
            if let Some(n) = r["keepBackups"].as_u64() {
                store::set_meta(conn, "backup.keep", &n.clamp(1, 100).to_string()).map_err(db)?;
                changed.push("keepBackups");
            }
            if let Some(n) = r["storageLimitGb"].as_u64() {
                store::set_meta(conn, "storageLimitGb", &n.clamp(1, 100_000).to_string()).map_err(db)?;
                changed.push("storageLimitGb");
            }
            if !r["port"].is_null() && r.get("port").is_some() {
                let p = r["port"].as_u64().filter(|p| (1..=65535).contains(p)).ok_or_else(|| err(400, "Port must be between 1 and 65535"))?;
                store::set_meta(conn, "cfg.port", &p.to_string()).map_err(db)?;
                changed.push("port");
            }
            if let Some(url) = r["publicUrl"].as_str() {
                let url = url.trim().trim_end_matches('/');
                if !url.is_empty() && !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(err(400, "The public address must start with http:// or https://"));
                }
                store::set_meta(conn, "cfg.publicUrl", url).map_err(db)?;
                changed.push("publicUrl");
            }
            if !changed.is_empty() {
                store::log(conn, &u, "changed server settings", "", &changed.join(", "));
            }
            let after = read_config(conn);
            let restart = STANDALONE.load(Ordering::SeqCst)
                && (before.port != after.port || before.peer != after.peer || before.public_url != after.public_url || before.ip_lookup != after.ip_lookup);
            let mut v = overview(ctx, conn);
            v["restartNeeded"] = json!(restart);
            Ok(ok(v))
        }
        (Method::Post, ["restart"]) => {
            let u = owner(conn, req)?;
            if !STANDALONE.load(Ordering::SeqCst) {
                return Err(err(400, "This server runs inside the Tallystone app. Restart the app instead."));
            }
            store::log(conn, &u, "restarted the server", "", "");
            RESTART.store(true, Ordering::SeqCst);
            Ok(ok(json!({ "ok": true })))
        }
        (Method::Post, ["update-check"]) => {
            owner(conn, req)?;
            if !STANDALONE.load(Ordering::SeqCst) {
                return Err(err(400, "This server updates together with the Tallystone app."));
            }
            CHECK_UPDATE.store(true, Ordering::SeqCst);
            Ok(ok(json!({ "ok": true })))
        }
        (Method::Get, ["api-keys"]) => {
            owner(conn, req)?;
            Ok(ok(json!({ "keys": super::ext::list_keys(conn).map_err(db)?, "address": api_address(ctx, conn, req) })))
        }
        (Method::Post, ["api-keys"]) => {
            let u = owner(conn, req)?;
            let r: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid request"))?;
            let name: String = r["name"].as_str().unwrap_or("").trim().chars().take(60).collect();
            if name.is_empty() {
                return Err(err(400, "Give the key a name, like the tool that will use it"));
            }
            let write = r["access"].as_str() == Some("write");
            let key = super::ext::create_key(conn, &name, write, &u.uid).map_err(db)?;
            store::log(conn, &u, "created an API key", &name, if write { "read and write" } else { "read only" });
            Ok(ok(json!({ "key": key, "keys": super::ext::list_keys(conn).map_err(db)? })))
        }
        (Method::Delete, ["api-keys", id]) => {
            let u = owner(conn, req)?;
            let id: i64 = id.parse().map_err(|_| err(400, "Unknown key"))?;
            let name: String = conn.query_row("SELECT name FROM api_keys WHERE id = ?1", [id], |r| r.get(0)).map_err(|_| err(404, "Unknown key"))?;
            conn.execute("DELETE FROM api_keys WHERE id = ?1", [id]).map_err(db)?;
            store::log(conn, &u, "revoked an API key", &name, "");
            Ok(ok(json!({ "keys": super::ext::list_keys(conn).map_err(db)? })))
        }
        (Method::Post, ["backups"]) => {
            let u = owner(conn, req)?;
            let name = backup_now(conn, &ctx.data_dir, "manual").map_err(|e| err(500, &e))?;
            store::log(conn, &u, "made a backup", &name, "");
            Ok(ok(json!({ "name": name })))
        }
        (Method::Get, ["backups", name]) => {
            owner(conn, req)?;
            if !valid_backup_name(name) {
                return Err(err(400, "Unknown backup"));
            }
            let bytes = std::fs::read(backups_dir(&ctx.data_dir).join(name)).map_err(|_| err(404, "Backup not found"))?;
            Ok(ok(json!({ "name": name, "data": base64::engine::general_purpose::STANDARD.encode(bytes) })))
        }
        (Method::Delete, ["backups", name]) => {
            let u = owner(conn, req)?;
            if !valid_backup_name(name) {
                return Err(err(400, "Unknown backup"));
            }
            std::fs::remove_file(backups_dir(&ctx.data_dir).join(name)).map_err(|_| err(404, "Backup not found"))?;
            store::log(conn, &u, "deleted a backup", name, "");
            Ok(ok(json!({ "ok": true })))
        }
        (Method::Post, ["backups", name, "restore"]) => {
            let u = owner(conn, req)?;
            if !valid_backup_name(name) || !backups_dir(&ctx.data_dir).join(name).exists() {
                return Err(err(404, "Backup not found"));
            }
            // Keep a copy of the current state so a restore can be undone.
            let undo = backup_now(conn, &ctx.data_dir, "manual").map_err(|e| err(500, &e))?;
            restore(conn, &ctx.data_dir, name).map_err(|e| err(500, &e))?;
            store::log(conn, &u, "restored a backup", name, &format!("previous state saved as {undo}"));
            ctx.bump();
            Ok(ok(overview(ctx, conn)))
        }
        (Method::Post, ["compact"]) => {
            let u = owner(conn, req)?;
            conn.execute_batch("VACUUM").map_err(db)?;
            store::log(conn, &u, "compacted the database", "", "");
            Ok(ok(overview(ctx, conn)))
        }
        (Method::Get, ["export"]) => {
            owner(conn, req)?;
            Ok(ok(export(conn)?))
        }
        _ => Err(err(404, "Not found")),
    })())
}

/// Everything in the community as JSON (no access tokens or password hashes).
fn export(conn: &Connection) -> Result<Value, Reply> {
    let rows = |sql: &str, f: &dyn Fn(&rusqlite::Row) -> rusqlite::Result<Value>| -> Result<Vec<Value>, Reply> {
        let mut st = conn.prepare(sql).map_err(db)?;
        let v = st.query_map([], |r| f(r)).map_err(db)?.filter_map(|r| r.ok()).collect();
        Ok(v)
    };
    let members = rows("SELECT uid, name, role, color, bio, status, created_at FROM users", &|r| {
        Ok(json!({ "uid": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?, "color": r.get::<_, String>(3)?,
            "bio": r.get::<_, String>(4)?, "status": r.get::<_, String>(5)?, "createdAt": r.get::<_, i64>(6)? }))
    })?;
    let boards = rows("SELECT uid, name, access, workspace_name, created_at FROM boards WHERE deleted = 0", &|r| {
        Ok(json!({ "uid": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "access": r.get::<_, String>(2)?, "workspace": r.get::<_, String>(3)?, "createdAt": r.get::<_, i64>(4)? }))
    })?;
    let entities = rows("SELECT kind, uid, board_uid, data, updated_at FROM entities WHERE deleted = 0", &|r| {
        Ok(json!({ "kind": r.get::<_, String>(0)?, "uid": r.get::<_, String>(1)?, "boardUid": r.get::<_, String>(2)?,
            "data": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null), "updatedAt": r.get::<_, i64>(4)? }))
    })?;
    Ok(json!({ "format": "tallystone-community-export", "version": 1, "exportedAt": store::now(), "name": store::community_name(conn),
        "members": members, "boards": boards, "items": entities, "teams": crate::teams::list(conn).map_err(db)? }))
}
