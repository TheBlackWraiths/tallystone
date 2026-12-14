//! Dev-only mock data. Commands refuse to run in release builds.
use crate::db::{self, Db};
#[allow(unused_imports)]
use crate::error::{bad, AppResult};
use rusqlite::{params, Connection};
use tauri::State;

const DEMO_WORKSPACE: &str = "Demo";

fn dev_only() -> AppResult<()> {
    if cfg!(debug_assertions) {
        Ok(())
    } else {
        Err(bad("Demo data is only available in development builds"))
    }
}

/// (title, description, priority 0-4, due offset in days, completed, labels, checklist (text, done))
type MockCard = (&'static str, &'static str, i64, Option<i64>, bool, &'static [&'static str], &'static [(&'static str, bool)]);

struct MockBoard {
    name: &'static str,
    description: &'static str,
    starred: bool,
    labels: &'static [(&'static str, &'static str)],
    lists: &'static [(&'static str, &'static [MockCard])],
}

const BOARDS: &[MockBoard] = &[
    MockBoard {
        name: "Website Redesign",
        description: "Marketing site refresh for Q1.",
        starred: true,
        labels: &[("Design", "violet"), ("Frontend", "sky"), ("Content", "emerald"), ("Bug", "red"), ("Blocked", "rose"), ("SEO", "amber")],
        lists: &[
            ("Backlog", &[
                ("Audit current analytics", "Pull last 6 months of traffic and conversion data.", 1, None, false, &["SEO"], &[]),
                ("Competitor teardown", "Review 5 competitor sites for layout and messaging.", 2, Some(10), false, &["Design", "Content"], &[("Collect screenshots", true), ("Summarize patterns", false)]),
                ("Accessibility pass", "", 2, None, false, &["Frontend"], &[]),
                ("Cookie banner copy", "", 0, None, false, &["Content"], &[]),
                ("Evaluate CMS options", "Compare headless CMS pricing and editor UX.", 1, Some(21), false, &[], &[]),
            ]),
            ("Design", &[
                ("Homepage hero concepts", "Three directions: product shot, illustration, typographic.", 3, Some(2), false, &["Design"], &[("Moodboard", true), ("Wireframes", true), ("High-fidelity", false)]),
                ("Pricing page layout", "", 2, Some(5), false, &["Design"], &[]),
                ("Icon set refresh", "", 1, None, false, &["Design"], &[]),
            ]),
            ("In progress", &[
                ("Build navigation component", "Responsive header with mega-menu.", 3, Some(0), false, &["Frontend"], &[("Desktop layout", true), ("Mobile drawer", true), ("Keyboard support", false), ("Tests", false)]),
                ("Rewrite About page copy", "", 2, Some(-2), false, &["Content"], &[]),
                ("Fix footer overflow on Safari", "Links wrap incorrectly below 400px.", 4, Some(-1), false, &["Bug", "Frontend"], &[]),
                ("Image CDN migration", "Waiting on infra ticket.", 3, Some(3), false, &["Blocked"], &[]),
            ]),
            ("Review", &[
                ("Blog index page", "", 2, Some(1), false, &["Frontend"], &[("Pagination", true), ("Tag filter", true)]),
                ("Meta descriptions", "", 1, None, false, &["SEO", "Content"], &[]),
            ]),
            ("Done", &[
                ("Kickoff meeting", "", 0, Some(-14), true, &[], &[]),
                ("Brand guidelines review", "", 1, Some(-9), true, &["Design"], &[("Colors", true), ("Typography", true)]),
                ("Set up staging environment", "", 2, Some(-6), true, &["Frontend"], &[]),
            ]),
        ],
    },
    MockBoard {
        name: "Mobile App v2",
        description: "Sprint board for the v2 release.",
        starred: false,
        labels: &[("Bug", "red"), ("Feature", "sky"), ("Tech debt", "amber"), ("iOS", "slate"), ("Android", "teal")],
        lists: &[
            ("Sprint backlog", &[
                ("Offline mode", "Cache last 50 items and queue writes.", 3, Some(12), false, &["Feature"], &[("Storage layer", false), ("Sync queue", false), ("Conflict handling", false)]),
                ("Dark mode polish", "", 1, None, false, &["Feature", "iOS", "Android"], &[]),
                ("Upgrade networking library", "", 2, None, false, &["Tech debt"], &[]),
                ("Push notification settings", "", 2, Some(8), false, &["Feature"], &[]),
            ]),
            ("In progress", &[
                ("Crash on launch (Android 12)", "Null pointer in splash activity.", 4, Some(0), false, &["Bug", "Android"], &[("Reproduce", true), ("Fix", false)]),
                ("Onboarding flow", "", 3, Some(4), false, &["Feature"], &[("Screens", true), ("Animations", false), ("Analytics events", false)]),
            ]),
            ("QA", &[
                ("Biometric login", "", 3, Some(1), false, &["Feature", "iOS"], &[]),
            ]),
            ("Released", &[
                ("Settings screen rewrite", "", 2, Some(-20), true, &["Tech debt"], &[]),
                ("Fix keyboard overlap", "", 3, Some(-11), true, &["Bug", "iOS"], &[]),
            ]),
        ],
    },
    MockBoard {
        name: "Empty board",
        description: "For testing empty states.",
        starred: false,
        labels: &[("Misc", "slate")],
        lists: &[("To do", &[]), ("Doing", &[]), ("Done", &[])],
    },
];

fn insert_board(conn: &Connection, ws: i64, b: &MockBoard) -> AppResult<()> {
    let t = db::now();
    let pos = db::next_position(conn, "boards", "workspace_id", ws)?;
    conn.execute(
        "INSERT INTO boards (workspace_id, name, description, position, starred, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![ws, b.name, b.description, pos, b.starred, t],
    )?;
    let board_id = conn.last_insert_rowid();
    let mut label_ids = std::collections::HashMap::new();
    for (name, color) in b.labels {
        conn.execute("INSERT INTO labels (board_id, name, color) VALUES (?1, ?2, ?3)", params![board_id, name, color])?;
        label_ids.insert(*name, conn.last_insert_rowid());
    }
    for (li, (list_name, cards)) in b.lists.iter().enumerate() {
        conn.execute("INSERT INTO lists (board_id, name, position) VALUES (?1, ?2, ?3)", params![board_id, list_name, li as i64])?;
        let list_id = conn.last_insert_rowid();
        for (ci, (title, desc, prio, due, done, labels, checklist)) in cards.iter().enumerate() {
            // Spread created/updated times over the past weeks so "time ago" text varies.
            let created = t - ((ci as i64 + 1) * 3 + li as i64 * 7) * 3_600_000;
            conn.execute(
                "INSERT INTO cards (list_id, title, description, priority, due_date, completed, position, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, CASE WHEN ?5 IS NULL THEN NULL ELSE date('now', 'localtime', ?5 || ' days') END, ?6, ?7, ?8, ?8)",
                params![list_id, title, desc, prio, due.map(|d| format!("{d:+}")), done, ci as i64, created],
            )?;
            let card_id = conn.last_insert_rowid();
            for l in labels.iter() {
                if let Some(lid) = label_ids.get(l) {
                    conn.execute("INSERT INTO card_labels (card_id, label_id) VALUES (?1, ?2)", params![card_id, lid])?;
                }
            }
            for (ii, (text, d)) in checklist.iter().enumerate() {
                conn.execute(
                    "INSERT INTO checklist_items (card_id, text, done, position) VALUES (?1, ?2, ?3, ?4)",
                    params![card_id, text, d, ii as i64],
                )?;
            }
            conn.execute(
                "INSERT INTO activity (board_id, card_id, action, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![board_id, card_id, format!("created card \"{title}\""), created],
            )?;
        }
    }
    Ok(())
}

/// Replace the "Demo" workspace with fresh mock boards. Returns the workspace id.
#[tauri::command]
pub fn seed_demo_data(db: State<'_, Db>) -> AppResult<i64> {
    dev_only()?;
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    db::remove_attachment_files(
        &tx,
        "a.card_id IN (SELECT c.id FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id \
         JOIN workspaces w ON w.id = b.workspace_id WHERE w.name = ?1)",
        [DEMO_WORKSPACE],
    )?;
    tx.execute("DELETE FROM workspaces WHERE name = ?1", [DEMO_WORKSPACE])?;
    let pos: i64 = tx.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM workspaces", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO workspaces (name, position, created_at) VALUES (?1, ?2, ?3)",
        params![DEMO_WORKSPACE, pos, db::now()],
    )?;
    let ws = tx.last_insert_rowid();
    for b in BOARDS {
        insert_board(&tx, ws, b)?;
    }
    // Demo teammates, assigned round-robin so workload and My Tasks views have data.
    let mut team = Vec::new();
    if let Some(me) = db::current_member(&tx) {
        team.push(me);
    }
    for (name, color) in [("Alex Kim", "violet"), ("Sam Rivera", "emerald"), ("Jordan Lee", "amber")] {
        let existing: Option<i64> = tx.query_row("SELECT id FROM members WHERE name = ?1", [name], |r| r.get(0)).ok();
        let id = match existing {
            Some(id) => id,
            None => {
                tx.execute("INSERT INTO members (name, email, color, created_at) VALUES (?1, '', ?2, ?3)", params![name, color, db::now()])?;
                tx.last_insert_rowid()
            }
        };
        team.push(id);
    }
    for (i, m) in team.iter().enumerate() {
        let role = if i == 0 { "owner" } else if i == 3 { "viewer" } else { "member" };
        tx.execute("INSERT OR REPLACE INTO workspace_members (workspace_id, member_id, role) VALUES (?1, ?2, ?3)", params![ws, m, role])?;
    }
    let cards = db::ids(&tx, "SELECT c.id FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id WHERE b.workspace_id = ?1 ORDER BY c.id", [ws])?;
    for (i, c) in cards.iter().enumerate() {
        if i % 4 != 3 {
            tx.execute("INSERT OR IGNORE INTO card_members (card_id, member_id) VALUES (?1, ?2)", params![c, team[i % team.len()]])?;
        }
        if i % 3 == 0 {
            tx.execute("UPDATE cards SET estimate = ?1, start_date = date(COALESCE(due_date, date('now','localtime')), '-3 days') WHERE id = ?2", params![((i % 5) as i64 + 1) * 60, c])?;
        }
    }
    tx.execute("UPDATE cards SET completed_at = updated_at WHERE completed = 1 AND completed_at IS NULL", [])?;
    tx.commit()?;
    Ok(ws)
}

/// Remove the "Demo" workspace and everything in it.
#[tauri::command]
pub fn clear_demo_data(db: State<'_, Db>) -> AppResult<()> {
    dev_only()?;
    let conn = db.conn()?;
    db::remove_attachment_files(
        &conn,
        "a.card_id IN (SELECT c.id FROM cards c JOIN lists l ON l.id = c.list_id JOIN boards b ON b.id = l.board_id \
         JOIN workspaces w ON w.id = b.workspace_id WHERE w.name = ?1)",
        [DEMO_WORKSPACE],
    )?;
    conn.execute("DELETE FROM workspaces WHERE name = ?1", [DEMO_WORKSPACE])?;
    Ok(())
}
