//! Backups, restore, full JSON export/import, board sharing files, CSV and Trello import.
use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use crate::models::*;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{params, params_from_iter, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[path = "importers.rs"]
mod importers;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

/// Tables in dependency order (parents first).
const TABLES: &[&str] = &[
    "settings", "templates", "members", "workspaces", "workspace_members", "boards", "milestones", "lists", "labels",
    "custom_fields", "cards", "card_labels", "card_members", "card_field_values", "checklist_items", "attachments",
    "comments", "card_dependencies", "card_links", "time_entries", "activity", "saved_searches", "notifications",
    "automations", "automation_runs", "webhooks", "plan_items", "comment_reactions", "goals", "key_results", "key_result_cards",
];

fn backup_dir(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = crate::data_dir(app)?.join("backups");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn stamp(conn: &Connection) -> AppResult<String> {
    Ok(conn.query_row("SELECT strftime('%Y%m%d-%H%M%S', 'now', 'localtime')", [], |r| r.get(0))?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    name: String,
    size: u64,
    created_at: i64,
    auto: bool,
}

pub fn make_backup(conn: &Connection, dir: &Path, auto: bool) -> AppResult<String> {
    let name = format!("{}{}.db", if auto { "auto-" } else { "backup-" }, stamp(conn)?);
    let path = dir.join(&name);
    if path.exists() {
        return Ok(name);
    }
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
    Ok(name)
}

/// Daily automatic backup on startup, keeping the 7 newest.
pub fn auto_backup(app: &AppHandle, conn: &Connection) -> AppResult<()> {
    if db::setting(conn, "autoBackup")?.as_deref() == Some("false") {
        return Ok(());
    }
    let dir = backup_dir(app)?;
    let last: i64 = db::setting(conn, "lastAutoBackup")?.and_then(|v| v.parse().ok()).unwrap_or(0);
    if db::now() - last < 20 * 3_600_000 {
        return Ok(());
    }
    make_backup(conn, &dir, true)?;
    db::set_setting(conn, "lastAutoBackup", &db::now().to_string())?;
    let mut autos: Vec<_> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("auto-") && n.ends_with(".db"))
        .collect();
    autos.sort();
    while autos.len() > 7 {
        let _ = std::fs::remove_file(dir.join(autos.remove(0)));
    }
    Ok(())
}

#[tauri::command]
pub fn create_backup(app: AppHandle, db: State<'_, Db>) -> AppResult<String> {
    make_backup(&*db.conn()?, &backup_dir(&app)?, false)
}

#[tauri::command]
pub fn list_backups(app: AppHandle) -> AppResult<Vec<BackupInfo>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(backup_dir(&app)?)?.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.ends_with(".db") {
            continue;
        }
        let meta = e.metadata()?;
        let created_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        out.push(BackupInfo { auto: name.starts_with("auto-"), name, size: meta.len(), created_at });
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

/// A plain file name in the backups folder: no folders, drive letters (`C:x.db`)
/// or other path tricks.
fn valid_backup_name(name: &str) -> bool {
    name.ends_with(".db")
        && !name.contains(['/', '\\', ':'])
        && name != ".db"
        && Path::new(name).file_name() == Some(std::ffi::OsStr::new(name))
}

fn backup_path(app: &AppHandle, name: &str) -> AppResult<PathBuf> {
    if !valid_backup_name(name) {
        return Err(bad("Invalid backup name"));
    }
    let p = backup_dir(app)?.join(name);
    if !p.exists() {
        return Err(bad("Backup not found"));
    }
    Ok(p)
}

/// Replace the live database with a backup. A safety backup is taken first.
#[tauri::command]
pub fn restore_backup(app: AppHandle, db: State<'_, Db>, name: String) -> AppResult<()> {
    let path = backup_path(&app, &name)?;
    let mut conn = db.conn()?;
    make_backup(&conn, &backup_dir(&app)?, false)?;
    conn.restore(rusqlite::MAIN_DB, &path, None::<fn(rusqlite::backup::Progress)>)?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    db::migrate(&conn)?;
    Ok(())
}

#[tauri::command]
pub fn delete_backup(app: AppHandle, name: String) -> AppResult<()> {
    std::fs::remove_file(backup_path(&app, &name)?)?;
    Ok(())
}

#[tauri::command]
pub fn open_data_folder(app: AppHandle) -> AppResult<()> {
    let dir = crate::data_dir(&app)?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| bad(e.to_string()))
}

// ---------- Full JSON export / import ----------

fn columns(conn: &Connection, table: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<Result<Vec<_>, _>>()?;
    Ok(cols)
}

/// Blank the address of every "post to webhook" action in an automation rule.
fn strip_rule_urls(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(o) => {
            if o.get("type").and_then(|t| t.as_str()) == Some("post_webhook") {
                if let Some(u) = o.get_mut("url") {
                    *u = json!("");
                }
            }
            o.values_mut().for_each(strip_rule_urls);
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(strip_rule_urls),
        _ => {}
    }
}

/// Remove secrets from an exported row: the local API password, and webhook
/// addresses (anyone with a Discord or Slack webhook URL can post to that channel).
fn scrub_row(table: &str, obj: &mut Map<String, serde_json::Value>) -> bool {
    match table {
        "settings" => match obj.get("key").and_then(|k| k.as_str()) {
            Some("apiToken") => return false,
            Some("digest") => {
                if let Some(mut cfg) = obj.get("value").and_then(|v| v.as_str()).and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok()) {
                    cfg["url"] = json!("");
                    cfg["enabled"] = json!(false);
                    obj.insert("value".into(), json!(cfg.to_string()));
                }
            }
            _ => {}
        },
        "webhooks" => {
            obj.insert("url".into(), json!(""));
            obj.insert("enabled".into(), json!(0));
        }
        "automations" => {
            if let Some(mut rule) = obj.get("rule").and_then(|v| v.as_str()).and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok()) {
                strip_rule_urls(&mut rule);
                obj.insert("rule".into(), json!(rule.to_string()));
            }
        }
        _ => {}
    }
    true
}

#[tauri::command]
pub fn export_all(db: State<'_, Db>, path: String) -> AppResult<()> {
    let conn = db.conn()?;
    let mut tables = Map::new();
    for t in TABLES {
        let cols = columns(&conn, t)?;
        let mut stmt = conn.prepare(&format!("SELECT * FROM {t}"))?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let mut obj = Map::new();
            for (i, c) in cols.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    ValueRef::Null => serde_json::Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(f) => json!(f),
                    ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    ValueRef::Blob(_) => serde_json::Value::Null,
                };
                obj.insert(c.clone(), v);
            }
            if scrub_row(t, &mut obj) {
                out.push(serde_json::Value::Object(obj));
            }
        }
        tables.insert(t.to_string(), serde_json::Value::Array(out));
    }
    let doc = json!({ "format": "tallystone-backup", "schemaVersion": db::SCHEMA_VERSION, "exportedAt": db::now(), "tables": tables });
    std::fs::write(path, serde_json::to_vec_pretty(&doc)?)?;
    Ok(())
}

/// What an import turned off for safety, so the app can ask the user to review it.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    /// Webhooks imported turned off.
    webhooks_disabled: i64,
    /// Automations imported turned off.
    automations_disabled: i64,
    /// The scheduled digest was turned off.
    digest_disabled: bool,
    /// A sentence to show the user, if anything was turned off.
    notice: Option<String>,
}

/// Replace all data with the contents of a full export. Webhooks, automations and
/// the digest come in turned off: a file from someone else could otherwise start
/// sending your cards to their server.
#[tauri::command]
pub fn import_all(app: AppHandle, db: State<'_, Db>, path: String) -> AppResult<ImportResult> {
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    // Files exported before the rename used the "slate-boards-backup" format name.
    if doc["format"] != "tallystone-backup" && doc["format"] != "slate-boards-backup" {
        return Err(bad("This file is not a Tallystone export"));
    }
    if doc["schemaVersion"].as_i64().unwrap_or(0) > db::SCHEMA_VERSION {
        return Err(bad("This export was made by a newer version of the app"));
    }
    let mut conn = db.conn()?;
    make_backup(&conn, &backup_dir(&app)?, false)?;
    // The local API's password stays this computer's own, whatever the file says.
    let api_token = db::setting(&conn, "apiToken")?;
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    // Suppress sync triggers: replacing local data must not look like deleting shared items.
    conn.execute("UPDATE sync_ctl SET applying = 1 WHERE id = 1", [])?;
    let result = (|| -> AppResult<ImportResult> {
        let tx = conn.transaction()?;
        for t in TABLES.iter().rev() {
            tx.execute(&format!("DELETE FROM {t}"), [])?;
        }
        for t in TABLES {
            let Some(rows) = doc["tables"][t].as_array() else { continue };
            let cols = columns(&tx, t)?;
            for row in rows {
                let Some(obj) = row.as_object() else { continue };
                let present: Vec<&String> = cols.iter().filter(|c| obj.contains_key(*c)).collect();
                if present.is_empty() {
                    continue;
                }
                let vals: Vec<Value> = present
                    .iter()
                    .map(|c| match &obj[*c] {
                        serde_json::Value::Null => Value::Null,
                        serde_json::Value::Bool(b) => Value::Integer(*b as i64),
                        serde_json::Value::Number(n) => n.as_i64().map(Value::Integer).unwrap_or_else(|| Value::Real(n.as_f64().unwrap_or(0.0))),
                        serde_json::Value::String(s) => Value::Text(s.clone()),
                        other => Value::Text(other.to_string()),
                    })
                    .collect();
                let names = present.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
                let marks = (1..=present.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
                tx.execute(&format!("INSERT INTO {t} ({names}) VALUES ({marks})"), params_from_iter(vals.iter()))?;
            }
        }
        tx.execute("DELETE FROM settings WHERE key = 'apiToken'", [])?;
        if let Some(t) = &api_token {
            db::set_setting(&tx, "apiToken", t)?;
        }
        let mut res = ImportResult {
            webhooks_disabled: tx.execute("UPDATE webhooks SET enabled = 0 WHERE enabled != 0", [])? as i64,
            automations_disabled: tx.execute("UPDATE automations SET enabled = 0 WHERE enabled != 0", [])? as i64,
            ..Default::default()
        };
        let mut digest = crate::digest::config(&tx);
        if digest.enabled {
            digest.enabled = false;
            db::set_setting(&tx, "digest", &serde_json::to_string(&digest)?)?;
            res.digest_disabled = true;
        }
        if res.webhooks_disabled > 0 || res.automations_disabled > 0 || res.digest_disabled {
            res.notice = Some("Webhooks, automations and the digest from the file were imported turned off. Review them in Settings before turning them back on.".into());
        }
        // Only files this app stored itself; a shared file with no path downloads again.
        let paths: Vec<(i64, String)> = {
            let mut st = tx.prepare("SELECT id, path FROM attachments WHERE path != ''")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            rows
        };
        for (id, path) in paths {
            if !db::own_file(&tx, &path) {
                tx.execute("UPDATE attachments SET path = '' WHERE id = ?1", [id])?;
            }
        }
        // Older exports have no sync ids; give every row one.
        for (t, _, _) in db::SYNC_TABLES {
            tx.execute(&format!("UPDATE {t} SET uid = lower(hex(randomblob(16))) WHERE uid IS NULL"), [])?;
        }
        // Re-pull shared boards from the community; per-row timestamps decide what wins.
        tx.execute("DELETE FROM sync_boards WHERE board_id NOT IN (SELECT id FROM boards)", [])?;
        tx.execute("UPDATE sync_boards SET cursor = 0", [])?;
        tx.execute("DELETE FROM sync_pending", [])?;
        tx.commit()?;
        Ok(res)
    })();
    conn.execute("UPDATE sync_ctl SET applying = 0 WHERE id = 1", [])?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    let res = result?;
    db::migrate(&conn)?;
    Ok(res)
}

// ---------- Board sharing format ----------

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BoardFile {
    format: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    background: String,
    #[serde(default)]
    labels: Vec<TemplateLabel>,
    #[serde(default)]
    fields: Vec<FieldFile>,
    lists: Vec<ListFile>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FieldFile {
    name: String,
    kind: String,
    #[serde(default)]
    options: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListFile {
    name: String,
    #[serde(default)]
    wip_limit: i64,
    #[serde(default)]
    color: String,
    #[serde(default)]
    is_done: bool,
    #[serde(default)]
    cards: Vec<CardFile>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct CardFile {
    title: String,
    description: String,
    priority: i64,
    due_date: Option<String>,
    start_date: Option<String>,
    completed: bool,
    estimate: i64,
    recurrence: String,
    labels: Vec<String>,
    checklist: Vec<(String, bool)>,
    fields: HashMap<String, String>,
    /// Member names; matched to existing people, others are skipped.
    assignees: Vec<String>,
}

#[tauri::command]
pub fn export_board(db: State<'_, Db>, board_id: i64, path: String) -> AppResult<()> {
    use crate::commands::workspace::{board_fields, board_labels, board_lists};
    let conn = db.conn()?;
    let b = conn.query_row(&format!("SELECT {} FROM boards WHERE id = ?1", Board::COLS), [board_id], Board::from_row)?;
    let labels = board_labels(&conn, board_id)?;
    let label_names: HashMap<i64, String> = labels.iter().map(|l| (l.id, l.name.clone())).collect();
    let fields = board_fields(&conn, board_id)?;
    let field_names: HashMap<i64, String> = fields.iter().map(|f| (f.id, f.name.clone())).collect();
    let mut st = conn.prepare("SELECT id, name FROM members")?;
    let member_names: HashMap<i64, String> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    drop(st);
    let mut lists = Vec::new();
    for l in board_lists(&conn, board_id, false)? {
        let mut cards = Vec::new();
        for c in db::query_cards(&conn, "c.list_id = ?1 AND c.archived = 0", [l.id])? {
            let mut s = conn.prepare("SELECT text, done FROM checklist_items WHERE card_id = ?1 ORDER BY parent_id IS NOT NULL, position")?;
            let checklist = s.query_map([c.id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            let mut s = conn.prepare("SELECT field_id, value FROM card_field_values WHERE card_id = ?1")?;
            let fv = s
                .query_map([c.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .filter_map(|(f, v)| field_names.get(&f).map(|n| (n.clone(), v)))
                .collect();
            cards.push(CardFile {
                title: c.title,
                description: c.description,
                priority: c.priority,
                due_date: c.due_date,
                start_date: c.start_date,
                completed: c.completed,
                estimate: c.estimate,
                recurrence: c.recurrence,
                labels: c.label_ids.iter().filter_map(|id| label_names.get(id).cloned()).collect(),
                checklist,
                fields: fv,
                assignees: c.member_ids.iter().filter_map(|id| member_names.get(id).cloned()).collect(),
            });
        }
        lists.push(ListFile { name: l.name, wip_limit: l.wip_limit, color: l.color, is_done: l.is_done, cards });
    }
    let file = BoardFile {
        format: "tallystone-board".into(),
        name: b.name,
        description: b.description,
        background: b.background,
        labels: labels.into_iter().map(|l| TemplateLabel { name: l.name, color: l.color }).collect(),
        fields: fields.into_iter().map(|f| FieldFile { name: f.name, kind: f.kind, options: f.options }).collect(),
        lists,
    };
    std::fs::write(path, serde_json::to_vec_pretty(&file)?)?;
    Ok(())
}

fn insert_board_file(conn: &Connection, workspace_id: i64, f: &BoardFile) -> AppResult<i64> {
    let t = db::now();
    let pos = db::next_position(conn, "boards", "workspace_id", workspace_id)?;
    conn.execute(
        "INSERT INTO boards (workspace_id, name, description, background, position, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![workspace_id, f.name, f.description, f.background, pos, t],
    )?;
    let board_id = conn.last_insert_rowid();
    let mut labels: HashMap<String, i64> = HashMap::new();
    for l in &f.labels {
        conn.execute("INSERT INTO labels (board_id, name, color) VALUES (?1, ?2, ?3)", params![board_id, l.name, l.color])?;
        labels.insert(l.name.to_lowercase(), conn.last_insert_rowid());
    }
    let mut fields: HashMap<String, i64> = HashMap::new();
    for (i, fd) in f.fields.iter().enumerate() {
        conn.execute(
            "INSERT INTO custom_fields (board_id, name, kind, options, position) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![board_id, fd.name, fd.kind, serde_json::to_string(&fd.options)?, i as i64],
        )?;
        fields.insert(fd.name.clone(), conn.last_insert_rowid());
    }
    for (li, l) in f.lists.iter().enumerate() {
        conn.execute(
            "INSERT INTO lists (board_id, name, position, wip_limit, color, is_done) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![board_id, l.name, li as i64, l.wip_limit, l.color, l.is_done],
        )?;
        let list_id = conn.last_insert_rowid();
        for (ci, c) in l.cards.iter().enumerate() {
            let title = if c.title.trim().is_empty() { "Untitled" } else { c.title.trim() };
            conn.execute(
                "INSERT INTO cards (list_id, title, description, priority, due_date, start_date, completed, completed_at, estimate, recurrence, position, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![list_id, title, c.description, c.priority.clamp(0, 4), c.due_date, c.start_date, c.completed, if c.completed { Some(t) } else { None }, c.estimate, c.recurrence, ci as i64, t],
            )?;
            let card_id = conn.last_insert_rowid();
            for name in &c.assignees {
                conn.execute(
                    "INSERT OR IGNORE INTO card_members (card_id, member_id) SELECT ?1, id FROM members WHERE lower(name) = lower(?2) LIMIT 1",
                    params![card_id, name.trim()],
                )?;
            }
            for name in &c.labels {
                if let Some(id) = labels.get(&name.to_lowercase()) {
                    conn.execute("INSERT OR IGNORE INTO card_labels (card_id, label_id) VALUES (?1, ?2)", params![card_id, id])?;
                }
            }
            for (ii, (text, done)) in c.checklist.iter().enumerate() {
                conn.execute(
                    "INSERT INTO checklist_items (card_id, text, done, position) VALUES (?1, ?2, ?3, ?4)",
                    params![card_id, text, done, ii as i64],
                )?;
            }
            for (name, value) in &c.fields {
                if let Some(fid) = fields.get(name) {
                    conn.execute("INSERT OR IGNORE INTO card_field_values (card_id, field_id, value) VALUES (?1, ?2, ?3)", params![card_id, fid, value])?;
                }
            }
        }
    }
    db::log(conn, board_id, None, &format!("imported board \"{}\"", f.name))?;
    Ok(board_id)
}

fn trello_color(c: &str) -> &'static str {
    match c {
        "red" => "red",
        "orange" | "yellow" => "amber",
        "green" | "lime" => "emerald",
        "blue" | "sky" => "sky",
        "purple" => "violet",
        "pink" => "rose",
        _ => "slate",
    }
}

/// Convert a Trello board JSON export into the native board format.
fn from_trello(v: &serde_json::Value) -> AppResult<BoardFile> {
    let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let labels_raw = arr("labels");
    let label_names: HashMap<String, String> = labels_raw
        .iter()
        .map(|l| {
            let name = l["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(l["color"].as_str().unwrap_or("Label")).to_string();
            (l["id"].as_str().unwrap_or("").to_string(), name)
        })
        .collect();
    let mut checklists: HashMap<String, Vec<(String, bool)>> = HashMap::new();
    for cl in arr("checklists") {
        let items = cl["checkItems"].as_array().cloned().unwrap_or_default();
        let entry = checklists.entry(cl["idCard"].as_str().unwrap_or("").to_string()).or_default();
        for it in items {
            entry.push((it["name"].as_str().unwrap_or("").to_string(), it["state"] == "complete"));
        }
    }
    let cards = arr("cards");
    let mut lists = Vec::new();
    for l in arr("lists").into_iter().filter(|l| l["closed"] != true) {
        let lid = l["id"].as_str().unwrap_or("");
        let mut list_cards: Vec<&serde_json::Value> = cards.iter().filter(|c| c["idList"] == lid && c["closed"] != true).collect();
        list_cards.sort_by(|a, b| a["pos"].as_f64().unwrap_or(0.0).total_cmp(&b["pos"].as_f64().unwrap_or(0.0)));
        lists.push(ListFile {
            name: l["name"].as_str().unwrap_or("List").to_string(),
            wip_limit: 0,
            color: String::new(),
            is_done: false,
            cards: list_cards
                .into_iter()
                .map(|c| CardFile {
                    title: c["name"].as_str().unwrap_or("").to_string(),
                    description: c["desc"].as_str().unwrap_or("").to_string(),
                    due_date: c["due"].as_str().map(|d| d.chars().take(10).collect()),
                    start_date: c["start"].as_str().map(|d| d.chars().take(10).collect()),
                    completed: c["dueComplete"] == true,
                    labels: c["idLabels"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|x| x.as_str().and_then(|id| label_names.get(id).cloned())).collect())
                        .unwrap_or_default(),
                    checklist: checklists.remove(c["id"].as_str().unwrap_or("")).unwrap_or_default(),
                    ..Default::default()
                })
                .collect(),
        });
    }
    Ok(BoardFile {
        format: "tallystone-board".into(),
        name: v["name"].as_str().unwrap_or("Imported board").to_string(),
        description: v["desc"].as_str().unwrap_or("").to_string(),
        background: String::new(),
        labels: labels_raw
            .iter()
            .map(|l| TemplateLabel {
                name: label_names.get(l["id"].as_str().unwrap_or("")).cloned().unwrap_or_default(),
                color: trello_color(l["color"].as_str().unwrap_or("")).to_string(),
            })
            .collect(),
        fields: vec![],
        lists,
    })
}

/// Import a board file (native format or a Trello JSON export) into a workspace.
#[tauri::command]
pub fn import_board(db: State<'_, Db>, workspace_id: i64, path: String) -> AppResult<i64> {
    let bytes = std::fs::read(&path)?;
    let file_name = std::path::Path::new(&path).file_stem().and_then(|s| s.to_str()).unwrap_or("Imported board").to_string();
    let file = if path.to_lowercase().ends_with(".csv") {
        let text = String::from_utf8_lossy(&bytes);
        let names: Vec<String> = db.conn()?.prepare("SELECT name FROM members")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        importers::from_csv(&text, &file_name, &names)?
    } else {
        let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| bad("The file is not valid JSON or CSV"))?;
        if v["format"] == "tallystone-board" || v["format"] == "slate-board" {
            serde_json::from_value(v)?
        } else if v["lists"].is_array() && v["cards"].is_array() {
            from_trello(&v)?
        } else if v["data"].is_array() {
            importers::from_asana_json(&v, &file_name)?
        } else {
            return Err(bad("Unrecognized file. Use a Tallystone or Trello JSON export, an Asana JSON export, or a CSV from Asana, Jira, Notion or a spreadsheet."));
        }
    };
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let id = insert_board_file(&tx, workspace_id, &file)?;
    tx.commit()?;
    Ok(id)
}

fn csv(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

#[tauri::command]
pub fn export_board_csv(db: State<'_, Db>, board_id: i64, path: String) -> AppResult<()> {
    let conn = db.conn()?;
    let lists: HashMap<i64, String> = crate::commands::workspace::board_lists(&conn, board_id, false)?.into_iter().map(|l| (l.id, l.name)).collect();
    let labels: HashMap<i64, String> = crate::commands::workspace::board_labels(&conn, board_id)?.into_iter().map(|l| (l.id, l.name)).collect();
    let mut stmt = conn.prepare("SELECT id, name FROM members")?;
    let members: HashMap<i64, String> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let mut out = String::from("\u{feff}Title,List,Priority,Labels,Assignees,Start,Due,Completed,Estimate (min),Logged (min),Description\r\n");
    for c in db::query_cards(&conn, "l.board_id = ?1 AND c.archived = 0 AND l.archived = 0", [board_id])? {
        let row = [
            csv(&c.title),
            csv(lists.get(&c.list_id).map(String::as_str).unwrap_or("")),
            crate::ops::PRIORITIES[c.priority.clamp(0, 4) as usize].to_string(),
            csv(&c.label_ids.iter().filter_map(|i| labels.get(i).cloned()).collect::<Vec<_>>().join("; ")),
            csv(&c.member_ids.iter().filter_map(|i| members.get(i).cloned()).collect::<Vec<_>>().join("; ")),
            c.start_date.unwrap_or_default(),
            c.due_date.unwrap_or_default(),
            if c.completed { "yes".into() } else { "no".into() },
            c.estimate.to_string(),
            c.time_spent.to_string(),
            csv(&c.description),
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    std::fs::write(path, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names_stay_in_the_folder() {
        assert!(valid_backup_name("backup-20261219-101010.db"));
        for bad in ["C:x.db", "..\\x.db", "../x.db", "a/b.db", "C:\\x.db", ".db", "x.txt", "", "\\\\server\\share\\x.db"] {
            assert!(!valid_backup_name(bad), "{bad}");
        }
    }

    #[test]
    fn exports_leave_secrets_out() {
        let mut token = json!({ "key": "apiToken", "value": "secret" }).as_object().unwrap().clone();
        assert!(!scrub_row("settings", &mut token));
        let mut digest = json!({ "key": "digest", "value": r#"{"enabled":true,"url":"https://hooks.slack.com/x","hour":9}"# }).as_object().unwrap().clone();
        assert!(scrub_row("settings", &mut digest));
        let cfg: serde_json::Value = serde_json::from_str(digest["value"].as_str().unwrap()).unwrap();
        assert_eq!((cfg["url"].as_str(), cfg["enabled"].as_bool(), cfg["hour"].as_i64()), (Some(""), Some(false), Some(9)));
        let mut hook = json!({ "url": "https://discord.com/api/webhooks/1/x", "enabled": 1 }).as_object().unwrap().clone();
        scrub_row("webhooks", &mut hook);
        assert_eq!(hook["url"], "");
        let rule = r#"{"actions":[{"type":"post_webhook","url":"https://x","text":"hi"},{"type":"archive"}]}"#;
        let mut auto = json!({ "rule": rule }).as_object().unwrap().clone();
        scrub_row("automations", &mut auto);
        let r: serde_json::Value = serde_json::from_str(auto["rule"].as_str().unwrap()).unwrap();
        assert_eq!(r["actions"][0]["url"], "");
        assert_eq!(r["actions"][0]["text"], "hi");
    }
}
