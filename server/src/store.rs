//! SQLite storage for a community: users, invites, shared boards and synced entities.
//!
//! The server does not interpret card/list data. Each synced row is an "entity"
//! (kind + uid + JSON data) that belongs to a shared board. Every accepted write
//! bumps a global revision counter so clients can pull "everything after rev N".

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const KINDS: &[&str] = &[
    "board", "list", "label", "card", "checklist", "comment", "milestone", "field",
    // Added in 0.2: older apps ignore kinds they don't know.
    "reaction", "attachment", "time_entry",
];
pub const MAX_DATA_BYTES: usize = 256 * 1024;
pub const PULL_LIMIT: i64 = 2000;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS users (
  uid TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  color TEXT NOT NULL DEFAULT 'slate',
  role TEXT NOT NULL,
  token_hash TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL,
  last_seen INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS bans (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  device_hash TEXT,
  name TEXT NOT NULL,
  banned_by TEXT,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bans_device ON bans(device_hash);
CREATE TABLE IF NOT EXISTS invites (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  code_hash TEXT NOT NULL UNIQUE,
  role TEXT NOT NULL,
  uses_left INTEGER NOT NULL,
  expires_at INTEGER,
  created_by TEXT,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS boards (
  uid TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  created_by TEXT,
  created_at INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS entities (
  kind TEXT NOT NULL,
  uid TEXT NOT NULL,
  board_uid TEXT NOT NULL,
  data TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  rev INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  created_by TEXT,
  updated_by TEXT,
  PRIMARY KEY (kind, uid)
);
CREATE INDEX IF NOT EXISTS idx_entities_board_rev ON entities(board_uid, rev);
CREATE TABLE IF NOT EXISTS board_members (
  board_uid TEXT NOT NULL,
  user_uid TEXT NOT NULL,
  role TEXT NOT NULL,
  PRIMARY KEY (board_uid, user_uid)
);
CREATE TABLE IF NOT EXISTS mod_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  actor_uid TEXT,
  actor_name TEXT NOT NULL,
  action TEXT NOT NULL,
  target TEXT NOT NULL DEFAULT '',
  details TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL
);
"#;

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::getrandom(&mut buf).expect("OS random number generator unavailable");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hash(secret: &str) -> String {
    let d = Sha256::digest(secret.as_bytes());
    d.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn role_rank(role: &str) -> i32 {
    match role {
        "owner" => 3,
        "admin" => 2,
        "member" => 1,
        "viewer" => 0,
        _ => -1,
    }
}

pub fn valid_uid(uid: &str) -> bool {
    !uid.is_empty() && uid.len() <= 64 && uid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn open(dir: &Path) -> rusqlite::Result<Connection> {
    std::fs::create_dir_all(dir).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let conn = Connection::open(dir.join("community.db"))?;
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;")?;
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(crate::extras::SCHEMA)?;
    // Columns added after the first release.
    let cols: Vec<String> = conn.prepare("PRAGMA table_info(users)")?.query_map([], |r| r.get(1))?.collect::<Result<_, _>>()?;
    for (col, ddl) in [
        ("avatar", "ALTER TABLE users ADD COLUMN avatar TEXT NOT NULL DEFAULT ''"),
        ("avatar_rev", "ALTER TABLE users ADD COLUMN avatar_rev INTEGER NOT NULL DEFAULT 0"),
        ("bio", "ALTER TABLE users ADD COLUMN bio TEXT NOT NULL DEFAULT ''"),
        ("device_hash", "ALTER TABLE users ADD COLUMN device_hash TEXT"),
        ("status", "ALTER TABLE users ADD COLUMN status TEXT NOT NULL DEFAULT 'active'"),
        ("email", "ALTER TABLE users ADD COLUMN email TEXT NOT NULL DEFAULT ''"),
        ("feed_token", "ALTER TABLE users ADD COLUMN feed_token TEXT"),
    ] {
        if !cols.iter().any(|c| c == col) {
            conn.execute_batch(ddl)?;
        }
    }
    let bcols: Vec<String> = conn.prepare("PRAGMA table_info(boards)")?.query_map([], |r| r.get(1))?.collect::<Result<_, _>>()?;
    if !bcols.iter().any(|c| c == "access") {
        conn.execute_batch("ALTER TABLE boards ADD COLUMN access TEXT NOT NULL DEFAULT 'everyone'")?;
    }
    conn.execute_batch(crate::teams::SCHEMA)?;
    // The workspace a board is shared under (sent by the app that shared it).
    for col in ["workspace_uid", "workspace_name", "workspace_color"] {
        if !bcols.iter().any(|c| c == col) {
            conn.execute_batch(&format!("ALTER TABLE boards ADD COLUMN {col} TEXT NOT NULL DEFAULT ''"))?;
        }
    }
    Ok(conn)
}

pub const MAX_AVATAR_BYTES: usize = 300 * 1024;

pub fn valid_avatar(a: &str) -> bool {
    a.is_empty() || (a.len() <= MAX_AVATAR_BYTES && a.starts_with("data:image/") && a.contains(";base64,"))
}

pub fn clean_name(name: &str) -> String {
    let n: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    if n.is_empty() { "Member".into() } else { n }
}

/// Whether another member already uses this name (case-insensitive).
pub fn name_taken(conn: &Connection, name: &str, except_uid: Option<&str>) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM users WHERE lower(name) = lower(?1) AND uid != COALESCE(?2, '')",
        params![name, except_uid],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .unwrap_or(false)
}

const ADJECTIVES: &[&str] = &[
    "Amber", "Brisk", "Calm", "Clever", "Cobalt", "Crimson", "Dapper", "Eager", "Fable", "Gentle", "Golden", "Hazel",
    "Indigo", "Jolly", "Keen", "Lively", "Lunar", "Mellow", "Misty", "Nimble", "Olive", "Plucky", "Quiet", "Rapid",
    "Rustic", "Silver", "Sunny", "Swift", "Tidy", "Velvet", "Witty", "Zesty",
];
const ANIMALS: &[&str] = &[
    "Badger", "Bison", "Crane", "Falcon", "Ferret", "Finch", "Fox", "Gecko", "Heron", "Ibis", "Koala", "Lark", "Lemur",
    "Lynx", "Marten", "Moose", "Newt", "Ocelot", "Otter", "Owl", "Panda", "Puffin", "Quail", "Raven", "Robin", "Seal",
    "Sparrow", "Stoat", "Tapir", "Viper", "Walrus", "Wren",
];

fn random_index(n: usize) -> usize {
    let mut b = [0u8; 4];
    getrandom::getrandom(&mut b).expect("OS random number generator unavailable");
    u32::from_le_bytes(b) as usize % n
}

/// A friendly random name nobody in the community uses yet.
pub fn random_name(conn: &Connection) -> String {
    for _ in 0..200 {
        let n = format!("{} {}", ADJECTIVES[random_index(ADJECTIVES.len())], ANIMALS[random_index(ANIMALS.len())]);
        if !name_taken(conn, &n, None) {
            return n;
        }
    }
    format!("Member {}", &random_hex(3))
}

pub fn meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

pub fn set_meta(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn community_name(conn: &Connection) -> String {
    meta(conn, "name").unwrap_or_else(|| "Tallystone Community".into())
}

fn next_rev(conn: &Connection) -> rusqlite::Result<i64> {
    let rev = meta(conn, "rev").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) + 1;
    set_meta(conn, "rev", &rev.to_string())?;
    Ok(rev)
}

pub fn user_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap_or(0)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub uid: String,
    pub name: String,
    pub color: String,
    pub role: String,
    pub created_at: i64,
    pub last_seen: i64,
    /// Changes whenever the avatar changes; fetch it from /avatars/{uid}.
    pub avatar_rev: i64,
    pub bio: String,
    /// "active", or "pending" while waiting for an admin to approve the join.
    pub status: String,
}

fn user_row(r: &rusqlite::Row) -> rusqlite::Result<User> {
    Ok(User {
        uid: r.get(0)?, name: r.get(1)?, color: r.get(2)?, role: r.get(3)?, created_at: r.get(4)?, last_seen: r.get(5)?,
        avatar_rev: r.get(6)?, bio: r.get(7)?, status: r.get(8)?,
    })
}

const USER_COLS: &str = "uid, name, color, role, created_at, last_seen, avatar_rev, bio, status";

pub fn user_by_token(conn: &Connection, token: &str) -> Option<User> {
    let u = conn
        .query_row(&format!("SELECT {USER_COLS} FROM users WHERE token_hash = ?1"), [hash(token)], user_row)
        .optional()
        .ok()
        .flatten()?;
    let _ = conn.execute("UPDATE users SET last_seen = ?1 WHERE uid = ?2", params![now(), u.uid]);
    Some(u)
}

pub fn user(conn: &Connection, uid: &str) -> Option<User> {
    conn.query_row(&format!("SELECT {USER_COLS} FROM users WHERE uid = ?1"), [uid], user_row).optional().ok().flatten()
}

pub fn users(conn: &Connection) -> rusqlite::Result<Vec<User>> {
    let mut st = conn.prepare(&format!("SELECT {USER_COLS} FROM users WHERE status = 'active' ORDER BY created_at"))?;
    let v = st.query_map([], user_row)?.collect();
    v
}

pub fn owner_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM users WHERE role = 'owner'", [], |r| r.get(0)).unwrap_or(0)
}

/// Create an invite and return the plaintext code (only the hash is stored).
pub fn create_invite(conn: &Connection, role: &str, uses: i64, hours: Option<i64>, by: Option<&str>) -> rusqlite::Result<String> {
    let code = random_hex(16);
    let expires = hours.filter(|h| *h > 0).map(|h| now() + h * 3_600_000);
    conn.execute(
        "INSERT INTO invites (code_hash, role, uses_left, expires_at, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![hash(&code), role, uses.max(1), expires, by, now()],
    )?;
    Ok(code)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: i64,
    pub role: String,
    pub uses_left: i64,
    pub expires_at: Option<i64>,
    pub created_by: Option<String>,
    pub created_at: i64,
}

pub fn invites(conn: &Connection) -> rusqlite::Result<Vec<Invite>> {
    let mut st = conn.prepare(
        "SELECT id, role, uses_left, expires_at, created_by, created_at FROM invites \
         WHERE uses_left > 0 AND (expires_at IS NULL OR expires_at > ?1) ORDER BY created_at DESC",
    )?;
    let v = st
        .query_map([now()], |r| {
            Ok(Invite { id: r.get(0)?, role: r.get(1)?, uses_left: r.get(2)?, expires_at: r.get(3)?, created_by: r.get(4)?, created_at: r.get(5)? })
        })?
        .collect();
    v
}

pub struct Profile<'a> {
    /// Random id of the joining app install, used to enforce bans.
    pub device: &'a str,
    pub name: &'a str,
    pub color: &'a str,
    pub avatar: &'a str,
    pub bio: &'a str,
}

/// Redeem an invite: creates the user and returns (user, token, renamed). When the
/// requested name is taken, the member gets a random unique name they can change.
pub fn is_banned(conn: &Connection, device_hash: &str) -> bool {
    conn.query_row("SELECT COUNT(*) FROM bans WHERE device_hash = ?1", [device_hash], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0
}

/// Remove a member and stop their app from joining again.
pub fn ban(conn: &Connection, uid: &str, by: &str) -> rusqlite::Result<()> {
    let (name, device): (String, Option<String>) =
        conn.query_row("SELECT name, device_hash FROM users WHERE uid = ?1", [uid], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("INSERT INTO bans (device_hash, name, banned_by, created_at) VALUES (?1, ?2, ?3, ?4)", params![device, name, by, now()])?;
    tx.execute("DELETE FROM users WHERE uid = ?1", [uid])?;
    tx.commit()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ban {
    pub id: i64,
    pub name: String,
    pub banned_by: Option<String>,
    pub created_at: i64,
    /// False for members whose app was too old to identify; they can rejoin.
    pub enforced: bool,
}

pub fn bans(conn: &Connection) -> rusqlite::Result<Vec<Ban>> {
    let mut st = conn.prepare(
        "SELECT b.id, b.name, u.name, b.created_at, b.device_hash IS NOT NULL FROM bans b LEFT JOIN users u ON u.uid = b.banned_by ORDER BY b.created_at DESC",
    )?;
    let v = st
        .query_map([], |r| Ok(Ban { id: r.get(0)?, name: r.get(1)?, banned_by: r.get(2)?, created_at: r.get(3)?, enforced: r.get(4)? }))?
        .collect();
    v
}

pub fn redeem(conn: &Connection, code: &str, p: &Profile) -> Result<(User, String, bool), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let inv: Option<(i64, String, i64, Option<i64>)> = tx
        .query_row("SELECT id, role, uses_left, expires_at FROM invites WHERE code_hash = ?1", [hash(code.trim())], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((id, role, uses, expires)) = inv else { return Err("Invite code is not valid".into()) };
    if uses <= 0 || expires.is_some_and(|e| e < now()) {
        return Err("This invite has expired or was already used".into());
    }
    let device_hash = (!p.device.trim().is_empty()).then(|| hash(p.device.trim()));
    if let Some(d) = &device_hash {
        if is_banned(&tx, d) {
            return Err("You've been banned from this community.".into());
        }
    }
    let uid = random_hex(12);
    let token = format!("ts_{}", random_hex(32));
    let wanted = clean_name(p.name);
    let renamed = name_taken(&tx, &wanted, None);
    let name = if renamed { random_name(&tx) } else { wanted };
    let avatar = if valid_avatar(p.avatar) { p.avatar } else { "" };
    let bio: String = p.bio.chars().take(160).collect();
    let status = if meta(&tx, "requireApproval").as_deref() == Some("1") && user_count(&tx) > 0 { "pending" } else { "active" };
    tx.execute(
        "INSERT INTO users (uid, name, color, role, token_hash, created_at, last_seen, avatar, avatar_rev, bio, device_hash, status) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![uid, name, p.color, role, hash(&token), now(), avatar, if avatar.is_empty() { 0 } else { now() }, bio, device_hash, status],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("UPDATE invites SET uses_left = uses_left - 1 WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok((user(conn, &uid).ok_or("user vanished")?, token, renamed))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedBoard {
    pub uid: String,
    pub name: String,
    pub created_by: Option<String>,
    pub created_at: i64,
    pub rev: i64,
    pub cards: i64,
    pub workspace_uid: String,
    pub workspace_name: String,
    pub workspace_color: String,
}

/// What a member may do on a board: Some("edit"), Some("view") or None (no access).
pub fn board_access(conn: &Connection, user: &User, board_uid: &str) -> Option<&'static str> {
    if user.status != "active" {
        return None;
    }
    let row: Option<(Option<String>, String)> =
        conn.query_row("SELECT created_by, access FROM boards WHERE uid = ?1", [board_uid], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten();
    let community = if role_rank(&user.role) >= 1 { "edit" } else { "view" };
    let Some((creator, access)) = row else { return Some(community) };
    if role_rank(&user.role) >= 2 || creator.as_deref() == Some(user.uid.as_str()) {
        return Some("edit");
    }
    if access != "restricted" {
        return Some(community);
    }
    let role: Option<String> = conn
        .query_row("SELECT role FROM board_members WHERE board_uid = ?1 AND user_uid = ?2", [board_uid, &user.uid], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    // The better of the person's own role and any of their teams' roles.
    let team = crate::teams::team_role(conn, board_uid, &user.uid);
    let best = match (role.as_deref(), team.as_deref()) {
        (Some("editor"), _) | (_, Some("editor")) => Some("editor"),
        (Some("viewer"), _) | (_, Some("viewer")) => Some("viewer"),
        _ => None,
    };
    match best {
        // A community viewer stays read-only even if a board lists them as an editor.
        Some("editor") => Some(community),
        Some("viewer") => Some("view"),
        _ => None,
    }
}

pub fn board_access_list(conn: &Connection, board_uid: &str) -> rusqlite::Result<(String, Vec<Value>)> {
    let access: String = conn.query_row("SELECT access FROM boards WHERE uid = ?1", [board_uid], |r| r.get(0))?;
    let mut st = conn.prepare("SELECT user_uid, role FROM board_members WHERE board_uid = ?1")?;
    let members = st.query_map([board_uid], |r| Ok(json!({ "uid": r.get::<_, String>(0)?, "role": r.get::<_, String>(1)? })))?.collect::<Result<_, _>>()?;
    Ok((access, members))
}

pub fn set_board_access(conn: &Connection, board_uid: &str, access: &str, members: &[(String, String)]) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("UPDATE boards SET access = ?1 WHERE uid = ?2", params![access, board_uid])?;
    tx.execute("DELETE FROM board_members WHERE board_uid = ?1", [board_uid])?;
    for (uid, role) in members {
        tx.execute("INSERT OR REPLACE INTO board_members (board_uid, user_uid, role) VALUES (?1, ?2, ?3)", params![board_uid, uid, role])?;
    }
    tx.commit()
}

pub fn log(conn: &Connection, actor: &User, action: &str, target: &str, details: &str) {
    let _ = conn.execute(
        "INSERT INTO mod_log (actor_uid, actor_name, action, target, details, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![actor.uid, actor.name, action, target, details, now()],
    );
    let _ = conn.execute("DELETE FROM mod_log WHERE id NOT IN (SELECT id FROM mod_log ORDER BY id DESC LIMIT 1000)", []);
}

pub fn mod_log(conn: &Connection, limit: i64) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare("SELECT id, actor_name, action, target, details, created_at FROM mod_log ORDER BY id DESC LIMIT ?1")?;
    let v = st
        .query_map([limit], |r| {
            Ok(json!({ "id": r.get::<_, i64>(0)?, "actor": r.get::<_, String>(1)?, "action": r.get::<_, String>(2)?,
                "target": r.get::<_, String>(3)?, "details": r.get::<_, String>(4)?, "at": r.get::<_, i64>(5)? }))
        })?
        .collect();
    v
}

pub fn pending_users(conn: &Connection) -> rusqlite::Result<Vec<User>> {
    let mut st = conn.prepare(&format!("SELECT {USER_COLS} FROM users WHERE status = 'pending' ORDER BY created_at"))?;
    let v = st.query_map([], user_row)?.collect();
    v
}

/// Boards this member can see.
pub fn boards_for(conn: &Connection, user: &User) -> rusqlite::Result<Vec<SharedBoard>> {
    Ok(boards(conn)?.into_iter().filter(|b| board_access(conn, user, &b.uid).is_some()).collect())
}

pub fn boards(conn: &Connection) -> rusqlite::Result<Vec<SharedBoard>> {
    let mut st = conn.prepare(
        "SELECT b.uid, b.name, b.created_by, b.created_at, \
           COALESCE((SELECT MAX(rev) FROM entities e WHERE e.board_uid = b.uid), 0), \
           (SELECT COUNT(*) FROM entities e WHERE e.board_uid = b.uid AND e.kind = 'card' AND e.deleted = 0), \
           b.workspace_uid, b.workspace_name, b.workspace_color \
         FROM boards b WHERE b.deleted = 0 ORDER BY b.name COLLATE NOCASE",
    )?;
    let v = st
        .query_map([], |r| {
            Ok(SharedBoard {
                uid: r.get(0)?,
                name: r.get(1)?,
                created_by: r.get(2)?,
                created_at: r.get(3)?,
                rev: r.get(4)?,
                cards: r.get(5)?,
                workspace_uid: r.get(6)?,
                workspace_name: r.get(7)?,
                workspace_color: r.get(8)?,
            })
        })?
        .collect();
    v
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Entity {
    pub kind: String,
    pub uid: String,
    pub board_uid: String,
    pub data: Value,
    pub updated_at: i64,
    pub rev: i64,
    pub deleted: bool,
    pub updated_by: Option<String>,
}

fn entity_row(r: &rusqlite::Row) -> rusqlite::Result<Entity> {
    let data: String = r.get(3)?;
    Ok(Entity {
        kind: r.get(0)?,
        uid: r.get(1)?,
        board_uid: r.get(2)?,
        data: serde_json::from_str(&data).unwrap_or(Value::Null),
        updated_at: r.get(4)?,
        rev: r.get(5)?,
        deleted: r.get::<_, i64>(6)? != 0,
        updated_by: r.get(7)?,
    })
}

const ENTITY_COLS: &str = "kind, uid, board_uid, data, updated_at, rev, deleted, updated_by";

pub fn entity(conn: &Connection, kind: &str, uid: &str) -> Option<Entity> {
    conn.query_row(&format!("SELECT {ENTITY_COLS} FROM entities WHERE kind = ?1 AND uid = ?2"), [kind, uid], entity_row)
        .optional()
        .ok()
        .flatten()
}

/// Entities of a board changed after `since`, oldest first.
pub fn pull(conn: &Connection, board_uid: &str, since: i64) -> rusqlite::Result<Vec<Entity>> {
    let mut st = conn.prepare(&format!(
        "SELECT {ENTITY_COLS} FROM entities WHERE board_uid = ?1 AND rev > ?2 ORDER BY rev LIMIT ?3"
    ))?;
    let v = st.query_map(params![board_uid, since, PULL_LIMIT], entity_row)?.collect();
    v
}

pub struct Change {
    pub kind: String,
    pub uid: String,
    pub board_uid: String,
    pub data: Value,
    pub updated_at: i64,
    pub deleted: bool,
}

pub enum Outcome {
    Accepted(i64),
    /// The server copy is newer; the caller should send it back to the client.
    Stale(Entity),
    Rejected(String),
}

/// Apply one change from `user`, enforcing roles and last-write-wins by `updated_at`.
pub fn apply(conn: &Connection, user: &User, c: &Change) -> rusqlite::Result<Outcome> {
    match board_access(conn, user, &c.board_uid) {
        Some("edit") => {}
        Some(_) => return Ok(Outcome::Rejected("You can only view this board".into())),
        None => return Ok(Outcome::Rejected("You don't have access to this board".into())),
    }
    // Conflicts resolve by each member's clock. Clamp future timestamps so a skewed
    // or malicious client can't make an item permanently "newer" than everyone else's edits.
    let updated_at = c.updated_at.min(now() + 60_000);
    if !KINDS.contains(&c.kind.as_str()) {
        return Ok(Outcome::Rejected(format!("Unknown kind '{}'", c.kind)));
    }
    if !valid_uid(&c.uid) || !valid_uid(&c.board_uid) {
        return Ok(Outcome::Rejected("Invalid id".into()));
    }
    let data = serde_json::to_string(&c.data).unwrap_or_else(|_| "{}".into());
    if data.len() > MAX_DATA_BYTES {
        return Ok(Outcome::Rejected("Item is too large".into()));
    }
    if c.kind == "board" && c.uid != c.board_uid {
        return Ok(Outcome::Rejected("Board id mismatch".into()));
    }
    let board: Option<(Option<String>, i64)> = conn
        .query_row("SELECT created_by, deleted FROM boards WHERE uid = ?1", [&c.board_uid], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let is_admin = role_rank(&user.role) >= 2;
    match (&board, c.kind.as_str()) {
        (None, "board") => {
            if c.deleted {
                return Ok(Outcome::Rejected("Board is not shared".into()));
            }
            let name = c.data.get("name").and_then(|v| v.as_str()).unwrap_or("Untitled board");
            conn.execute(
                "INSERT INTO boards (uid, name, created_by, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![c.board_uid, name, user.uid, now()],
            )?;
        }
        (None, _) => return Ok(Outcome::Rejected("Board is not shared on this server".into())),
        (Some((_, 1)), "board") if !c.deleted => {
            // Re-sharing a board that was removed earlier.
            conn.execute("UPDATE boards SET deleted = 0, created_by = ?1 WHERE uid = ?2", params![user.uid, c.board_uid])?;
        }
        (Some((_, 1)), _) => return Ok(Outcome::Rejected("Board was removed from the community".into())),
        (Some((creator, _)), "board") => {
            if c.deleted && !is_admin && creator.as_deref() != Some(user.uid.as_str()) {
                return Ok(Outcome::Rejected("Only admins or the board's owner can remove it".into()));
            }
        }
        _ => {}
    }

    let existing = entity(conn, &c.kind, &c.uid);
    if let Some(e) = &existing {
        if e.board_uid != c.board_uid {
            return Ok(Outcome::Rejected("Item belongs to another board".into()));
        }
        if e.updated_at > updated_at {
            return Ok(Outcome::Stale(e.clone()));
        }
        if (c.kind == "comment" || c.kind == "reaction") && !is_admin {
            let author: Option<String> = conn
                .query_row("SELECT created_by FROM entities WHERE kind = ?1 AND uid = ?2", [&c.kind, &c.uid], |r| r.get(0))
                .optional()?
                .flatten();
            if author.as_deref() != Some(user.uid.as_str()) {
                return Ok(Outcome::Rejected(if c.kind == "comment" { "Only the author can edit a comment" } else { "You can only remove your own reactions" }.into()));
            }
        }
    } else if c.deleted {
        // Deleting something the server never had: nothing to do.
        return Ok(Outcome::Accepted(0));
    }

    // Keep fields the sender doesn't know about (older apps send fewer fields), so
    // an edit from an old version never erases data added by a newer one.
    let data = match (&existing, c.deleted) {
        (Some(e), false) if !e.deleted => match (e.data.as_object(), c.data.as_object()) {
            (Some(old), Some(new)) => {
                let mut merged = old.clone();
                for (k, v) in new {
                    merged.insert(k.clone(), v.clone());
                }
                serde_json::to_string(&merged).unwrap_or(data)
            }
            _ => data,
        },
        _ => data,
    };
    let rev = next_rev(conn)?;
    conn.execute(
        "INSERT INTO entities (kind, uid, board_uid, data, updated_at, rev, deleted, created_by, updated_by) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8) \
         ON CONFLICT(kind, uid) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at, \
           rev = excluded.rev, deleted = excluded.deleted, updated_by = excluded.updated_by",
        params![c.kind, c.uid, c.board_uid, data, updated_at, rev, c.deleted as i64, user.uid],
    )?;
    if c.kind == "board" {
        if c.deleted {
            conn.execute("UPDATE boards SET deleted = 1 WHERE uid = ?1", [&c.board_uid])?;
        } else {
            if let Some(name) = c.data.get("name").and_then(|v| v.as_str()) {
                conn.execute("UPDATE boards SET name = ?1 WHERE uid = ?2", params![name, c.board_uid])?;
            }
            if let Some(wuid) = c.data.get("workspaceUid").and_then(|v| v.as_str()) {
                let text = |k: &str| c.data.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
                conn.execute(
                    "UPDATE boards SET workspace_uid = ?1, workspace_name = ?2, workspace_color = ?3 WHERE uid = ?4",
                    params![wuid, text("workspaceName"), text("workspaceColor"), c.board_uid],
                )?;
            }
        }
    }
    Ok(Outcome::Accepted(rev))
}

/// Recent changes across shared boards for the community activity feed.
pub fn activity(conn: &Connection, limit: i64) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT e.kind, e.data, e.deleted, e.updated_at, 0, \
                b.name, u.name, u.uid \
         FROM entities e JOIN boards b ON b.uid = e.board_uid AND b.deleted = 0 LEFT JOIN users u ON u.uid = e.updated_by \
         WHERE e.kind IN ('board', 'list', 'card', 'comment', 'attachment') ORDER BY e.rev DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit], |r| {
        let data: Value = serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(Value::Null);
        let kind: String = r.get(0)?;
        let title = match kind.as_str() {
            "comment" => data["body"].as_str().map(|b| b.chars().take(80).collect::<String>()),
            _ => data["title"].as_str().or(data["name"].as_str()).map(String::from),
        };
        Ok(json!({
            "kind": kind,
            "title": title,
            "deleted": r.get::<_, i64>(2)? != 0,
            "completed": data["completed"].as_bool().unwrap_or(false),
            "at": r.get::<_, i64>(3)?,
            "board": r.get::<_, String>(5)?,
            "by": r.get::<_, Option<String>>(6)?,
            "byUid": r.get::<_, Option<String>>(7)?,
        }))
    })?;
    rows.collect()
}
