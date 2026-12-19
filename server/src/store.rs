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
CREATE TABLE IF NOT EXISTS phone_tokens (
  token_hash TEXT PRIMARY KEY,
  user_uid TEXT NOT NULL,
  -- 1 = one-time code from a phone link, 0 = a signed-in phone
  is_code INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS files (
  hash TEXT PRIMARY KEY,
  size INTEGER NOT NULL,
  user_uid TEXT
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
        ("invite_id", "ALTER TABLE users ADD COLUMN invite_id INTEGER"),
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
    conn.execute_batch(crate::ext::SCHEMA)?;
    // The workspace a board is shared under (sent by the app that shared it).
    for col in ["workspace_uid", "workspace_name", "workspace_color"] {
        if !bcols.iter().any(|c| c == col) {
            conn.execute_batch(&format!("ALTER TABLE boards ADD COLUMN {col} TEXT NOT NULL DEFAULT ''"))?;
        }
    }
    spread_revs(&conn)?;
    protect(&conn, dir)?;
    count_files(&conn, dir)?;
    Ok(conn)
}

/// Keep other accounts on this computer out of the data folder, and move the email
/// password out of the database: it doesn't belong in backups.
fn protect(conn: &Connection, dir: &Path) -> rusqlite::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    if let Some(pass) = meta(conn, "smtpPass") {
        if !pass.is_empty() && !dir.join(SMTP_SECRET).exists() && save_secret(dir, &pass).is_err() {
            return Ok(()); // keep it where it is rather than lose it
        }
        forget_smtp_pass(conn)?;
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }
    // Older versions kept the first owner's invite in the database.
    if let Some(code) = meta(conn, "ownerInvite") {
        if user_count(conn) == 0 && !dir.join(OWNER_INVITE).exists() && write_secret(&dir.join(OWNER_INVITE), &code).is_err() {
            return Ok(());
        }
        conn.execute("DELETE FROM meta WHERE key = 'ownerInvite'", [])?;
    }
    if meta(conn, "backupsCleaned").is_none() {
        for e in std::fs::read_dir(dir.join("backups")).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == "db") {
                let _ = clean_backup(&e.path());
            }
        }
        set_meta(conn, "backupsCleaned", "1")?;
    }
    Ok(())
}

/// Delete the password so it can't be read back from unused parts of the file.
fn forget_smtp_pass(conn: &Connection) -> rusqlite::Result<()> {
    conn.query_row("PRAGMA secure_delete = ON", [], |_| Ok(()))?;
    conn.execute("DELETE FROM meta WHERE key = 'smtpPass'", [])?;
    Ok(())
}

fn clean_backup(path: &Path) -> rusqlite::Result<()> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let conn = Connection::open(path)?;
    if meta(&conn, "smtpPass").is_none() {
        return Ok(());
    }
    forget_smtp_pass(&conn)?;
    drop(conn);
    // The panel shows when a backup was made.
    if let (Some(t), Ok(f)) = (modified, std::fs::OpenOptions::new().write(true).open(path)) {
        let _ = f.set_modified(t);
    }
    Ok(())
}

const SMTP_SECRET: &str = "smtp.secret";
/// The first owner's invite code, readable until someone joins. Kept out of the
/// database so it isn't in backups.
const OWNER_INVITE: &str = "owner-invite.secret";

/// Log a database error and return a message that doesn't show its text.
fn dberr(e: rusqlite::Error) -> String {
    eprintln!("database error: {e}");
    "Database error. The server's log has the details.".into()
}

fn save_secret(dir: &Path, pass: &str) -> std::io::Result<()> {
    write_secret(&dir.join(SMTP_SECRET), pass)
}

fn write_secret(path: &Path, pass: &str) -> std::io::Result<()> {
    if pass.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    std::io::Write::write_all(&mut o.open(path)?, pass.as_bytes())
}

fn data_dir(conn: &Connection) -> Option<std::path::PathBuf> {
    Path::new(conn.path()?).parent().map(Path::to_path_buf)
}

pub fn smtp_pass(conn: &Connection) -> Option<String> {
    std::fs::read_to_string(data_dir(conn)?.join(SMTP_SECRET)).ok().filter(|p| !p.is_empty())
}

pub fn owner_invite_code(conn: &Connection) -> Option<String> {
    std::fs::read_to_string(data_dir(conn)?.join(OWNER_INVITE)).ok().map(|c| c.trim().to_string()).filter(|c| !c.is_empty())
}

pub fn set_owner_invite_code(conn: &Connection, code: &str) -> rusqlite::Result<()> {
    let dir = data_dir(conn).ok_or(rusqlite::Error::InvalidQuery)?;
    write_secret(&dir.join(OWNER_INVITE), code).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

fn forget_owner_invite(conn: &Connection) {
    if let Some(dir) = data_dir(conn) {
        let _ = std::fs::remove_file(dir.join(OWNER_INVITE));
    }
}

pub fn set_smtp_pass(conn: &Connection, pass: &str) -> rusqlite::Result<()> {
    let dir = data_dir(conn).ok_or(rusqlite::Error::InvalidQuery)?;
    save_secret(&dir, pass).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

// ---------------------------------------------------------------------------
// Storage limit

pub const FULL: &str = "The community server is out of storage. Its owner can raise the limit in the server panel.";
const GB: i64 = 1024 * 1024 * 1024;
const DEFAULT_LIMIT_GB: i64 = 20;

/// Note files stored before sizes were tracked. A server that already holds more than
/// the default limit starts with room to spare.
fn count_files(conn: &Connection, dir: &Path) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    for e in std::fs::read_dir(dir.join("blobs")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.len() == 64 {
            let size = e.metadata().map(|m| m.len() as i64).unwrap_or(0);
            tx.execute("INSERT OR IGNORE INTO files (hash, size) VALUES (?1, ?2)", params![name, size])?;
        }
    }
    if meta(&tx, "storageLimitGb").is_none() {
        let gb = DEFAULT_LIMIT_GB.max(storage_used(&tx) * 3 / 2 / GB + 1);
        set_meta(&tx, "storageLimitGb", &gb.to_string())?;
    }
    tx.commit()
}

pub fn storage_limit_gb(conn: &Connection) -> i64 {
    meta(conn, "storageLimitGb").and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_LIMIT_GB)
}

/// Database and shared files (backups aren't counted; their number is limited).
fn storage_used(conn: &Connection) -> i64 {
    let one = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
    one("PRAGMA page_count") * one("PRAGMA page_size") + one("SELECT COALESCE(SUM(size), 0) FROM files")
}

pub fn storage_full(conn: &Connection, extra: i64) -> bool {
    storage_used(conn) + extra > storage_limit_gb(conn).saturating_mul(GB)
}

/// Make room for an upload. One member can use up to a quarter of the space.
pub fn reserve_file(conn: &Connection, user: &User, hash: &str, size: i64) -> Result<(), String> {
    if storage_full(conn, size) {
        return Err(FULL.into());
    }
    let mine: i64 = conn.query_row("SELECT COALESCE(SUM(size), 0) FROM files WHERE user_uid = ?1", [&user.uid], |r| r.get(0)).unwrap_or(0);
    if role_rank(&user.role) < 2 && mine + size > storage_limit_gb(conn).saturating_mul(GB) / 4 {
        return Err("You've used your share of this server's file storage. Its owner can raise the limit in the server panel.".into());
    }
    conn.execute("INSERT OR IGNORE INTO files (hash, size, user_uid) VALUES (?1, ?2, ?3)", params![hash, size, user.uid]).map_err(dberr)?;
    Ok(())
}

/// Whether a member may download a shared file: it's used (as an attachment or a
/// wallpaper) on a board they can open, or they uploaded it. Admins see every file.
pub fn blob_visible(conn: &Connection, user: &User, hash: &str) -> bool {
    if role_rank(&user.role) >= 2 {
        return true;
    }
    let mine: bool = conn.query_row("SELECT COUNT(*) > 0 FROM files WHERE hash = ?1 AND user_uid = ?2", params![hash, user.uid], |r| r.get(0)).unwrap_or(false);
    if mine {
        return true;
    }
    let boards: Vec<String> = conn
        .prepare(
            "SELECT DISTINCT board_uid FROM entities WHERE deleted = 0 AND \
               ((kind = 'attachment' AND json_extract(data, '$.blob') = ?1) OR (kind = 'board' AND json_extract(data, '$.wallpaper') = ?1))",
        )
        .and_then(|mut st| st.query_map([hash], |r| r.get(0))?.collect())
        .unwrap_or_default();
    boards.iter().any(|b| board_access(conn, user, b).is_some())
}

// ---------------------------------------------------------------------------
// Phone sign-ins: a link carries a one-time code, which the phone swaps for a token
// that only works for the phone page.

pub const PHONE_PREFIX: &str = "tp_";
const CODE_LIFE: i64 = 10 * 60_000;
const PHONE_LIFE: i64 = 90 * 86_400_000;

fn add_phone_token(conn: &Connection, secret: &str, uid: &str, is_code: bool) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM phone_tokens WHERE expires_at < ?1", [now()])?;
    conn.execute(
        "INSERT INTO phone_tokens (token_hash, user_uid, is_code, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![hash(secret), uid, is_code, now() + if is_code { CODE_LIFE } else { PHONE_LIFE }],
    )?;
    Ok(())
}

pub fn create_phone_code(conn: &Connection, uid: &str) -> rusqlite::Result<String> {
    let code = random_hex(20);
    add_phone_token(conn, &code, uid, true)?;
    Ok(code)
}

pub fn redeem_phone_code(conn: &Connection, code: &str) -> rusqlite::Result<Option<String>> {
    let uid: Option<String> = conn
        .query_row("DELETE FROM phone_tokens WHERE token_hash = ?1 AND is_code = 1 AND expires_at > ?2 RETURNING user_uid", params![hash(code), now()], |r| r.get(0))
        .optional()?;
    let Some(uid) = uid else { return Ok(None) };
    let token = format!("{PHONE_PREFIX}{}", random_hex(32));
    add_phone_token(conn, &token, &uid, false)?;
    Ok(Some(token))
}

pub fn user_by_phone_token(conn: &Connection, token: &str) -> Option<User> {
    // Phones stay signed in while they're used.
    let uid: String = conn
        .query_row(
            "UPDATE phone_tokens SET expires_at = ?2 WHERE token_hash = ?1 AND is_code = 0 AND expires_at > ?3 RETURNING user_uid",
            params![hash(token), now() + PHONE_LIFE, now()],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()?;
    user(conn, &uid)
}

/// Restoring a backup used to give every item the same revision, so apps missed
/// everything past the first page (`PULL_LIMIT`). Give such items their own again.
fn spread_revs(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "DROP TABLE IF EXISTS temp.same_rev;
         CREATE TEMP TABLE same_rev AS SELECT kind, uid FROM entities
           WHERE rev IN (SELECT rev FROM entities GROUP BY rev HAVING COUNT(*) > 1) ORDER BY rev;",
    )?;
    let base = meta(&tx, "rev").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let n = tx.execute(
        "UPDATE entities SET rev = ?1 + s.rowid FROM temp.same_rev s WHERE s.kind = entities.kind AND s.uid = entities.uid",
        [base],
    )?;
    if n > 0 {
        set_meta(&tx, "rev", &(base + n as i64).to_string())?;
    }
    tx.execute_batch("DROP TABLE temp.same_rev;")?;
    tx.commit()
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

/// Whether a token belongs to an active member.
pub fn active_token(conn: &Connection, token: &str) -> bool {
    if token.starts_with(PHONE_PREFIX) {
        return user_by_phone_token(conn, token).is_some_and(|u| u.status == "active");
    }
    conn.query_row("SELECT COUNT(*) > 0 FROM users WHERE token_hash = ?1 AND status = 'active'", [hash(token)], |r| r.get(0)).unwrap_or(false)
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

/// An invite is only as good as the person who made it: drop the ones whose creator
/// was removed or banned, or may no longer invite people for that role.
fn drop_orphan_invites(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM invites WHERE created_by IS NOT NULL AND NOT EXISTS (
           SELECT 1 FROM users u WHERE u.uid = invites.created_by AND u.status = 'active'
             AND (u.role = 'owner' OR (u.role = 'admin' AND invites.role != 'owner')))",
        [],
    )?;
    Ok(())
}

pub fn invites(conn: &Connection) -> rusqlite::Result<Vec<Invite>> {
    drop_orphan_invites(conn)?;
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
    // A new install can't be recognized, so at least the link they came in with stops working.
    tx.execute("DELETE FROM invites WHERE id = (SELECT invite_id FROM users WHERE uid = ?1)", [uid])?;
    tx.execute("DELETE FROM users WHERE uid = ?1", [uid])?;
    tx.execute("DELETE FROM api_keys WHERE created_by = ?1", [uid])?;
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
    drop_orphan_invites(conn).map_err(dberr)?;
    let tx = conn.unchecked_transaction().map_err(dberr)?;
    let inv: Option<(i64, String, i64, Option<i64>)> = tx
        .query_row("SELECT id, role, uses_left, expires_at FROM invites WHERE code_hash = ?1", [hash(code.trim())], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()
        .map_err(dberr)?;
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
        "INSERT INTO users (uid, name, color, role, token_hash, created_at, last_seen, avatar, avatar_rev, bio, device_hash, status, invite_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![uid, name, p.color, role, hash(&token), now(), avatar, if avatar.is_empty() { 0 } else { now() }, bio, device_hash, status, id],
    )
    .map_err(dberr)?;
    tx.execute("UPDATE invites SET uses_left = uses_left - 1 WHERE id = ?1", [id]).map_err(dberr)?;
    tx.commit().map_err(dberr)?;
    forget_owner_invite(conn);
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

const DATE_FIELDS: &[&str] = &["dueDate", "startDate"];

/// `YYYY-MM-DD`, optionally followed by a time (`T09:30`, `:00.000Z`, `+02:00`...). Empty is allowed.
pub fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    s.is_empty()
        || (b.len() >= 10
            && b.len() <= 40
            && b[..10].iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
            && b[10..].iter().all(|c| c.is_ascii_digit() || b"T :.+-Z".contains(c)))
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
        (Some((creator, 1)), "board") if !c.deleted => {
            // Re-sharing a board that was removed earlier. It stays its creator's: anyone
            // else taking it over could then restrict it to themselves.
            if !is_admin && creator.as_deref() != Some(user.uid.as_str()) {
                return Ok(Outcome::Rejected("Only admins or the board's owner can share it again".into()));
            }
            conn.execute("UPDATE boards SET deleted = 0 WHERE uid = ?1", [&c.board_uid])?;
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
        // Deleting a card takes everyone's comments on it along.
        let parent = if c.kind == "comment" { ("card", "cardUid") } else { ("comment", "commentUid") };
        let goes_with_parent = || c.deleted && (e.deleted || e.data[parent.1].as_str().and_then(|p| entity(conn, parent.0, p)).is_some_and(|p| p.deleted));
        if (c.kind == "comment" || c.kind == "reaction") && !is_admin && !goes_with_parent() {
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

    // People only speak for themselves: new comments, reactions and time entries carry
    // the sender's name or none (someone else's, copied along when a board is first
    // shared), and an edit never changes whose they are.
    let mut incoming = c.data.clone();
    // Dates are read by the server (digest, calendar feed): drop ones that aren't dates.
    if let Some(o) = incoming.as_object_mut() {
        o.retain(|k, v| !DATE_FIELDS.contains(&k.as_str()) || v.as_str().is_none_or(valid_date));
    }
    let owner_key = match c.kind.as_str() {
        "comment" => Some("authorUid"),
        "reaction" | "time_entry" => Some("memberUid"),
        _ => None,
    };
    if let (Some(k), Some(o), false) = (owner_key, incoming.as_object_mut(), c.deleted) {
        let before = existing.as_ref().filter(|e| !e.deleted).and_then(|e| e.data[k].as_str());
        if let Some(b) = before {
            o.insert(k.into(), Value::from(b));
        } else if o.get(k).and_then(|v| v.as_str()).is_some_and(|v| v != user.uid) {
            o.insert(k.into(), Value::Null);
        }
    }
    let data = serde_json::to_string(&incoming).unwrap_or(data);

    // Keep fields the sender doesn't know about (older apps send fewer fields), so
    // an edit from an old version never erases data added by a newer one.
    let data = match (&existing, c.deleted) {
        (Some(e), false) if !e.deleted => match (e.data.as_object(), incoming.as_object()) {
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
/// Recent changes on the boards this member can open.
pub fn activity(conn: &Connection, user: &User, limit: usize) -> rusqlite::Result<Vec<Value>> {
    let visible: std::collections::HashSet<String> = boards_for(conn, user)?.into_iter().map(|b| b.uid).collect();
    let mut st = conn.prepare(
        "SELECT e.kind, e.data, e.deleted, e.updated_at, e.board_uid, \
                b.name, COALESCE(u.name, (SELECT k.name FROM api_keys k WHERE e.updated_by = 'apikey_' || k.id)), u.uid \
         FROM entities e JOIN boards b ON b.uid = e.board_uid AND b.deleted = 0 LEFT JOIN users u ON u.uid = e.updated_by \
         WHERE e.kind IN ('board', 'list', 'card', 'comment', 'attachment') ORDER BY e.rev DESC",
    )?;
    let rows = st.query_map([], |r| {
        if !visible.contains(&r.get::<_, String>(4)?) {
            return Ok(None);
        }
        let data: Value = serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(Value::Null);
        let kind: String = r.get(0)?;
        let title = match kind.as_str() {
            "comment" => data["body"].as_str().map(|b| b.chars().take(80).collect::<String>()),
            _ => data["title"].as_str().or(data["name"].as_str()).map(String::from),
        };
        Ok(Some(json!({
            "kind": kind,
            "title": title,
            "deleted": r.get::<_, i64>(2)? != 0,
            "completed": data["completed"].as_bool().unwrap_or(false),
            "at": r.get::<_, i64>(3)?,
            "board": r.get::<_, String>(5)?,
            "by": r.get::<_, Option<String>>(6)?,
            "byUid": r.get::<_, Option<String>>(7)?,
        })))
    })?;
    rows.filter_map(Result::transpose).take(limit).collect()
}
