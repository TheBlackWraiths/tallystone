//! Teams and boards created on the server.
//!
//! Admins group members into teams (say "Dev" or "Staff"). A restricted board
//! can then let whole teams view or edit it, next to individual people, so a
//! team-only board is hidden from everyone else. Admins can also create boards
//! that belong to the community itself: `POST /api/v1/boards` registers the
//! board (with its access already set) before the app sends its contents, so a
//! restricted board is never visible to everyone, not even for a moment.

use super::{auth, db, err, ok, store, Ctx, Reply};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use tiny_http::{Method, Request};

pub(crate) const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS teams (
  uid TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  color TEXT NOT NULL DEFAULT 'slate',
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS team_members (
  team_uid TEXT NOT NULL,
  user_uid TEXT NOT NULL,
  PRIMARY KEY (team_uid, user_uid)
);
CREATE INDEX IF NOT EXISTS idx_team_members_user ON team_members(user_uid);
CREATE TABLE IF NOT EXISTS board_teams (
  board_uid TEXT NOT NULL,
  team_uid TEXT NOT NULL,
  role TEXT NOT NULL,
  PRIMARY KEY (board_uid, team_uid)
);
"#;

const COLORS: &[&str] = &["slate", "red", "amber", "emerald", "sky", "violet", "rose", "teal"];

/// A preset name or any `#rrggbb` color (stored in lowercase).
fn clean_color(v: &Value) -> Option<String> {
    let c = v.as_str()?;
    let hex = c.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    (hex || COLORS.contains(&c)).then(|| c.to_ascii_lowercase())
}

/// The best role any of the user's teams has on a board ("editor", "viewer").
pub fn team_role(conn: &Connection, board_uid: &str, user_uid: &str) -> Option<String> {
    conn.query_row(
        "SELECT MAX(CASE bt.role WHEN 'editor' THEN 2 WHEN 'viewer' THEN 1 ELSE 0 END)
         FROM board_teams bt JOIN team_members tm ON tm.team_uid = bt.team_uid
         WHERE bt.board_uid = ?1 AND tm.user_uid = ?2",
        [board_uid, user_uid],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
    .and_then(|n| match n {
        2 => Some("editor".to_string()),
        1 => Some("viewer".to_string()),
        _ => None,
    })
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare("SELECT uid, name, color FROM teams ORDER BY name COLLATE NOCASE")?;
    let teams: Vec<(String, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    let mut mst = conn.prepare("SELECT tm.user_uid FROM team_members tm JOIN users u ON u.uid = tm.user_uid WHERE tm.team_uid = ?1 ORDER BY u.name COLLATE NOCASE")?;
    let mut bst = conn.prepare("SELECT COUNT(*) FROM board_teams bt JOIN boards b ON b.uid = bt.board_uid WHERE bt.team_uid = ?1 AND b.deleted = 0")?;
    teams
        .into_iter()
        .map(|(uid, name, color)| {
            let members: Vec<String> = mst.query_map([&uid], |r| r.get(0))?.collect::<Result<_, _>>()?;
            let boards: i64 = bst.query_row([&uid], |r| r.get(0))?;
            Ok(json!({ "uid": uid, "name": name, "color": color, "members": members, "boards": boards }))
        })
        .collect()
}

pub fn board_teams(conn: &Connection, board_uid: &str) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare("SELECT bt.team_uid, bt.role FROM board_teams bt JOIN teams t ON t.uid = bt.team_uid WHERE bt.board_uid = ?1")?;
    let v = st.query_map([board_uid], |r| Ok(json!({ "uid": r.get::<_, String>(0)?, "role": r.get::<_, String>(1)? })))?.collect();
    v
}

/// Validate `[{uid, role}]` for a board's teams.
pub fn parse_board_teams(conn: &Connection, v: &Value) -> Result<Vec<(String, String)>, Reply> {
    let Some(arr) = v.as_array() else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for t in arr {
        let uid = t["uid"].as_str().unwrap_or("");
        let role = t["role"].as_str().unwrap_or("");
        if !["editor", "viewer"].contains(&role) {
            return Err(err(400, "Each team needs the editor or viewer role"));
        }
        let exists: bool = conn.query_row("SELECT COUNT(*) > 0 FROM teams WHERE uid = ?1", [uid], |r| r.get(0)).map_err(db)?;
        if !exists {
            return Err(err(400, "That team no longer exists"));
        }
        out.push((uid.to_string(), role.to_string()));
    }
    Ok(out)
}

pub fn set_board_teams(conn: &Connection, board_uid: &str, teams: &[(String, String)]) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM board_teams WHERE board_uid = ?1", [board_uid])?;
    for (uid, role) in teams {
        conn.execute("INSERT OR REPLACE INTO board_teams (board_uid, team_uid, role) VALUES (?1, ?2, ?3)", params![board_uid, uid, role])?;
    }
    Ok(())
}

/// "1 team", "3 teams".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn admin(conn: &Connection, req: &Request) -> Result<store::User, Reply> {
    let u = auth(conn, req)?;
    if store::role_rank(&u.role) < 2 {
        return Err(err(403, "Only admins can do that"));
    }
    Ok(u)
}

fn clean_name(v: &Value) -> Result<Option<String>, Reply> {
    match v.as_str() {
        None => Ok(None),
        Some(n) => {
            let n = n.trim();
            if n.is_empty() || n.chars().count() > 40 {
                return Err(err(400, "Team names need 1 to 40 characters"));
            }
            Ok(Some(n.to_string()))
        }
    }
}

fn set_members(conn: &Connection, team: &str, v: &Value) -> Result<usize, Reply> {
    let uids: Vec<String> = v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    for u in &uids {
        if store::user(conn, u).is_none() {
            return Err(err(400, "One of those people isn't in the community"));
        }
    }
    conn.execute("DELETE FROM team_members WHERE team_uid = ?1", [team]).map_err(db)?;
    for u in &uids {
        conn.execute("INSERT OR IGNORE INTO team_members (team_uid, user_uid) VALUES (?1, ?2)", params![team, u]).map_err(db)?;
    }
    Ok(uids.len())
}

pub(crate) fn route(_ctx: &Ctx, conn: &Connection, req: &Request, method: &Method, seg: &[&str], body: &str) -> Option<Result<Reply, Reply>> {
    let rest = match seg {
        ["api", "v1", "teams", rest @ ..] => rest,
        ["api", "v1", "boards"] if *method == Method::Post => return Some(create_board(conn, req, body)),
        _ => return None,
    };
    let parse = || serde_json::from_str::<Value>(if body.trim().is_empty() { "{}" } else { body }).map_err(|_| err(400, "Invalid request"));
    Some((|| match (method, rest) {
        (Method::Get, []) => {
            auth(conn, req)?;
            Ok(ok(json!({ "teams": list(conn).map_err(db)? })))
        }
        (Method::Post, []) => {
            let u = admin(conn, req)?;
            let r = parse()?;
            let name = clean_name(&r["name"])?.ok_or_else(|| err(400, "Give the team a name"))?;
            let taken: bool = conn.query_row("SELECT COUNT(*) > 0 FROM teams WHERE name = ?1 COLLATE NOCASE", [&name], |r| r.get(0)).map_err(db)?;
            if taken {
                return Err(err(400, "There's already a team with that name"));
            }
            let color = clean_color(&r["color"]).unwrap_or_else(|| "slate".into());
            let uid = store::random_hex(12);
            conn.execute("INSERT INTO teams (uid, name, color, created_at) VALUES (?1, ?2, ?3, ?4)", params![uid, name, color, store::now()]).map_err(db)?;
            let n = set_members(conn, &uid, &r["members"])?;
            store::log(conn, &u, "created team", &name, &count(n, "member", "members"));
            Ok(ok(json!({ "uid": uid, "teams": list(conn).map_err(db)? })))
        }
        (Method::Patch, [uid]) => {
            let u = admin(conn, req)?;
            let r = parse()?;
            let old: String = conn.query_row("SELECT name FROM teams WHERE uid = ?1", [uid], |r| r.get(0)).optional().map_err(db)?.ok_or_else(|| err(404, "Team not found"))?;
            if let Some(name) = clean_name(&r["name"])? {
                let taken: bool = conn
                    .query_row("SELECT COUNT(*) > 0 FROM teams WHERE name = ?1 COLLATE NOCASE AND uid != ?2", [&name, *uid], |r| r.get(0))
                    .map_err(db)?;
                if taken {
                    return Err(err(400, "There's already a team with that name"));
                }
                conn.execute("UPDATE teams SET name = ?1 WHERE uid = ?2", [&name, *uid]).map_err(db)?;
                if name != old {
                    store::log(conn, &u, "renamed team", &old, &name);
                }
            }
            if let Some(c) = clean_color(&r["color"]) {
                conn.execute("UPDATE teams SET color = ?1 WHERE uid = ?2", [c.as_str(), *uid]).map_err(db)?;
            }
            if !r["members"].is_null() {
                let n = set_members(conn, uid, &r["members"])?;
                store::log(conn, &u, "changed team members", &old, &count(n, "member", "members"));
            }
            Ok(ok(json!({ "teams": list(conn).map_err(db)? })))
        }
        (Method::Delete, [uid]) => {
            let u = admin(conn, req)?;
            let name: String = conn.query_row("SELECT name FROM teams WHERE uid = ?1", [uid], |r| r.get(0)).optional().map_err(db)?.ok_or_else(|| err(404, "Team not found"))?;
            conn.execute("DELETE FROM teams WHERE uid = ?1", [uid]).map_err(db)?;
            conn.execute("DELETE FROM team_members WHERE team_uid = ?1", [uid]).map_err(db)?;
            conn.execute("DELETE FROM board_teams WHERE team_uid = ?1", [uid]).map_err(db)?;
            store::log(conn, &u, "deleted team", &name, "");
            Ok(ok(json!({ "teams": list(conn).map_err(db)? })))
        }
        _ => Err(err(404, "Not found")),
    })())
}

/// `POST /api/v1/boards {uid, name, access, members, teams}`: register a board
/// that belongs to the community. The admin's app then sends its lists and cards.
fn create_board(conn: &Connection, req: &Request, body: &str) -> Result<Reply, Reply> {
    let u = admin(conn, req)?;
    let r: Value = serde_json::from_str(body).map_err(|_| err(400, "Invalid request"))?;
    let uid = r["uid"].as_str().unwrap_or("");
    if !store::valid_uid(uid) {
        return Err(err(400, "Invalid board id"));
    }
    let name = r["name"].as_str().map(str::trim).filter(|n| !n.is_empty() && n.chars().count() <= 100).ok_or_else(|| err(400, "Give the board a name"))?;
    let access = r["access"].as_str().unwrap_or("everyone");
    if !["everyone", "restricted"].contains(&access) {
        return Err(err(400, "Access must be everyone or restricted"));
    }
    let exists: bool = conn.query_row("SELECT COUNT(*) > 0 FROM boards WHERE uid = ?1", [uid], |r| r.get(0)).map_err(db)?;
    if exists {
        return Err(err(400, "A board with that id already exists"));
    }
    let teams = parse_board_teams(conn, &r["teams"])?;
    let mut members = Vec::new();
    for m in r["members"].as_array().cloned().unwrap_or_default() {
        let (mu, role) = (m["uid"].as_str().unwrap_or(""), m["role"].as_str().unwrap_or(""));
        if !["editor", "viewer"].contains(&role) || store::user(conn, mu).is_none() {
            return Err(err(400, "Each person needs the editor or viewer role"));
        }
        members.push((mu.to_string(), role.to_string()));
    }
    // The whole request holds the server's database lock, so nobody can see
    // the board before its access is in place.
    conn.execute("INSERT INTO boards (uid, name, created_by, created_at) VALUES (?1, ?2, ?3, ?4)", params![uid, name, u.uid, store::now()]).map_err(db)?;
    store::set_board_access(conn, uid, access, &members).map_err(db)?;
    set_board_teams(conn, uid, &teams).map_err(db)?;
    let who = if access == "everyone" { "everyone".to_string() } else { format!("{}, {}", count(teams.len(), "team", "teams"), count(members.len(), "person", "people")) };
    store::log(conn, &u, "created board", name, &who);
    Ok(ok(json!({ "ok": true, "uid": uid })))
}
