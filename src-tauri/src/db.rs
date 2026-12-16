use crate::error::{AppError, AppResult};
use crate::models::*;
use rusqlite::{params, Connection, OptionalExtension, Params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Db(pub Mutex<Connection>);

impl Db {
    pub fn conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.0.lock().map_err(|_| AppError::Msg("Database is busy".into()))
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS workspaces (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS boards (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  position INTEGER NOT NULL DEFAULT 0,
  starred INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS lists (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  board_id INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  position INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS cards (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  list_id INTEGER NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
  title TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  priority INTEGER NOT NULL DEFAULT 0,
  due_date TEXT,
  completed INTEGER NOT NULL DEFAULT 0,
  archived INTEGER NOT NULL DEFAULT 0,
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS labels (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  board_id INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  name TEXT NOT NULL DEFAULT '',
  color TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS card_labels (
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
  PRIMARY KEY (card_id, label_id)
);
CREATE TABLE IF NOT EXISTS checklist_items (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  text TEXT NOT NULL,
  done INTEGER NOT NULL DEFAULT 0,
  position INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS attachments (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  path TEXT NOT NULL,
  size INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS activity (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  board_id INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  card_id INTEGER REFERENCES cards(id) ON DELETE SET NULL,
  action TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS templates (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  builtin INTEGER NOT NULL DEFAULT 0,
  data TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_boards_ws ON boards(workspace_id);
CREATE INDEX IF NOT EXISTS idx_lists_board ON lists(board_id);
CREATE INDEX IF NOT EXISTS idx_cards_list ON cards(list_id);
CREATE INDEX IF NOT EXISTS idx_checklist_card ON checklist_items(card_id);
CREATE INDEX IF NOT EXISTS idx_attach_card ON attachments(card_id);
CREATE INDEX IF NOT EXISTS idx_activity_board ON activity(board_id, created_at);
CREATE INDEX IF NOT EXISTS idx_activity_card ON activity(card_id);
"#;

const MIGRATION_V2: &str = r#"
CREATE TABLE IF NOT EXISTS members (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  email TEXT NOT NULL DEFAULT '',
  color TEXT NOT NULL DEFAULT 'slate',
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS workspace_members (
  workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
  member_id INTEGER NOT NULL REFERENCES members(id) ON DELETE CASCADE,
  role TEXT NOT NULL DEFAULT 'member',
  PRIMARY KEY (workspace_id, member_id)
);
CREATE TABLE IF NOT EXISTS milestones (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  board_id INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  due_date TEXT,
  completed INTEGER NOT NULL DEFAULT 0
);
ALTER TABLE workspaces ADD COLUMN description TEXT NOT NULL DEFAULT '';
ALTER TABLE workspaces ADD COLUMN color TEXT NOT NULL DEFAULT 'slate';
ALTER TABLE workspaces ADD COLUMN starred INTEGER NOT NULL DEFAULT 0;
ALTER TABLE boards ADD COLUMN background TEXT NOT NULL DEFAULT '';
ALTER TABLE boards ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
ALTER TABLE boards ADD COLUMN default_view TEXT NOT NULL DEFAULT 'kanban';
ALTER TABLE boards ADD COLUMN list_width INTEGER NOT NULL DEFAULT 272;
ALTER TABLE lists ADD COLUMN wip_limit INTEGER NOT NULL DEFAULT 0;
ALTER TABLE lists ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
ALTER TABLE lists ADD COLUMN color TEXT NOT NULL DEFAULT '';
ALTER TABLE lists ADD COLUMN is_done INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cards ADD COLUMN start_date TEXT;
ALTER TABLE cards ADD COLUMN estimate INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cards ADD COLUMN recurrence TEXT NOT NULL DEFAULT '';
ALTER TABLE cards ADD COLUMN milestone_id INTEGER REFERENCES milestones(id) ON DELETE SET NULL;
ALTER TABLE cards ADD COLUMN completed_at INTEGER;
ALTER TABLE checklist_items ADD COLUMN parent_id INTEGER REFERENCES checklist_items(id) ON DELETE CASCADE;
ALTER TABLE activity ADD COLUMN member_id INTEGER REFERENCES members(id) ON DELETE SET NULL;
CREATE TABLE IF NOT EXISTS card_members (
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  member_id INTEGER NOT NULL REFERENCES members(id) ON DELETE CASCADE,
  PRIMARY KEY (card_id, member_id)
);
CREATE TABLE IF NOT EXISTS comments (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  member_id INTEGER REFERENCES members(id) ON DELETE SET NULL,
  body TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS card_dependencies (
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  depends_on_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  PRIMARY KEY (card_id, depends_on_id)
);
CREATE TABLE IF NOT EXISTS card_links (
  a_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  b_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  PRIMARY KEY (a_id, b_id)
);
CREATE TABLE IF NOT EXISTS custom_fields (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  board_id INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  kind TEXT NOT NULL,
  options TEXT NOT NULL DEFAULT '[]',
  position INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS card_field_values (
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  field_id INTEGER NOT NULL REFERENCES custom_fields(id) ON DELETE CASCADE,
  value TEXT NOT NULL,
  PRIMARY KEY (card_id, field_id)
);
CREATE TABLE IF NOT EXISTS time_entries (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  member_id INTEGER REFERENCES members(id) ON DELETE SET NULL,
  started_at INTEGER NOT NULL,
  ended_at INTEGER,
  note TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS saved_searches (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  query TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS notifications (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL,
  title TEXT NOT NULL,
  body TEXT NOT NULL DEFAULT '',
  board_id INTEGER REFERENCES boards(id) ON DELETE CASCADE,
  card_id INTEGER REFERENCES cards(id) ON DELETE CASCADE,
  member_id INTEGER REFERENCES members(id) ON DELETE CASCADE,
  dedupe TEXT,
  read INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS automations (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  board_id INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  rule TEXT NOT NULL,
  run_count INTEGER NOT NULL DEFAULT 0,
  last_run_at INTEGER,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS automation_runs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  automation_id INTEGER NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
  card_id INTEGER REFERENCES cards(id) ON DELETE SET NULL,
  status TEXT NOT NULL,
  message TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS webhooks (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  url TEXT NOT NULL,
  events TEXT NOT NULL DEFAULT '*',
  enabled INTEGER NOT NULL DEFAULT 1,
  last_status TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS plan_items (
  date TEXT NOT NULL,
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  position INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (date, card_id)
);
CREATE INDEX IF NOT EXISTS idx_card_members_m ON card_members(member_id);
CREATE INDEX IF NOT EXISTS idx_comments_card ON comments(card_id);
CREATE INDEX IF NOT EXISTS idx_deps_on ON card_dependencies(depends_on_id);
CREATE INDEX IF NOT EXISTS idx_links_b ON card_links(b_id);
CREATE INDEX IF NOT EXISTS idx_time_card ON time_entries(card_id);
CREATE INDEX IF NOT EXISTS idx_notif_member ON notifications(member_id, read);
CREATE UNIQUE INDEX IF NOT EXISTS idx_notif_dedupe ON notifications(dedupe);
CREATE INDEX IF NOT EXISTS idx_auto_board ON automations(board_id);
CREATE INDEX IF NOT EXISTS idx_runs_auto ON automation_runs(automation_id, created_at);
CREATE INDEX IF NOT EXISTS idx_cards_due ON cards(due_date);
"#;

/// Tables that sync with a community server: (table, entity kind, columns whose change marks a row dirty).
/// Synced columns as of schema v3. Frozen: v3 triggers must only name columns that exist then.
const SYNC_TABLES_V3: &[(&str, &str, &str)] = &[
    ("boards", "board", "name, description, background, archived, default_view, list_width"),
    ("lists", "list", "name, position, wip_limit, archived, color, is_done, board_id"),
    ("labels", "label", "name, color"),
    ("cards", "card", "list_id, title, description, priority, due_date, completed, archived, position, start_date, estimate, recurrence, milestone_id, completed_at"),
    ("checklist_items", "checklist", "text, done, position, parent_id, card_id"),
    ("comments", "comment", "body"),
    ("milestones", "milestone", "name, due_date, completed"),
    ("custom_fields", "field", "name, kind, options, position"),
];

/// Synced tables, their kind and the columns whose changes are pushed.
pub const SYNC_TABLES: &[(&str, &str, &str)] = &[
    ("boards", "board", "name, description, background, archived, default_view, list_width, wallpaper, label_style, card_aging"),
    ("lists", "list", "name, position, wip_limit, archived, color, is_done, board_id"),
    ("labels", "label", "name, color"),
    ("cards", "card", "list_id, title, description, priority, due_date, completed, archived, position, start_date, estimate, recurrence, milestone_id, completed_at, cover, is_template"),
    ("checklist_items", "checklist", "text, done, position, parent_id, card_id"),
    ("comments", "comment", "body"),
    ("milestones", "milestone", "name, due_date, completed"),
    ("custom_fields", "field", "name, kind, options, position"),
    ("comment_reactions", "reaction", "emoji"),
    ("attachments", "attachment", "name, blob"),
    ("time_entries", "time_entry", "started_at, ended_at, note"),
];

/// Insert/delete sync triggers for a table that was created with sync columns.
fn row_triggers(t: &str, kind: &str) -> String {
    let active = "(SELECT applying FROM sync_ctl WHERE id = 1) = 0";
    format!(
        "CREATE TRIGGER IF NOT EXISTS sync_{t}_ins AFTER INSERT ON {t} WHEN {active} BEGIN
           UPDATE sync_ctl SET seq = seq + 1 WHERE id = 1;
           UPDATE {t} SET uid = COALESCE(uid, lower(hex(randomblob(16)))), sync_dirty = (SELECT seq FROM sync_ctl WHERE id = 1), sync_at = {NOW_MS} WHERE id = NEW.id;
         END;
         CREATE TRIGGER IF NOT EXISTS sync_{t}_del AFTER DELETE ON {t} WHEN {active} AND OLD.synced = 1 BEGIN
           INSERT OR REPLACE INTO sync_tombstones (kind, uid, deleted_at) VALUES ('{kind}', OLD.uid, {NOW_MS});
         END;"
    )
}

/// Trigger that marks a row dirty when one of its synced columns changes.
fn upd_trigger(t: &str, cols: &str) -> String {
    let active = "(SELECT applying FROM sync_ctl WHERE id = 1) = 0";
    format!(
        "CREATE TRIGGER IF NOT EXISTS sync_{t}_upd AFTER UPDATE OF {cols} ON {t} WHEN {active} BEGIN
           UPDATE sync_ctl SET seq = seq + 1 WHERE id = 1;
           UPDATE {t} SET sync_dirty = (SELECT seq FROM sync_ctl WHERE id = 1), sync_at = {NOW_MS} WHERE id = NEW.id;
         END;"
    )
}

/// Shared workspaces: which of your workspaces share every board in them, and
/// triggers that re-send a shared board when its workspace is renamed,
/// recolored or the board moves to another workspace. Safe to run again.
fn workspace_sync(conn: &Connection) -> AppResult<()> {
    let active = "(SELECT applying FROM sync_ctl WHERE id = 1) = 0";
    conn.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS sync_workspaces (
           workspace_id INTEGER PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
           community INTEGER NOT NULL DEFAULT 1
         );
         CREATE TRIGGER IF NOT EXISTS sync_boards_ws AFTER UPDATE OF workspace_id ON boards WHEN {active} BEGIN
           UPDATE sync_ctl SET seq = seq + 1 WHERE id = 1;
           UPDATE boards SET sync_dirty = (SELECT seq FROM sync_ctl WHERE id = 1), sync_at = {NOW_MS} WHERE id = NEW.id;
         END;
         CREATE TRIGGER IF NOT EXISTS sync_workspaces_upd AFTER UPDATE OF name, color ON workspaces WHEN {active} BEGIN
           UPDATE sync_ctl SET seq = seq + 1 WHERE id = 1;
           UPDATE boards SET sync_dirty = (SELECT seq FROM sync_ctl WHERE id = 1), sync_at = {NOW_MS}
             WHERE workspace_id = NEW.id AND id IN (SELECT board_id FROM sync_boards);
         END;"
    ))?;
    Ok(())
}

/// Pre-release builds created schema v5 before every v5 change existed. Add whatever
/// is missing; everything here is safe to run again.
fn repair_v5(conn: &Connection) -> AppResult<()> {
    let has = |t: &str, c: &str| -> AppResult<bool> {
        let mut st = conn.prepare(&format!("PRAGMA table_info({t})"))?;
        let cols = st.query_map([], |r| r.get::<_, String>(1))?.collect::<Result<Vec<_>, _>>()?;
        Ok(cols.iter().any(|x| x == c))
    };
    let columns: &[(&str, &str, &str)] = &[
        ("boards", "wallpaper", "TEXT NOT NULL DEFAULT ''"),
        ("boards", "label_style", "TEXT NOT NULL DEFAULT 'subtle'"),
        ("boards", "card_aging", "INTEGER NOT NULL DEFAULT 0"),
        ("boards", "swimlanes", "TEXT NOT NULL DEFAULT ''"),
        ("cards", "cover", "TEXT NOT NULL DEFAULT ''"),
        ("cards", "is_template", "INTEGER NOT NULL DEFAULT 0"),
        ("cards", "remind_at", "INTEGER"),
        ("cards", "snoozed_until", "INTEGER"),
        ("cards", "remind_repeat", "TEXT NOT NULL DEFAULT ''"),
        ("comments", "parent_id", "INTEGER REFERENCES comments(id) ON DELETE CASCADE"),
        ("attachments", "uid", "TEXT"),
        ("attachments", "blob", "TEXT NOT NULL DEFAULT ''"),
        ("attachments", "mime", "TEXT NOT NULL DEFAULT ''"),
        ("attachments", "sync_dirty", "INTEGER NOT NULL DEFAULT 0"),
        ("attachments", "sync_at", "INTEGER NOT NULL DEFAULT 0"),
        ("attachments", "synced", "INTEGER NOT NULL DEFAULT 0"),
        ("time_entries", "uid", "TEXT"),
        ("time_entries", "sync_dirty", "INTEGER NOT NULL DEFAULT 0"),
        ("time_entries", "sync_at", "INTEGER NOT NULL DEFAULT 0"),
        ("time_entries", "synced", "INTEGER NOT NULL DEFAULT 0"),
        // Several communities at once: which one a shared board belongs to,
        // and which communities a delete has reached.
        ("sync_boards", "community", "INTEGER NOT NULL DEFAULT 1"),
        ("sync_tombstones", "sent_to", "TEXT NOT NULL DEFAULT ''"),
        // Workspaces travel with shared boards: a global id, and for workspaces
        // that came from a community, which one (NULL for your own).
        ("workspaces", "uid", "TEXT"),
        ("workspaces", "community", "INTEGER"),
        // 1 = this computer shared the board (it decides the board's workspace).
        ("sync_boards", "origin", "INTEGER NOT NULL DEFAULT 0"),
    ];
    let mut changed = false;
    for (t, c, ddl) in columns {
        if !has(t, c)? {
            conn.execute_batch(&format!("ALTER TABLE {t} ADD COLUMN {c} {ddl};"))?;
            changed = true;
        }
    }
    workspace_sync(conn)?;
    let triggers: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND name = 'sync_time_entries_upd'", [], |r| r.get(0))?;
    if !changed && has("comment_reactions", "emoji")? && triggers == 1 {
        return Ok(());
    }
    // Re-run the idempotent parts of v5 (tables, indexes, triggers).
    let ddl: String = migration_v5()
        .lines()
        .filter(|l| !l.trim_start().starts_with("ALTER TABLE") && l.trim() != "UPDATE attachments SET uid = lower(hex(randomblob(16)));")
        .collect::<Vec<_>>()
        .join("\n");
    conn.execute_batch(&ddl)?;
    conn.execute("UPDATE attachments SET uid = lower(hex(randomblob(16))) WHERE uid IS NULL", [])?;
    conn.execute("UPDATE time_entries SET uid = lower(hex(randomblob(16))) WHERE uid IS NULL", [])?;
    Ok(())
}

/// v5: card covers and templates, reminders, board wallpaper and display options.
fn migration_v5() -> String {
    let mut sql = String::from(
        "ALTER TABLE boards ADD COLUMN wallpaper TEXT NOT NULL DEFAULT '';
         ALTER TABLE boards ADD COLUMN label_style TEXT NOT NULL DEFAULT 'subtle';
         ALTER TABLE boards ADD COLUMN card_aging INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE boards ADD COLUMN swimlanes TEXT NOT NULL DEFAULT '';
         ALTER TABLE cards ADD COLUMN cover TEXT NOT NULL DEFAULT '';
         ALTER TABLE cards ADD COLUMN is_template INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE cards ADD COLUMN remind_at INTEGER;
         ALTER TABLE cards ADD COLUMN snoozed_until INTEGER;
         ALTER TABLE cards ADD COLUMN remind_repeat TEXT NOT NULL DEFAULT '';
         CREATE TABLE IF NOT EXISTS goals (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
           title TEXT NOT NULL,
           description TEXT NOT NULL DEFAULT '',
           due_date TEXT,
           color TEXT NOT NULL DEFAULT 'sky',
           position INTEGER NOT NULL DEFAULT 0,
           created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS key_results (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           goal_id INTEGER NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
           title TEXT NOT NULL,
           kind TEXT NOT NULL DEFAULT 'number',
           start_value REAL NOT NULL DEFAULT 0,
           target REAL NOT NULL DEFAULT 100,
           current REAL NOT NULL DEFAULT 0,
           unit TEXT NOT NULL DEFAULT '',
           position INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS key_result_cards (
           key_result_id INTEGER NOT NULL REFERENCES key_results(id) ON DELETE CASCADE,
           card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
           PRIMARY KEY (key_result_id, card_id)
         );
         ALTER TABLE comments ADD COLUMN parent_id INTEGER REFERENCES comments(id) ON DELETE CASCADE;
         CREATE TABLE IF NOT EXISTS comment_reactions (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           comment_id INTEGER NOT NULL REFERENCES comments(id) ON DELETE CASCADE,
           member_id INTEGER REFERENCES members(id) ON DELETE CASCADE,
           emoji TEXT NOT NULL,
           created_at INTEGER NOT NULL,
           uid TEXT,
           sync_dirty INTEGER NOT NULL DEFAULT 0,
           sync_at INTEGER NOT NULL DEFAULT 0,
           synced INTEGER NOT NULL DEFAULT 0
         );
         CREATE UNIQUE INDEX IF NOT EXISTS idx_comment_reactions_uid ON comment_reactions(uid);
         CREATE UNIQUE INDEX IF NOT EXISTS idx_comment_reactions_one ON comment_reactions(comment_id, member_id, emoji);
         ALTER TABLE attachments ADD COLUMN uid TEXT;
         ALTER TABLE attachments ADD COLUMN blob TEXT NOT NULL DEFAULT '';
         ALTER TABLE attachments ADD COLUMN mime TEXT NOT NULL DEFAULT '';
         UPDATE attachments SET uid = lower(hex(randomblob(16)));
         ALTER TABLE attachments ADD COLUMN sync_dirty INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE attachments ADD COLUMN sync_at INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE attachments ADD COLUMN synced INTEGER NOT NULL DEFAULT 0;
         CREATE UNIQUE INDEX IF NOT EXISTS idx_attachments_uid ON attachments(uid);
         ALTER TABLE time_entries ADD COLUMN uid TEXT;
         ALTER TABLE time_entries ADD COLUMN sync_dirty INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE time_entries ADD COLUMN sync_at INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE time_entries ADD COLUMN synced INTEGER NOT NULL DEFAULT 0;
         UPDATE time_entries SET uid = lower(hex(randomblob(16)));
         CREATE UNIQUE INDEX IF NOT EXISTS idx_time_entries_uid ON time_entries(uid);
         CREATE TRIGGER IF NOT EXISTS attachments_uid AFTER INSERT ON attachments WHEN NEW.uid IS NULL BEGIN
           UPDATE attachments SET uid = lower(hex(randomblob(16))) WHERE id = NEW.id;
         END;
        ",
    );
    for t in ["boards", "cards"] {
        let cols = SYNC_TABLES.iter().find(|(x, _, _)| *x == t).unwrap().2;
        sql += &format!("DROP TRIGGER IF EXISTS sync_{t}_upd;\n{}\n", upd_trigger(t, cols));
    }
    sql += &row_triggers("comment_reactions", "reaction");
    for (t, kind) in [("attachments", "attachment"), ("time_entries", "time_entry")] {
        let cols = SYNC_TABLES.iter().find(|(x, _, _)| *x == t).unwrap().2;
        sql += &row_triggers(t, kind);
        sql += &upd_trigger(t, cols);
    }
    sql
}

const NOW_MS: &str = "CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";

/// v3: global ids + change tracking for community sync. Triggers capture every
/// local edit, so commands don't need to know about sync at all.
fn migration_v3() -> String {
    let mut sql = String::from(
        "CREATE TABLE IF NOT EXISTS sync_ctl (id INTEGER PRIMARY KEY CHECK (id = 1), applying INTEGER NOT NULL DEFAULT 0, seq INTEGER NOT NULL DEFAULT 0);
         INSERT OR IGNORE INTO sync_ctl (id, applying, seq) VALUES (1, 0, 0);
         CREATE TABLE IF NOT EXISTS sync_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS sync_boards (board_id INTEGER PRIMARY KEY REFERENCES boards(id) ON DELETE CASCADE, cursor INTEGER NOT NULL DEFAULT 0, linked_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS sync_tombstones (kind TEXT NOT NULL, uid TEXT NOT NULL, deleted_at INTEGER NOT NULL, PRIMARY KEY (kind, uid));
         CREATE TABLE IF NOT EXISTS sync_pending (kind TEXT NOT NULL, uid TEXT NOT NULL, board_uid TEXT NOT NULL, data TEXT NOT NULL, updated_at INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (kind, uid));
         ALTER TABLE members ADD COLUMN uid TEXT;
         CREATE UNIQUE INDEX IF NOT EXISTS idx_members_uid ON members(uid);
        ",
    );
    let active = "(SELECT applying FROM sync_ctl WHERE id = 1) = 0";
    let bump = format!("UPDATE sync_ctl SET seq = seq + 1 WHERE id = 1;");
    let mark = |table: &str, id_expr: &str| {
        format!(
            "UPDATE {table} SET sync_dirty = (SELECT seq FROM sync_ctl WHERE id = 1), sync_at = {NOW_MS} WHERE id = {id_expr};"
        )
    };
    for (t, kind, cols) in SYNC_TABLES_V3 {
        sql += &format!(
            "ALTER TABLE {t} ADD COLUMN uid TEXT;
             ALTER TABLE {t} ADD COLUMN sync_dirty INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE {t} ADD COLUMN sync_at INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE {t} ADD COLUMN synced INTEGER NOT NULL DEFAULT 0;
             UPDATE {t} SET uid = lower(hex(randomblob(16))), sync_at = {NOW_MS};
             CREATE UNIQUE INDEX IF NOT EXISTS idx_{t}_uid ON {t}(uid);
             CREATE TRIGGER IF NOT EXISTS sync_{t}_ins AFTER INSERT ON {t} WHEN {active} BEGIN
               {bump}
               UPDATE {t} SET uid = COALESCE(uid, lower(hex(randomblob(16)))), sync_dirty = (SELECT seq FROM sync_ctl WHERE id = 1), sync_at = {NOW_MS} WHERE id = NEW.id;
             END;
             CREATE TRIGGER IF NOT EXISTS sync_{t}_upd AFTER UPDATE OF {cols} ON {t} WHEN {active} BEGIN
               {bump}
               {m}
             END;
             CREATE TRIGGER IF NOT EXISTS sync_{t}_del AFTER DELETE ON {t} WHEN {active} AND OLD.synced = 1 BEGIN
               INSERT OR REPLACE INTO sync_tombstones (kind, uid, deleted_at) VALUES ('{kind}', OLD.uid, {NOW_MS});
             END;
            ",
            m = mark(t, "NEW.id")
        );
    }
    // Join tables belong to their card: any change marks the card dirty.
    for (t, ops) in [
        ("card_labels", ["INSERT", "DELETE", ""]),
        ("card_members", ["INSERT", "DELETE", ""]),
        ("card_dependencies", ["INSERT", "DELETE", ""]),
        ("card_field_values", ["INSERT", "DELETE", "UPDATE"]),
    ] {
        for op in ops.iter().filter(|o| !o.is_empty()) {
            let row = if *op == "DELETE" { "OLD" } else { "NEW" };
            sql += &format!(
                "CREATE TRIGGER IF NOT EXISTS sync_{t}_{o} AFTER {op} ON {t} WHEN {active} BEGIN
                   {bump}
                   {m}
                 END;
                ",
                o = op.to_lowercase(),
                m = mark("cards", &format!("{row}.card_id"))
            );
        }
    }
    sql
}

const MIGRATION_V4: &str = r#"
ALTER TABLE members ADD COLUMN avatar TEXT NOT NULL DEFAULT '';
ALTER TABLE members ADD COLUMN avatar_rev INTEGER NOT NULL DEFAULT 0;
ALTER TABLE members ADD COLUMN bio TEXT NOT NULL DEFAULT '';
ALTER TABLE webhooks ADD COLUMN name TEXT NOT NULL DEFAULT '';
ALTER TABLE webhooks ADD COLUMN format TEXT NOT NULL DEFAULT 'json';
CREATE TABLE IF NOT EXISTS webhook_deliveries (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  webhook_id INTEGER NOT NULL REFERENCES webhooks(id) ON DELETE CASCADE,
  event TEXT NOT NULL,
  ok INTEGER NOT NULL,
  status TEXT NOT NULL,
  duration_ms INTEGER NOT NULL DEFAULT 0,
  payload TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_deliveries_hook ON webhook_deliveries(webhook_id, created_at);
UPDATE settings SET value = 'dark' WHERE key = 'theme' AND value = 'slate';
"#;

pub const SCHEMA_VERSION: i64 = 6;

pub fn open(path: &Path) -> AppResult<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;",
    )?;
    migrate(&conn)?;
    Ok(conn)
}

pub fn migrate(conn: &Connection) -> AppResult<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(AppError::Msg("This database was created by a newer version of the app".into()));
    }
    if version < 1 {
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch("PRAGMA user_version = 1")?;
    }
    if version < 2 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(MIGRATION_V2)?;
        tx.execute(
            "INSERT INTO members (name, email, color, created_at) VALUES ('You', '', 'sky', ?1)",
            [now()],
        )?;
        let me = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO workspace_members (workspace_id, member_id, role) SELECT id, ?1, 'owner' FROM workspaces",
            [me],
        )?;
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('currentMember', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [me.to_string()],
        )?;
        tx.execute("UPDATE cards SET completed_at = updated_at WHERE completed = 1", [])?;
        tx.execute_batch("PRAGMA user_version = 2")?;
        tx.commit()?;
    }
    if version < 3 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(&migration_v3())?;
        tx.execute_batch("PRAGMA user_version = 3")?;
        tx.commit()?;
    }
    if version < 4 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(MIGRATION_V4)?;
        tx.execute_batch("PRAGMA user_version = 4")?;
        tx.commit()?;
    }
    if version < 5 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(&migration_v5())?;
        tx.execute_batch("PRAGMA user_version = 5")?;
        tx.commit()?;
    }
    repair_v5(conn)?;
    if version < 6 {
        // Cards gained automatic picture covers: give existing cards with pictures
        // and no cover their first picture, as new uploads now do.
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "UPDATE cards SET cover = 'image:' || (
                SELECT a.id FROM attachments a WHERE a.card_id = cards.id AND (
                    lower(a.name) GLOB '*.png' OR lower(a.name) GLOB '*.jpg' OR lower(a.name) GLOB '*.jpeg'
                    OR lower(a.name) GLOB '*.gif' OR lower(a.name) GLOB '*.webp' OR lower(a.name) GLOB '*.bmp')
                ORDER BY a.created_at, a.id LIMIT 1)
             WHERE cover = '' AND EXISTS (
                SELECT 1 FROM attachments a WHERE a.card_id = cards.id AND (
                    lower(a.name) GLOB '*.png' OR lower(a.name) GLOB '*.jpg' OR lower(a.name) GLOB '*.jpeg'
                    OR lower(a.name) GLOB '*.gif' OR lower(a.name) GLOB '*.webp' OR lower(a.name) GLOB '*.bmp'));
             PRAGMA user_version = 6;",
        )?;
        tx.commit()?;
    }
    // First run: add the welcome workspace once the schema is complete.
    if version < 1 {
        seed(conn)?;
    }
    Ok(())
}

pub fn setting(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// The member profile the local user is acting as.
pub fn current_member(conn: &Connection) -> Option<i64> {
    setting(conn, "currentMember").ok().flatten().and_then(|v| v.parse().ok())
}

pub fn log(conn: &Connection, board_id: i64, card_id: Option<i64>, action: &str) -> AppResult<()> {
    let t = now();
    conn.execute(
        "INSERT INTO activity (board_id, card_id, member_id, action, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![board_id, card_id, current_member(conn), action, t],
    )?;
    conn.execute("UPDATE boards SET updated_at = ?1 WHERE id = ?2", params![t, board_id])?;
    Ok(())
}

/// Insert an in-app notification. `dedupe` keys prevent duplicates (e.g. one reminder per card per day).
#[allow(clippy::too_many_arguments)]
pub fn notify(
    conn: &Connection,
    kind: &str,
    title: &str,
    body: &str,
    board_id: Option<i64>,
    card_id: Option<i64>,
    member_id: Option<i64>,
    dedupe: Option<String>,
) -> AppResult<bool> {
    let n = conn.execute(
        "INSERT OR IGNORE INTO notifications (kind, title, body, board_id, card_id, member_id, dedupe, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![kind, title, body, board_id, card_id, member_id, dedupe, now()],
    )?;
    Ok(n > 0)
}

pub fn ids<P: Params>(conn: &Connection, sql: &str, p: P) -> AppResult<Vec<i64>> {
    let mut stmt = conn.prepare(sql)?;
    let v = stmt.query_map(p, |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
    Ok(v)
}

/// Rewrite positions of the given ids in order.
pub fn reindex(conn: &Connection, table: &str, ids: &[i64]) -> AppResult<()> {
    let sql = format!("UPDATE {table} SET position = ?1 WHERE id = ?2");
    let mut stmt = conn.prepare(&sql)?;
    for (i, id) in ids.iter().enumerate() {
        stmt.execute(params![i as i64, id])?;
    }
    Ok(())
}

pub fn clean(text: &str) -> AppResult<String> {
    let t = text.trim();
    if t.is_empty() {
        return Err(AppError::Msg("Text cannot be empty".into()));
    }
    Ok(t.to_string())
}

pub fn board_of_list(conn: &Connection, list_id: i64) -> AppResult<i64> {
    Ok(conn.query_row("SELECT board_id FROM lists WHERE id = ?1", [list_id], |r| r.get(0))?)
}

pub fn board_of_card(conn: &Connection, card_id: i64) -> AppResult<i64> {
    Ok(conn.query_row(
        "SELECT l.board_id FROM cards c JOIN lists l ON l.id = c.list_id WHERE c.id = ?1",
        [card_id],
        |r| r.get(0),
    )?)
}

/// Load cards plus their label and member ids.
pub fn query_cards<P: Params>(conn: &Connection, filter: &str, p: P) -> AppResult<Vec<Card>> {
    query_cards_ordered(conn, filter, "l.position, c.position", p)
}

pub fn query_cards_ordered<P: Params>(conn: &Connection, filter: &str, order: &str, p: P) -> AppResult<Vec<Card>> {
    let sql = format!("{} WHERE {} ORDER BY {}", Card::SELECT, filter, order);
    let mut stmt = conn.prepare(&sql)?;
    let mut cards = stmt.query_map(p, Card::from_row)?.collect::<Result<Vec<_>, _>>()?;
    if cards.is_empty() {
        return Ok(cards);
    }
    let id_list = cards.iter().map(|c| c.id.to_string()).collect::<Vec<_>>().join(",");
    let mut labels: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut members: HashMap<i64, Vec<i64>> = HashMap::new();
    for (table, col, map) in [("card_labels", "label_id", &mut labels), ("card_members", "member_id", &mut members)] {
        let mut stmt = conn.prepare(&format!("SELECT card_id, {col} FROM {table} WHERE card_id IN ({id_list})"))?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (c, v) = row?;
            map.entry(c).or_default().push(v);
        }
    }
    for c in cards.iter_mut() {
        if let Some(l) = labels.remove(&c.id) {
            c.label_ids = l;
        }
        if let Some(m) = members.remove(&c.id) {
            c.member_ids = m;
        }
    }
    Ok(cards)
}

/// Cards with board/list context for cross-board views.
pub fn query_tasks<P: Params>(conn: &Connection, filter: &str, order: &str, p: P) -> AppResult<Vec<TaskRow>> {
    let cards = query_cards_ordered(conn, filter, order, p)?;
    let mut out = Vec::with_capacity(cards.len());
    let mut stmt = conn.prepare_cached(
        "SELECT b.name, l.name, b.workspace_id FROM lists l JOIN boards b ON b.id = l.board_id WHERE l.id = ?1",
    )?;
    for card in cards {
        let (board_name, list_name, workspace_id) =
            stmt.query_row([card.list_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        out.push(TaskRow { card, board_name, list_name, workspace_id });
    }
    Ok(out)
}

pub fn card_refs<P: Params>(conn: &Connection, sql_ids: &str, p: P) -> AppResult<Vec<CardRef>> {
    let sql = format!(
        "SELECT c.id, c.title, c.completed, b.id, b.name, l.name FROM cards c JOIN lists l ON l.id = c.list_id \
         JOIN boards b ON b.id = l.board_id WHERE c.id IN ({sql_ids}) ORDER BY c.title"
    );
    let mut stmt = conn.prepare(&sql)?;
    let v = stmt
        .query_map(p, |r| {
            Ok(CardRef {
                id: r.get(0)?,
                title: r.get(1)?,
                completed: r.get(2)?,
                board_id: r.get(3)?,
                board_name: r.get(4)?,
                list_name: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn get_card(conn: &Connection, id: i64) -> AppResult<Card> {
    query_cards(conn, "c.id = ?1", [id])?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::Msg("Card not found".into()))
}

/// Delete attachment files on disk for attachments matching `filter` (SQL over attachments a).
/// Whether an attachment's path is a file this app stored. Paths can come from an
/// imported backup someone else made, so nothing else is ever read, opened or deleted.
pub fn own_file(conn: &Connection, path: &str) -> bool {
    let p = Path::new(path);
    let Some(root) = conn.path().and_then(|d| Path::new(d).parent()) else { return false };
    let plain = p.components().all(|c| !matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir));
    // ':' after the drive would name a hidden stream of another file.
    let stream = p.file_name().is_some_and(|n| n.to_string_lossy().contains(':'));
    plain && !stream && ["attachments", "blobs"].iter().any(|d| p.starts_with(root.join(d)))
}

pub fn remove_attachment_files<P: Params>(conn: &Connection, filter: &str, p: P) -> AppResult<()> {
    let mut stmt = conn.prepare(&format!("SELECT a.path FROM attachments a WHERE {filter}"))?;
    let paths = stmt
        .query_map(p, |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for path in paths {
        // Synced files live in the shared, content-addressed blobs folder; keep those.
        let p = std::path::Path::new(&path);
        if p.parent().and_then(|d| d.file_name()).is_some_and(|n| n == "blobs") {
            continue;
        }
        if own_file(conn, &path) {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

pub fn next_position(conn: &Connection, table: &str, parent_col: &str, parent: i64) -> AppResult<i64> {
    let sql =
        format!("SELECT COALESCE(MAX(position), -1) + 1 FROM {table} WHERE {parent_col} = ?1");
    Ok(conn.query_row(&sql, [parent], |r| r.get(0))?)
}

pub const DEFAULT_LABELS: &[(&str, &str)] = &[
    ("Bug", "red"),
    ("Feature", "sky"),
    ("Design", "violet"),
    ("Research", "amber"),
    ("Chore", "slate"),
];

/// Create a board in a workspace, populated from template data. Returns the new board id.
pub fn create_board_from(
    conn: &Connection,
    workspace_id: i64,
    name: &str,
    data: &TemplateData,
) -> AppResult<i64> {
    let t = now();
    let pos = next_position(conn, "boards", "workspace_id", workspace_id)?;
    conn.execute(
        "INSERT INTO boards (workspace_id, name, position, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![workspace_id, name, pos, t],
    )?;
    let board_id = conn.last_insert_rowid();
    let mut label_ids: HashMap<String, i64> = HashMap::new();
    for l in &data.labels {
        conn.execute(
            "INSERT INTO labels (board_id, name, color) VALUES (?1, ?2, ?3)",
            params![board_id, l.name, l.color],
        )?;
        label_ids.insert(l.name.clone(), conn.last_insert_rowid());
    }
    for (li, list) in data.lists.iter().enumerate() {
        conn.execute(
            "INSERT INTO lists (board_id, name, position) VALUES (?1, ?2, ?3)",
            params![board_id, list.name, li as i64],
        )?;
        let list_id = conn.last_insert_rowid();
        for (ci, card) in list.cards.iter().enumerate() {
            conn.execute(
                "INSERT INTO cards (list_id, title, description, priority, position, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![list_id, card.title, card.description, card.priority, ci as i64, t],
            )?;
            let card_id = conn.last_insert_rowid();
            for lname in &card.labels {
                if let Some(lid) = label_ids.get(lname) {
                    conn.execute(
                        "INSERT OR IGNORE INTO card_labels (card_id, label_id) VALUES (?1, ?2)",
                        params![card_id, lid],
                    )?;
                }
            }
            for (ii, item) in card.checklist.iter().enumerate() {
                conn.execute(
                    "INSERT INTO checklist_items (card_id, text, position) VALUES (?1, ?2, ?3)",
                    params![card_id, item, ii as i64],
                )?;
            }
        }
    }
    log(conn, board_id, None, &format!("created board \"{name}\""))?;
    Ok(board_id)
}

pub fn default_board_data() -> TemplateData {
    TemplateData {
        lists: lists(&["To do", "In progress", "Done"]),
        labels: labels(DEFAULT_LABELS),
    }
}

fn labels(list: &[(&str, &str)]) -> Vec<TemplateLabel> {
    list.iter()
        .map(|(n, c)| TemplateLabel { name: n.to_string(), color: c.to_string() })
        .collect()
}

fn lists(names: &[&str]) -> Vec<TemplateList> {
    names
        .iter()
        .map(|n| TemplateList { name: n.to_string(), cards: vec![] })
        .collect()
}

fn card(title: &str, desc: &str, priority: i64, labels: &[&str], checklist: &[&str]) -> TemplateCard {
    TemplateCard {
        title: title.into(),
        description: desc.into(),
        priority,
        labels: labels.iter().map(|s| s.to_string()).collect(),
        checklist: checklist.iter().map(|s| s.to_string()).collect(),
    }
}

fn seed(conn: &Connection) -> AppResult<()> {
    let has: Option<i64> = conn
        .query_row("SELECT id FROM workspaces LIMIT 1", [], |r| r.get(0))
        .optional()?;
    if has.is_some() {
        return Ok(());
    }
    let t = now();
    let builtin = [
        ("Basic Kanban", "Simple three-column workflow.", default_board_data()),
        (
            "Sprint",
            "Agile sprint board with a review stage.",
            TemplateData {
                lists: lists(&["Backlog", "Sprint", "In progress", "Review", "Done"]),
                labels: labels(&[
                    ("Bug", "red"),
                    ("Feature", "sky"),
                    ("Tech debt", "amber"),
                    ("Blocked", "rose"),
                ]),
            },
        ),
        (
            "Product launch",
            "Project template with starter tasks.",
            TemplateData {
                lists: vec![
                    TemplateList {
                        name: "Planning".into(),
                        cards: vec![
                            card("Define launch goals", "", 3, &["Strategy"], &["Target metrics", "Audience", "Timeline"]),
                            card("Competitive research", "", 2, &["Research"], &[]),
                        ],
                    },
                    TemplateList {
                        name: "Building".into(),
                        cards: vec![card("Landing page", "", 2, &["Design"], &["Copy", "Visuals", "Analytics"])],
                    },
                    TemplateList {
                        name: "Launch".into(),
                        cards: vec![card("Announcement", "", 1, &["Marketing"], &[])],
                    },
                    TemplateList { name: "Done".into(), cards: vec![] },
                ],
                labels: labels(&[
                    ("Strategy", "violet"),
                    ("Research", "amber"),
                    ("Design", "sky"),
                    ("Marketing", "emerald"),
                ]),
            },
        ),
        (
            "Personal",
            "Lightweight board for personal tasks.",
            TemplateData {
                lists: lists(&["Ideas", "This week", "Today", "Done"]),
                labels: labels(&[("Home", "emerald"), ("Work", "sky"), ("Health", "rose")]),
            },
        ),
    ];
    for (name, desc, data) in &builtin {
        conn.execute(
            "INSERT INTO templates (name, description, builtin, data, created_at) VALUES (?1, ?2, 1, ?3, ?4)",
            params![name, desc, serde_json::to_string(data)?, t],
        )?;
    }

    conn.execute(
        "INSERT INTO workspaces (name, position, created_at) VALUES ('Personal', 0, ?1)",
        [t],
    )?;
    let ws = conn.last_insert_rowid();
    let welcome = TemplateData {
        lists: vec![
            TemplateList {
                name: "To do".into(),
                cards: vec![
                    card(
                        "Welcome to Tallystone",
                        "Click a card to open its details. Drag cards between lists to reorder them.",
                        0,
                        &[],
                        &[],
                    ),
                    card(
                        "Try the keyboard shortcuts",
                        "Press ? to see all shortcuts. Ctrl+K opens search.",
                        1,
                        &["Feature"],
                        &["Ctrl+K search", "Ctrl+B sidebar", "N new card"],
                    ),
                ],
            },
            TemplateList {
                name: "In progress".into(),
                cards: vec![card(
                    "Right-click cards and lists",
                    "Context menus offer duplicate, archive, move and delete.",
                    2,
                    &["Design"],
                    &[],
                )],
            },
            TemplateList {
                name: "Done".into(),
                cards: vec![card("Install the app", "", 0, &["Chore"], &[])],
            },
        ],
        labels: labels(DEFAULT_LABELS),
    };
    create_board_from(conn, ws, "Getting Started", &welcome)?;
    Ok(())
}

#[cfg(test)]
mod repair_tests {
    use super::*;

    #[test]
    fn only_touches_its_own_files() {
        let dir = std::env::temp_dir().join(format!("ts-own-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("attachments/1")).unwrap();
        let conn = open(&dir.join("data.db")).unwrap();
        let (mine, other) = (dir.join("attachments/1/a.txt"), dir.join("other.txt"));
        std::fs::write(&mine, "x").unwrap();
        std::fs::write(&other, "x").unwrap();
        let sneaky = dir.join("attachments").join("..").join("other.txt");
        let card: i64 = conn.query_row("SELECT id FROM cards LIMIT 1", [], |r| r.get(0)).unwrap();
        for p in [&mine, &other, &sneaky] {
            conn.execute("INSERT INTO attachments (card_id, name, path, size, created_at) VALUES (?1, 'a', ?2, 1, 1)", params![card, p.to_string_lossy()]).unwrap();
        }
        assert!(own_file(&conn, &mine.to_string_lossy()));
        assert!(!own_file(&conn, &sneaky.to_string_lossy()));
        remove_attachment_files(&conn, "a.card_id = ?1", [card]).unwrap();
        assert!(!mine.exists());
        assert!(other.exists());
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A database stuck on an early draft of v5 (missing later columns/tables) is repaired on open.
    #[test]
    fn repairs_partial_v5() {
        let dir = std::env::temp_dir().join(format!("ts-repair-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.db");
        let _ = std::fs::remove_file(&path);
        {
            let conn = open(&path).unwrap();
            // Simulate the draft: drop what later v5 added.
            conn.execute_batch(
                "DROP TABLE comment_reactions; DROP TABLE key_result_cards; DROP TABLE key_results; DROP TABLE goals;
                 ALTER TABLE comments DROP COLUMN parent_id; ALTER TABLE cards DROP COLUMN remind_repeat;",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        conn.query_row("SELECT parent_id FROM comments LIMIT 1", [], |_| Ok(())).ok();
        conn.prepare("SELECT parent_id FROM comments").unwrap();
        conn.prepare("SELECT remind_repeat FROM cards").unwrap();
        conn.prepare("SELECT emoji FROM comment_reactions").unwrap();
        conn.prepare("SELECT title FROM goals").unwrap();
        // Attachment insert trigger still works.
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name='attachments_uid'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
