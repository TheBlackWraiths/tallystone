use crate::db::{self, Db};
use crate::error::{bad, AppResult};
use crate::models::*;
use crate::ops;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection};
use serde::Deserialize;
use std::collections::HashMap;
use tauri::State;

fn clean(name: &str) -> AppResult<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(bad("Name cannot be empty"));
    }
    Ok(n.to_string())
}

// ---------- Workspaces ----------

pub fn workspaces_impl(conn: &Connection) -> AppResult<Vec<Workspace>> {
    let mut stmt = conn.prepare(&format!("SELECT {} FROM workspaces ORDER BY starred DESC, position, id", Workspace::COLS))?;
    let rows = stmt.query_map([], Workspace::from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn list_workspaces(db: State<'_, Db>) -> AppResult<Vec<Workspace>> {
    workspaces_impl(&*db.conn()?)
}

#[tauri::command]
pub fn create_workspace(db: State<'_, Db>, name: String) -> AppResult<Workspace> {
    let name = clean(&name)?;
    let conn = db.conn()?;
    let pos: i64 = conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM workspaces", [], |r| r.get(0))?;
    conn.execute("INSERT INTO workspaces (name, position, created_at) VALUES (?1, ?2, ?3)", params![name, pos, db::now()])?;
    let id = conn.last_insert_rowid();
    if let Some(me) = db::current_member(&conn) {
        conn.execute("INSERT OR IGNORE INTO workspace_members (workspace_id, member_id, role) VALUES (?1, ?2, 'owner')", params![id, me])?;
    }
    Ok(conn.query_row(&format!("SELECT {} FROM workspaces WHERE id = ?1", Workspace::COLS), [id], Workspace::from_row)?)
}

#[tauri::command]
pub fn rename_workspace(db: State<'_, Db>, id: i64, name: String) -> AppResult<()> {
    let name = clean(&name)?;
    db.conn()?.execute("UPDATE workspaces SET name = ?1 WHERE id = ?2", params![name, id])?;
    Ok(())
}

#[tauri::command]
pub fn update_workspace(db: State<'_, Db>, id: i64, name: String, description: String, color: String) -> AppResult<()> {
    let name = clean(&name)?;
    db.conn()?.execute(
        "UPDATE workspaces SET name = ?1, description = ?2, color = ?3 WHERE id = ?4",
        params![name, description.trim(), color, id],
    )?;
    Ok(())
}

#[tauri::command]
pub fn toggle_star_workspace(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("UPDATE workspaces SET starred = 1 - starred WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn delete_workspace(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    db::remove_attachment_files(
        &conn,
        "a.card_id IN (SELECT c.id FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id WHERE b.workspace_id = ?1)",
        [id],
    )?;
    conn.execute("DELETE FROM workspaces WHERE id = ?1", [id])?;
    Ok(())
}

// ---------- Boards ----------

pub fn boards_impl(conn: &Connection) -> AppResult<Vec<Board>> {
    let mut stmt = conn.prepare(&format!("SELECT {} FROM boards ORDER BY position, id", Board::COLS))?;
    let rows = stmt.query_map([], Board::from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn list_boards(db: State<'_, Db>) -> AppResult<Vec<Board>> {
    boards_impl(&*db.conn()?)
}

#[tauri::command]
pub fn create_board(db: State<'_, Db>, workspace_id: i64, name: String, template_id: Option<i64>) -> AppResult<i64> {
    let name = clean(&name)?;
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let data = match template_id {
        Some(tid) => {
            let raw: String = tx.query_row("SELECT data FROM templates WHERE id = ?1", [tid], |r| r.get(0))?;
            serde_json::from_str(&raw)?
        }
        None => db::default_board_data(),
    };
    let id = db::create_board_from(&tx, workspace_id, &name, &data)?;
    tx.commit()?;
    Ok(id)
}

#[tauri::command]
pub fn update_board(db: State<'_, Db>, id: i64, name: String, description: String) -> AppResult<()> {
    let name = clean(&name)?;
    let conn = db.conn()?;
    let old: String = conn.query_row("SELECT name FROM boards WHERE id = ?1", [id], |r| r.get(0))?;
    conn.execute(
        "UPDATE boards SET name = ?1, description = ?2, updated_at = ?3 WHERE id = ?4",
        params![name, description, db::now(), id],
    )?;
    if old != name {
        db::log(&conn, id, None, &format!("renamed board to \"{name}\""))?;
    }
    Ok(())
}

#[tauri::command]
pub fn update_board_layout(db: State<'_, Db>, id: i64, background: String, default_view: String, list_width: i64) -> AppResult<()> {
    const VIEWS: [&str; 7] = ["kanban", "table", "calendar", "timeline", "list", "dashboard", "workload"];
    if !VIEWS.contains(&default_view.as_str()) {
        return Err(bad("Unknown view"));
    }
    db.conn()?.execute(
        "UPDATE boards SET background = ?1, default_view = ?2, list_width = ?3 WHERE id = ?4",
        params![background, default_view, list_width.clamp(220, 400), id],
    )?;
    Ok(())
}

#[tauri::command]
pub fn toggle_star_board(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("UPDATE boards SET starred = 1 - starred WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn archive_board(db: State<'_, Db>, id: i64, archived: bool) -> AppResult<()> {
    let conn = db.conn()?;
    conn.execute("UPDATE boards SET archived = ?1 WHERE id = ?2", params![archived, id])?;
    db::log(&conn, id, None, if archived { "archived the board" } else { "restored the board" })?;
    Ok(())
}

#[tauri::command]
pub fn duplicate_board(db: State<'_, Db>, id: i64, name: String, include_cards: bool) -> AppResult<i64> {
    let name = clean(&name)?;
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let src = tx.query_row(&format!("SELECT {} FROM boards WHERE id = ?1", Board::COLS), [id], Board::from_row)?;
    let t = db::now();
    let pos = db::next_position(&tx, "boards", "workspace_id", src.workspace_id)?;
    tx.execute(
        "INSERT INTO boards (workspace_id, name, description, position, background, default_view, list_width, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![src.workspace_id, name, src.description, pos, src.background, src.default_view, src.list_width, t],
    )?;
    let new_board = tx.last_insert_rowid();
    let mut label_map = HashMap::new();
    for l in board_labels(&tx, id)? {
        tx.execute("INSERT INTO labels (board_id, name, color) VALUES (?1, ?2, ?3)", params![new_board, l.name, l.color])?;
        label_map.insert(l.id, tx.last_insert_rowid());
    }
    let mut field_map = HashMap::new();
    for f in board_fields(&tx, id)? {
        tx.execute(
            "INSERT INTO custom_fields (board_id, name, kind, options, position) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_board, f.name, f.kind, serde_json::to_string(&f.options)?, f.position],
        )?;
        field_map.insert(f.id, tx.last_insert_rowid());
    }
    let lists = board_lists(&tx, id, false)?;
    for l in lists {
        tx.execute(
            "INSERT INTO lists (board_id, name, position, wip_limit, color, is_done) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![new_board, l.name, l.position, l.wip_limit, l.color, l.is_done],
        )?;
        let new_list = tx.last_insert_rowid();
        if !include_cards {
            continue;
        }
        for c in db::query_cards(&tx, "c.list_id = ?1 AND c.archived = 0", [l.id])? {
            tx.execute(
                "INSERT INTO cards (list_id, title, description, priority, due_date, start_date, completed, completed_at, estimate, recurrence, position, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![new_list, c.title, c.description, c.priority, c.due_date, c.start_date, c.completed, c.completed_at, c.estimate, c.recurrence, c.position, t],
            )?;
            let nc = tx.last_insert_rowid();
            ops::copy_card_relations(&tx, c.id, nc, true)?;
            for (old, new) in &label_map {
                tx.execute("UPDATE card_labels SET label_id = ?1 WHERE card_id = ?2 AND label_id = ?3", params![new, nc, old])?;
            }
            for (old, new) in &field_map {
                tx.execute("UPDATE card_field_values SET field_id = ?1 WHERE card_id = ?2 AND field_id = ?3", params![new, nc, old])?;
            }
        }
    }
    db::log(&tx, new_board, None, &format!("copied from \"{}\"", src.name))?;
    tx.commit()?;
    Ok(new_board)
}

#[tauri::command]
pub fn delete_board(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    db::remove_attachment_files(
        &conn,
        "a.card_id IN (SELECT c.id FROM cards c JOIN lists l ON l.id = c.list_id WHERE l.board_id = ?1)",
        [id],
    )?;
    // Deleting a shared board locally only unlinks it; it stays in the community.
    crate::sync::forget_board(&conn, id)?;
    conn.execute("DELETE FROM boards WHERE id = ?1", [id])?;
    Ok(())
}

pub fn board_lists(conn: &Connection, board_id: i64, archived: bool) -> AppResult<Vec<List>> {
    let mut stmt = conn.prepare(&format!("SELECT {} FROM lists WHERE board_id = ?1 AND archived = ?2 ORDER BY position", List::COLS))?;
    let rows = stmt.query_map(params![board_id, archived], List::from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn board_labels(conn: &Connection, board_id: i64) -> AppResult<Vec<Label>> {
    let mut stmt = conn.prepare("SELECT id, board_id, name, color FROM labels WHERE board_id = ?1 ORDER BY id")?;
    let rows = stmt
        .query_map([board_id], |r| Ok(Label { id: r.get(0)?, board_id: r.get(1)?, name: r.get(2)?, color: r.get(3)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn board_fields(conn: &Connection, board_id: i64) -> AppResult<Vec<CustomField>> {
    let mut stmt = conn.prepare("SELECT id, board_id, name, kind, options, position FROM custom_fields WHERE board_id = ?1 ORDER BY position, id")?;
    let rows = stmt
        .query_map([board_id], |r| {
            let raw: String = r.get(4)?;
            Ok(CustomField {
                id: r.get(0)?,
                board_id: r.get(1)?,
                name: r.get(2)?,
                kind: r.get(3)?,
                options: serde_json::from_str(&raw).unwrap_or_default(),
                position: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn workspace_members(conn: &Connection, workspace_id: i64) -> AppResult<Vec<WorkspaceMember>> {
    let mut stmt = conn.prepare(
        "SELECT m.id, m.name, m.email, m.color, wm.role FROM workspace_members wm JOIN members m ON m.id = wm.member_id \
         WHERE wm.workspace_id = ?1 ORDER BY CASE wm.role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 WHEN 'member' THEN 2 ELSE 3 END, m.name",
    )?;
    let rows = stmt
        .query_map([workspace_id], |r| {
            Ok(WorkspaceMember { member: Member { id: r.get(0)?, name: r.get(1)?, email: r.get(2)?, color: r.get(3)? }, role: r.get(4)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn board_data_impl(conn: &Connection, id: i64) -> AppResult<BoardData> {
    let board = conn.query_row(&format!("SELECT {} FROM boards WHERE id = ?1", Board::COLS), [id], Board::from_row)?;
    let lists = board_lists(conn, id, false)?;
    let cards = db::query_cards(conn, "l.board_id = ?1 AND c.archived = 0 AND l.archived = 0", [id])?;
    let labels = board_labels(conn, id)?;
    let members = workspace_members(conn, board.workspace_id)?;
    let fields = board_fields(conn, id)?;
    let mut stmt = conn.prepare(
        "SELECT v.card_id, v.field_id, v.value FROM card_field_values v JOIN custom_fields f ON f.id = v.field_id WHERE f.board_id = ?1",
    )?;
    let field_values = stmt
        .query_map([id], |r| Ok(FieldValue { card_id: r.get(0)?, field_id: r.get(1)?, value: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    let milestones = board_milestones(conn, id)?;
    Ok(BoardData { board, lists, cards, labels, members, fields, field_values, milestones })
}

pub fn board_milestones(conn: &Connection, board_id: i64) -> AppResult<Vec<Milestone>> {
    let mut stmt = conn.prepare(
        "SELECT id, board_id, name, due_date, completed FROM milestones WHERE board_id = ?1 ORDER BY due_date IS NULL, due_date, id",
    )?;
    let rows = stmt
        .query_map([board_id], |r| Ok(Milestone { id: r.get(0)?, board_id: r.get(1)?, name: r.get(2)?, due_date: r.get(3)?, completed: r.get(4)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn get_board_data(db: State<'_, Db>, id: i64) -> AppResult<BoardData> {
    board_data_impl(&*db.conn()?, id)
}

#[tauri::command]
pub fn list_board_activity(db: State<'_, Db>, board_id: i64, limit: Option<i64>) -> AppResult<Vec<Activity>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {} FROM activity WHERE board_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2",
        Activity::COLS
    ))?;
    let rows = stmt.query_map(params![board_id, limit.unwrap_or(100)], Activity::from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

// ---------- Search ----------

fn like(q: &str) -> String {
    format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}

pub fn search_impl(conn: &Connection, query: &str) -> AppResult<Vec<SearchResult>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(vec![]);
    }
    let pattern = like(q);
    let mut out = Vec::new();
    let queries = [
        ("board", "SELECT b.id, b.name, w.name, b.id, w.id FROM boards b JOIN workspaces w ON w.id = b.workspace_id \
            WHERE b.archived = 0 AND b.name LIKE ?1 ESCAPE '\\' ORDER BY b.updated_at DESC LIMIT 10"),
        ("list", "SELECT l.id, l.name, b.name, b.id, b.workspace_id FROM lists l JOIN boards b ON b.id = l.board_id \
            WHERE l.archived = 0 AND b.archived = 0 AND l.name LIKE ?1 ESCAPE '\\' LIMIT 10"),
        ("card", "SELECT c.id, c.title, b.name || ' / ' || l.name, b.id, b.workspace_id FROM cards c \
            JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id \
            WHERE c.archived = 0 AND b.archived = 0 AND (c.title LIKE ?1 ESCAPE '\\' OR c.description LIKE ?1 ESCAPE '\\' \
              OR EXISTS (SELECT 1 FROM comments m WHERE m.card_id = c.id AND m.body LIKE ?1 ESCAPE '\\')) \
            ORDER BY c.updated_at DESC LIMIT 30"),
    ];
    for (kind, sql) in queries {
        let mut stmt = conn.prepare(sql)?;
        for r in stmt.query_map([&pattern], |r| {
            Ok(SearchResult { kind: kind.into(), id: r.get(0)?, title: r.get(1)?, subtitle: r.get(2)?, board_id: r.get(3)?, workspace_id: r.get(4)? })
        })? {
            out.push(r?);
        }
    }
    Ok(out)
}

#[tauri::command]
pub fn search(db: State<'_, Db>, query: String) -> AppResult<Vec<SearchResult>> {
    search_impl(&*db.conn()?, &query)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchQuery {
    text: String,
    workspace_id: Option<i64>,
    board_id: Option<i64>,
    priorities: Vec<i64>,
    member_ids: Vec<i64>,
    label_names: Vec<String>,
    due: String,
    status: String,
    include_archived: bool,
    sort: String,
}

#[tauri::command]
pub fn advanced_search(db: State<'_, Db>, query: SearchQuery) -> AppResult<Vec<TaskRow>> {
    let conn = db.conn()?;
    let mut where_ = vec!["l.board_id IN (SELECT id FROM boards WHERE archived = 0)".to_string()];
    let mut p: Vec<Value> = Vec::new();
    let mut add = |clause: String, vals: Vec<Value>, p: &mut Vec<Value>| {
        let mut c = String::with_capacity(clause.len() + 8);
        let mut vals = vals.into_iter();
        for ch in clause.chars() {
            if ch == '?' {
                if let Some(v) = vals.next() {
                    p.push(v);
                    c.push_str(&format!("?{}", p.len()));
                    continue;
                }
            }
            c.push(ch);
        }
        where_.push(c);
    };
    if !query.include_archived {
        add("c.archived = 0 AND l.archived = 0".into(), vec![], &mut p);
    }
    let text = query.text.trim();
    if !text.is_empty() {
        let pat = like(text);
        add(
            "(c.title LIKE ? ESCAPE '\\' OR c.description LIKE ? ESCAPE '\\' OR EXISTS (SELECT 1 FROM comments m WHERE m.card_id = c.id AND m.body LIKE ? ESCAPE '\\') \
             OR EXISTS (SELECT 1 FROM checklist_items i WHERE i.card_id = c.id AND i.text LIKE ? ESCAPE '\\'))".into(),
            vec![Value::Text(pat.clone()), Value::Text(pat.clone()), Value::Text(pat.clone()), Value::Text(pat)],
            &mut p,
        );
    }
    if let Some(w) = query.workspace_id {
        add("l.board_id IN (SELECT id FROM boards WHERE workspace_id = ?)".into(), vec![Value::Integer(w)], &mut p);
    }
    if let Some(b) = query.board_id {
        add("l.board_id = ?".into(), vec![Value::Integer(b)], &mut p);
    }
    if !query.priorities.is_empty() {
        let list = query.priorities.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        add(format!("c.priority IN ({list})"), vec![], &mut p);
    }
    if !query.member_ids.is_empty() {
        let list = query.member_ids.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        add(format!("EXISTS (SELECT 1 FROM card_members cm WHERE cm.card_id = c.id AND cm.member_id IN ({list}))"), vec![], &mut p);
    }
    for name in &query.label_names {
        add(
            "EXISTS (SELECT 1 FROM card_labels cl JOIN labels lb ON lb.id = cl.label_id WHERE cl.card_id = c.id AND lower(lb.name) = lower(?))".into(),
            vec![Value::Text(name.clone())],
            &mut p,
        );
    }
    match query.status.as_str() {
        "open" => add("c.completed = 0".into(), vec![], &mut p),
        "done" => add("c.completed = 1".into(), vec![], &mut p),
        _ => {}
    }
    match query.due.as_str() {
        "overdue" => add("c.completed = 0 AND c.due_date < date('now','localtime')".into(), vec![], &mut p),
        "today" => add("c.due_date = date('now','localtime')".into(), vec![], &mut p),
        "week" => add("c.due_date BETWEEN date('now','localtime') AND date('now','localtime','+7 days')".into(), vec![], &mut p),
        "none" => add("c.due_date IS NULL".into(), vec![], &mut p),
        _ => {}
    }
    let order = match query.sort.as_str() {
        "due" => "c.due_date IS NULL, c.due_date, c.priority DESC",
        "priority" => "c.priority DESC, c.due_date IS NULL, c.due_date",
        "created" => "c.created_at DESC",
        _ => "c.updated_at DESC",
    };
    let rows = db::query_tasks(&conn, &where_.join(" AND "), &format!("{order} LIMIT 300"), params_from_iter(p.iter()))?;
    Ok(rows)
}

#[tauri::command]
pub fn list_saved_searches(db: State<'_, Db>) -> AppResult<Vec<SavedSearch>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT id, name, query, created_at FROM saved_searches ORDER BY name")?;
    let rows = stmt
        .query_map([], |r| Ok(SavedSearch { id: r.get(0)?, name: r.get(1)?, query: r.get(2)?, created_at: r.get(3)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn save_search(db: State<'_, Db>, name: String, query: String) -> AppResult<i64> {
    let name = clean(&name)?;
    let conn = db.conn()?;
    conn.execute("INSERT INTO saved_searches (name, query, created_at) VALUES (?1, ?2, ?3)", params![name, query, db::now()])?;
    Ok(conn.last_insert_rowid())
}

#[tauri::command]
pub fn delete_saved_search(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM saved_searches WHERE id = ?1", [id])?;
    Ok(())
}

// ---------- Templates ----------

#[tauri::command]
pub fn list_templates(db: State<'_, Db>) -> AppResult<Vec<Template>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT id, name, description, builtin, data FROM templates ORDER BY builtin DESC, id")?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?, r.get::<_, String>(4)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, description, builtin, raw) = row?;
        let data: TemplateData = serde_json::from_str(&raw).unwrap_or_default();
        out.push(Template {
            id,
            name,
            description,
            builtin,
            card_count: data.lists.iter().map(|l| l.cards.len()).sum(),
            list_names: data.lists.into_iter().map(|l| l.name).collect(),
        });
    }
    Ok(out)
}

#[tauri::command]
pub fn save_board_as_template(db: State<'_, Db>, board_id: i64, name: String, description: String, include_cards: bool) -> AppResult<()> {
    let name = clean(&name)?;
    let conn = db.conn()?;
    let labels = board_labels(&conn, board_id)?;
    let label_names: HashMap<i64, String> = labels.iter().map(|l| (l.id, l.name.clone())).collect();
    let mut data = TemplateData {
        labels: labels.iter().map(|l| TemplateLabel { name: l.name.clone(), color: l.color.clone() }).collect(),
        lists: Vec::new(),
    };
    for list in board_lists(&conn, board_id, false)? {
        let mut cards = Vec::new();
        if include_cards {
            for c in db::query_cards(&conn, "c.list_id = ?1 AND c.archived = 0", [list.id])? {
                let mut s = conn.prepare("SELECT text FROM checklist_items WHERE card_id = ?1 AND parent_id IS NULL ORDER BY position")?;
                let checklist = s.query_map([c.id], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
                cards.push(TemplateCard {
                    title: c.title,
                    description: c.description,
                    priority: c.priority,
                    labels: c.label_ids.iter().filter_map(|id| label_names.get(id).cloned()).collect(),
                    checklist,
                });
            }
        }
        data.lists.push(TemplateList { name: list.name, cards });
    }
    conn.execute(
        "INSERT INTO templates (name, description, builtin, data, created_at) VALUES (?1, ?2, 0, ?3, ?4)",
        params![name, description, serde_json::to_string(&data)?, db::now()],
    )?;
    Ok(())
}

#[tauri::command]
pub fn delete_template(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let n = db.conn()?.execute("DELETE FROM templates WHERE id = ?1 AND builtin = 0", [id])?;
    if n == 0 {
        return Err(bad("Built-in templates cannot be deleted"));
    }
    Ok(())
}

// ---------- Settings ----------

#[tauri::command]
pub fn get_settings(db: State<'_, Db>) -> AppResult<HashMap<String, String>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT key, value FROM settings WHERE key NOT IN ('apiToken')")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<HashMap<_, _>, _>>()?;
    Ok(rows)
}

#[tauri::command]
pub fn set_setting(db: State<'_, Db>, key: String, value: String) -> AppResult<()> {
    if key.starts_with("api") {
        return Err(bad("Use the API settings to change this value"));
    }
    db::set_setting(&*db.conn()?, &key, &value)
}
