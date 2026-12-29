//! End-to-end checks of the community server over real HTTP: joining, roles,
//! sync and conflicts, board access, join approval, moderation log and extras.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use tallystone_server::{create_invite, start, Config};

struct Srv {
    port: u16,
}

impl Srv {
    fn call(&self, method: &str, path: &str, body: Option<Value>, token: Option<&str>) -> (u16, Value) {
        let (status, text) = self.raw(method, path, body.map(|b| b.to_string()), token, &[]);
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    fn raw(&self, method: &str, path: &str, body: Option<String>, token: Option<&str>, headers: &[(&str, &str)]) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let body = body.unwrap_or_default();
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", body.len());
        if let Some(t) = token {
            req.push_str(&format!("Authorization: Bearer {t}\r\n"));
        }
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(&body);
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let (head, rest) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
        let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        // tiny_http may use chunked encoding for larger bodies.
        let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(rest) } else { rest.to_string() };
        (status, body)
    }

    fn sync(&self, token: &str, boards: Value, changes: Value) -> Value {
        self.call("POST", "/api/v1/sync", Some(json!({ "boards": boards, "changes": changes })), Some(token)).1
    }

    fn join(&self, code: &str, name: &str) -> Value {
        self.call("POST", "/api/v1/join", Some(json!({ "invite": code, "name": name, "device": format!("dev-{name}") })), None).1
    }

    fn invite(&self, token: &str, role: &str) -> String {
        self.call("POST", "/api/v1/invites", Some(json!({ "role": role, "uses": 5 })), Some(token)).1["code"].as_str().unwrap().to_string()
    }
}

fn dechunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = s.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || rest.len() < n {
            break;
        }
        out.push_str(&rest[..n]);
        s = rest[n..].trim_start_matches("\r\n");
    }
    out
}

fn server() -> (Srv, String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("tallystone-test-{}-{}", std::process::id(), tallystone_server::store::random_hex(4)));
    let cfg = Config { data_dir: dir.clone(), bind: "127.0.0.1:0".into(), name: Some("Test".into()), public_url: None };
    let running = start(&cfg).expect("server starts");
    let port = running.port;
    std::mem::forget(running); // lives for the test process
    let code = create_invite(&cfg, "owner", 1, None).unwrap();
    (Srv { port }, code, dir)
}

fn tok(v: &Value) -> String {
    v["token"].as_str().expect("token").to_string()
}

#[test]
fn join_roles_and_sync() {
    let (s, owner_code, _dir) = server();
    let owner = s.join(&owner_code, "Owner");
    assert_eq!(owner["user"]["role"], "owner");
    let ot = tok(&owner);
    assert_eq!(s.call("POST", "/api/v1/join", Some(json!({ "invite": owner_code, "name": "Again" })), None).0, 400, "invite is single-use");

    let m = s.join(&s.invite(&ot, "member"), "Mia");
    let v = s.join(&s.invite(&ot, "viewer"), "Vic");
    let (mt, vt) = (tok(&m), tok(&v));
    assert_eq!(s.call("POST", "/api/v1/invites", Some(json!({ "role": "admin" })), Some(&mt)).0, 403, "members can't invite");

    let t = 1_700_000_000_000i64;
    let r = s.sync(&ot, json!({}), json!([
        { "kind": "board", "uid": "b1", "boardUid": "b1", "data": { "name": "Shared" }, "updatedAt": t },
        { "kind": "list", "uid": "l1", "boardUid": "b1", "data": { "name": "Todo", "position": 0 }, "updatedAt": t },
        { "kind": "card", "uid": "c1", "boardUid": "b1", "data": { "listUid": "l1", "title": "Hello" }, "updatedAt": t },
    ]));
    assert!(r["results"].as_array().unwrap().iter().all(|x| x["ok"] == true));

    let pulled = s.sync(&mt, json!({ "b1": 0 }), json!([]));
    assert_eq!(pulled["changes"].as_array().unwrap().len(), 3);
    let edit = s.sync(&mt, json!({}), json!([{ "kind": "card", "uid": "c1", "boardUid": "b1", "data": { "title": "Edited" }, "updatedAt": t + 10 }]));
    assert_eq!(edit["results"][0]["ok"], true);
    let stale = s.sync(&ot, json!({}), json!([{ "kind": "card", "uid": "c1", "boardUid": "b1", "data": { "title": "old" }, "updatedAt": t + 5 }]));
    assert_eq!(stale["results"][0]["error"], "stale");
    assert_eq!(stale["changes"][0]["data"]["title"], "Edited");
    assert_eq!(stale["changes"][0]["data"]["listUid"], "l1", "partial edits keep the other fields");

    let vw = s.sync(&vt, json!({ "b1": 0 }), json!([{ "kind": "card", "uid": "c1", "boardUid": "b1", "data": { "title": "hack" }, "updatedAt": t + 99 }]));
    assert_eq!(vw["results"][0]["ok"], false, "viewers can't write");
    assert_eq!(vw["changes"].as_array().unwrap().len(), 3, "but can read");
    let del = s.sync(&mt, json!({}), json!([{ "kind": "board", "uid": "b1", "boardUid": "b1", "data": {}, "updatedAt": t + 50, "deleted": true }]));
    assert_eq!(del["results"][0]["ok"], false, "members can't delete someone else's board");

    assert_eq!(s.call("GET", "/api/v1/me", None, Some("ts_wrong")).0, 401);
    assert_eq!(s.call("PATCH", &format!("/api/v1/members/{}", owner["user"]["uid"].as_str().unwrap()), Some(json!({ "role": "member" })), Some(&ot)).0, 400, "last owner stays");
    let (_, kick) = s.call("DELETE", &format!("/api/v1/members/{}", v["user"]["uid"].as_str().unwrap()), None, Some(&ot));
    assert_eq!(kick["ok"], true);
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&vt)).0, 401, "removed member's token stops working");

    let dupe = s.join(&s.invite(&ot, "member"), "owner");
    assert_eq!(dupe["renamed"], true, "duplicate names get a random one");
    let px = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let (_, av) = s.call("PATCH", "/api/v1/me", Some(json!({ "avatar": px })), Some(&tok(&dupe)));
    assert!(av["user"]["avatarRev"].as_i64().unwrap() > 0);
    let (_, got) = s.call("GET", &format!("/api/v1/avatars/{}", dupe["user"]["uid"].as_str().unwrap()), None, Some(&ot));
    assert_eq!(got["avatar"], px, "pictures reach other members");
    assert_eq!(s.call("PATCH", "/api/v1/me", Some(json!({ "avatar": "javascript:alert(1)" })), Some(&tok(&dupe))).0, 400);
}

#[test]
fn board_access_approval_and_log() {
    let (s, owner_code, _dir) = server();
    let ot = tok(&s.join(&owner_code, "Owner"));
    let a = s.join(&s.invite(&ot, "member"), "Ann");
    let b = s.join(&s.invite(&ot, "member"), "Ben");
    let (at, bt) = (tok(&a), tok(&b));
    s.sync(&ot, json!({}), json!([{ "kind": "board", "uid": "p1", "boardUid": "p1", "data": { "name": "Private" }, "updatedAt": 1 }]));

    let (st, _) = s.call("PUT", "/api/v1/boards/p1/access", Some(json!({ "access": "restricted", "members": [{ "uid": a["user"]["uid"], "role": "viewer" }] })), Some(&ot));
    assert_eq!(st, 200);
    let bs = s.sync(&bt, json!({ "p1": 0 }), json!([]));
    assert!(bs["revoked"].as_array().unwrap().iter().any(|x| x == "p1"), "outsiders are told to stop syncing");
    assert!(bs["changes"].as_array().unwrap().is_empty() && !bs["shared"].as_array().unwrap().iter().any(|x| x["uid"] == "p1"));
    let as_ = s.sync(&at, json!({ "p1": 0 }), json!([{ "kind": "list", "uid": "x", "boardUid": "p1", "data": {}, "updatedAt": 2 }]));
    assert_eq!(as_["access"]["p1"], "view");
    assert_eq!(as_["results"][0]["ok"], false, "view-only people can't change it");
    assert_eq!(s.call("PUT", "/api/v1/boards/p1/access", Some(json!({ "access": "everyone" })), Some(&at)).0, 403);

    s.call("PATCH", "/api/v1/settings", Some(json!({ "requireApproval": true })), Some(&ot));
    let p = s.join(&s.invite(&ot, "member"), "Pat");
    assert_eq!(p["pending"], true);
    assert_eq!(s.call("POST", "/api/v1/sync", Some(json!({ "boards": {}, "changes": [] })), Some(&tok(&p))).0, 403, "pending people wait");
    let os = s.sync(&ot, json!({}), json!([]));
    assert!(os["pending"].as_array().unwrap().iter().any(|u| u["name"] == "Pat"), "admins see join requests in every sync");
    assert!(s.sync(&at, json!({}), json!([]))["pending"].is_null(), "members don't");
    assert_eq!(s.call("GET", "/api/v1/wait?since=0", None, Some(&tok(&p))).0, 200, "pending people can wait to hear they're let in");
    s.call("POST", &format!("/api/v1/pending/{}/approve", p["user"]["uid"].as_str().unwrap()), Some(json!({})), Some(&ot));
    assert_eq!(s.call("POST", "/api/v1/sync", Some(json!({ "boards": {}, "changes": [] })), Some(&tok(&p))).0, 200);

    let (_, log) = s.call("GET", "/api/v1/modlog", None, Some(&ot));
    let actions: Vec<&str> = log["log"].as_array().unwrap().iter().filter_map(|e| e["action"].as_str()).collect();
    assert!(actions.contains(&"changed board access") && actions.contains(&"approved join"), "{actions:?}");
    assert_eq!(s.call("GET", "/api/v1/modlog", None, Some(&at)).0, 403);
}

#[test]
fn extras_webhooks_feed_and_mobile() {
    let (s, owner_code, _dir) = server();
    let ot = tok(&s.join(&owner_code, "Owner"));
    s.sync(&ot, json!({}), json!([
        { "kind": "board", "uid": "w1", "boardUid": "w1", "data": { "name": "Work" }, "updatedAt": 1 },
        { "kind": "list", "uid": "wl", "boardUid": "w1", "data": { "name": "Inbox", "position": 0 }, "updatedAt": 1 },
        { "kind": "card", "uid": "wc", "boardUid": "w1", "data": { "listUid": "wl", "title": "Due card", "dueDate": "2027-01-05" }, "updatedAt": 1 },
    ]));
    let (_, hook) = s.call("POST", "/api/v1/hooks", Some(json!({ "kind": "incoming", "boardUid": "w1" })), Some(&ot));
    let path = format!("/hooks/{}", hook["secret"].as_str().unwrap());
    let (st, _) = s.raw("POST", &path, Some(json!({ "text": "From a hook" }).to_string()), None, &[]);
    assert_eq!(st, 200);
    let all = s.sync(&ot, json!({ "w1": 0 }), json!([]));
    let made = all["changes"].as_array().unwrap().iter().find(|c| c["data"]["title"] == "From a hook").expect("card created");
    assert_eq!(made["data"]["listUid"], "wl", "goes to the first list");

    let (_, feed) = s.call("POST", "/api/v1/me/feed", Some(json!({})), Some(&ot));
    let url = feed["url"].as_str().unwrap();
    let (st, ics) = s.raw("GET", &url[url.find("/ical/").unwrap()..], None, None, &[]);
    assert_eq!(st, 200);
    assert!(ics.contains("DTSTART;VALUE=DATE:20270105") && ics.contains("SUMMARY:Due card"), "{ics}");

    let (st, page) = s.raw("GET", "/m", None, None, &[]);
    assert!(st == 200 && page.contains("<!doctype html>"));
    let (st, _) = s.raw("POST", "/discord", Some("{}".into()), None, &[]);
    assert_eq!(st, 401, "unsigned Discord requests are refused");
}

#[test]
fn owner_panel_settings_backups_and_export() {
    let (srv, code, dir) = server();
    let owner = tok(&srv.join(&code, "Olive"));
    let admin = tok(&srv.join(&srv.invite(&owner, "admin"), "Ari"));

    // Only the owner gets in, not even admins.
    assert_eq!(srv.call("GET", "/api/v1/server", None, Some(&admin)).0, 403);
    let (st, info) = srv.call("GET", "/api/v1/server", None, Some(&owner));
    assert_eq!(st, 200);
    assert_eq!(info["stats"]["members"], 2);
    assert_eq!(info["standalone"], false);
    assert_eq!(info["config"]["autoUpdate"], true);

    // Settings save and show up in the overview; bad values are refused.
    let (st, info) = srv.call("PATCH", "/api/v1/server", Some(json!({ "name": "Renamed", "autoUpdate": false, "keepBackups": 3, "port": 7999 })), Some(&owner));
    assert_eq!(st, 200, "{info}");
    assert_eq!(info["name"], "Renamed");
    assert_eq!(info["config"]["autoUpdate"], false);
    assert_eq!(info["config"]["keepBackups"], 3);
    assert_eq!(info["config"]["port"], 7999);
    assert_eq!(srv.call("PATCH", "/api/v1/server", Some(json!({ "port": 70000 })), Some(&owner)).0, 400);
    assert_eq!(srv.call("PATCH", "/api/v1/server", Some(json!({ "publicUrl": "ftp://x" })), Some(&owner)).0, 400);
    let cfg = tallystone_server::config_for(&dir).unwrap();
    assert!(!cfg.auto_update);
    assert_eq!(cfg.port, Some(7999));

    // Restart, updates and restore belong to the standalone program.
    assert_eq!(srv.call("POST", "/api/v1/server/restart", Some(json!({})), Some(&owner)).0, 400);
    assert_eq!(srv.call("POST", "/api/v1/server/update-check", Some(json!({})), Some(&owner)).0, 400);

    // Backups: make, list, download, delete.
    let (st, b) = srv.call("POST", "/api/v1/server/backups", Some(json!({})), Some(&owner));
    assert_eq!(st, 200, "{b}");
    let name = b["name"].as_str().unwrap().to_string();
    assert!(dir.join("backups").join(&name).exists());
    let (_, info) = srv.call("GET", "/api/v1/server", None, Some(&owner));
    assert!(info["backups"].as_array().unwrap().iter().any(|x| x["name"] == name.as_str()));
    let (st, dl) = srv.call("GET", &format!("/api/v1/server/backups/{name}"), None, Some(&owner));
    assert_eq!(st, 200);
    assert!(dl["data"].as_str().unwrap().len() > 100);
    assert_eq!(srv.call("GET", "/api/v1/server/backups/..%2Fcommunity.db", None, Some(&owner)).0, 400);
    // Restore rolls the data back in place, and keeps the state it replaced.
    srv.call("PATCH", "/api/v1/server", Some(json!({ "name": "After Backup" })), Some(&owner));
    let (st, info) = srv.call("POST", &format!("/api/v1/server/backups/{name}/restore"), Some(json!({})), Some(&owner));
    assert_eq!(st, 200, "{info}");
    assert_eq!(info["name"], "Renamed");
    assert_eq!(info["backups"].as_array().unwrap().len(), 2);
    assert_eq!(srv.call("DELETE", &format!("/api/v1/server/backups/{name}"), None, Some(&owner)).0, 200);
    assert!(!dir.join("backups").join(&name).exists());

    // Export has the data but never tokens.
    let (st, ex) = srv.call("GET", "/api/v1/server/export", None, Some(&owner));
    assert_eq!(st, 200);
    assert_eq!(ex["members"].as_array().unwrap().len(), 2);
    assert!(!ex.to_string().contains(&owner));

    // The changes are in the moderation log.
    let (_, log) = srv.call("GET", "/api/v1/modlog", None, Some(&owner));
    assert!(log["log"].to_string().contains("changed server settings"));
    assert!(log["log"].to_string().contains("restored a backup"));
}

#[test]
fn wait_blocks_on_a_new_empty_community() {
    // A fresh community has nothing synced; the long poll must still wait
    // instead of answering at once (apps would loop as fast as they can).
    let (srv, code, _dir) = server();
    let owner = tok(&srv.join(&code, "Olive"));
    let (st, first) = srv.call("GET", "/api/v1/wait?since=0", None, Some(&owner));
    assert_eq!(st, 200);
    let v = first["version"].as_u64().unwrap();
    assert!(v > 0, "version must never be 0");
    let t = std::time::Instant::now();
    let srv2 = Srv { port: srv.port };
    let tok2 = owner.clone();
    let poke = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        srv2.call("POST", "/api/v1/invites", Some(json!({ "role": "member", "uses": 1 })), Some(&tok2));
    });
    let p = first["presenceVersion"].as_u64().unwrap();
    srv.call("GET", &format!("/api/v1/wait?since={v}&p={p}"), None, Some(&owner));
    assert!(t.elapsed() >= std::time::Duration::from_millis(400), "returned after {:?}", t.elapsed());
    poke.join().unwrap();
}

#[test]
fn teams_and_server_boards() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let admin_j = s.join(&s.invite(&owner, "admin"), "Ada");
    let admin = tok(&admin_j);
    let dev_j = s.join(&s.invite(&owner, "member"), "Dev");
    let staff_j = s.join(&s.invite(&owner, "member"), "Sam");
    let other = tok(&s.join(&s.invite(&owner, "member"), "Otto"));
    let (dev, staff) = (tok(&dev_j), tok(&staff_j));
    let uid = |j: &Value| j["user"]["uid"].as_str().unwrap().to_string();
    let sees = |t: &str, b: &str| s.call("GET", "/api/v1/boards", None, Some(t)).1["boards"].as_array().unwrap().iter().any(|x| x["uid"] == b);

    // Only admins manage teams; everyone can list them.
    assert_eq!(s.call("POST", "/api/v1/teams", Some(json!({ "name": "Dev" })), Some(&dev)).0, 403);
    let (st, r) = s.call("POST", "/api/v1/teams", Some(json!({ "name": "Dev team", "color": "sky", "members": [uid(&dev_j)] })), Some(&admin));
    assert_eq!(st, 200, "{r}");
    let dev_team = r["uid"].as_str().unwrap().to_string();
    let (_, r) = s.call("POST", "/api/v1/teams", Some(json!({ "name": "Staff", "members": [uid(&staff_j)] })), Some(&owner));
    let staff_team = r["uid"].as_str().unwrap().to_string();
    assert_eq!(s.call("POST", "/api/v1/teams", Some(json!({ "name": "staff" })), Some(&owner)).0, 400, "names are unique");
    let (_, list) = s.call("GET", "/api/v1/teams", None, Some(&other));
    assert_eq!(list["teams"].as_array().unwrap().len(), 2);

    // Colors are a preset name or any hex color; anything else is ignored.
    for (sent, kept) in [("#12AbEf", "#12abef"), ("#12abe", "#12abef"), ("#12abeg", "#12abef"), ("red;x:url(y)", "#12abef"), ("violet", "violet")] {
        let (st, r) = s.call("PATCH", &format!("/api/v1/teams/{dev_team}"), Some(json!({ "color": sent })), Some(&admin));
        assert_eq!(st, 200, "{r}");
        let team = r["teams"].as_array().unwrap().iter().find(|t| t["uid"] == dev_team.as_str()).unwrap();
        assert_eq!(team["color"], kept, "{sent}");
    }
    let (_, r) = s.call("POST", "/api/v1/teams", Some(json!({ "name": "Tinted", "color": "#ff8800" })), Some(&admin));
    let tinted = r["uid"].as_str().unwrap().to_string();
    assert!(r["teams"].as_array().unwrap().iter().any(|t| t["color"] == "#ff8800"), "{r}");
    s.call("DELETE", &format!("/api/v1/teams/{tinted}"), None, Some(&admin));

    // Server boards: only admins create them, with access set from the start.
    assert_eq!(s.call("POST", "/api/v1/boards", Some(json!({ "uid": "devb", "name": "Dev board" })), Some(&dev)).0, 403);
    let (st, r) = s.call(
        "POST",
        "/api/v1/boards",
        Some(json!({ "uid": "devb", "name": "Dev board", "access": "restricted", "teams": [{ "uid": dev_team, "role": "editor" }] })),
        Some(&admin),
    );
    assert_eq!(st, 200, "{r}");
    s.call("POST", "/api/v1/boards", Some(json!({ "uid": "staffb", "name": "Staff board", "access": "restricted", "teams": [{ "uid": staff_team, "role": "viewer" }] })), Some(&admin));
    assert_eq!(s.call("POST", "/api/v1/boards", Some(json!({ "uid": "devb", "name": "Again" })), Some(&admin)).0, 400);

    // The admin's app sends the board's contents afterwards.
    let r = s.sync(&admin, json!({}), json!([
        { "kind": "board", "uid": "devb", "boardUid": "devb", "data": { "name": "Dev board" }, "updatedAt": 1 },
        { "kind": "list", "uid": "devl", "boardUid": "devb", "data": { "name": "To do" }, "updatedAt": 1 }
    ]));
    assert!(r["results"].as_array().unwrap().iter().all(|x| x["ok"] != false), "{r}");

    // Team members see their team's board; others don't.
    assert!(sees(&dev, "devb") && !sees(&dev, "staffb"));
    assert!(sees(&staff, "staffb") && !sees(&staff, "devb"));
    assert!(!sees(&other, "devb") && !sees(&other, "staffb"));
    assert!(sees(&owner, "devb") && sees(&owner, "staffb"), "admins see everything");

    // Team roles: the dev team edits, the staff team only views.
    let w = s.sync(&dev, json!({ "devb": 0 }), json!([{ "kind": "card", "uid": "c1", "boardUid": "devb", "data": { "title": "Hi", "listUid": "devl" }, "updatedAt": 2 }]));
    let _ = w;
    let cards = s.call("GET", "/api/v1/boards", None, Some(&dev)).1["boards"].as_array().unwrap().iter().find(|x| x["uid"] == "devb").unwrap()["cards"].clone();
    assert_eq!(cards, 1, "the dev team's edit was saved");
    let w = s.sync(&staff, json!({ "staffb": 0 }), json!([{ "kind": "list", "uid": "sl", "boardUid": "staffb", "data": {}, "updatedAt": 2 }]));
    assert!(w.to_string().contains("only view"), "{w}");

    // Changing a team's members changes who sees its boards right away.
    s.call("PATCH", &format!("/api/v1/teams/{dev_team}"), Some(json!({ "members": [uid(&dev_j), uid(&staff_j)] })), Some(&admin));
    assert!(sees(&staff, "devb"));
    let (_, acc) = s.call("GET", "/api/v1/boards/devb/access", None, Some(&admin));
    assert_eq!(acc["teams"][0]["uid"], dev_team.as_str());

    // Board access can swap teams; deleting a team removes its access.
    s.call("PUT", "/api/v1/boards/staffb/access", Some(json!({ "access": "restricted", "members": [], "teams": [{ "uid": dev_team, "role": "viewer" }] })), Some(&admin));
    assert!(sees(&dev, "staffb"));
    s.call("DELETE", &format!("/api/v1/teams/{dev_team}"), None, Some(&admin));
    assert!(!sees(&dev, "devb") && !sees(&dev, "staffb"));

    // Older apps that don't send teams leave them alone.
    s.call("PUT", "/api/v1/boards/staffb/access", Some(json!({ "access": "restricted", "members": [], "teams": [{ "uid": staff_team, "role": "viewer" }] })), Some(&admin));
    s.call("PUT", "/api/v1/boards/staffb/access", Some(json!({ "access": "restricted", "members": [] })), Some(&admin));
    assert!(sees(&staff, "staffb"));

    let (_, log) = s.call("GET", "/api/v1/modlog", None, Some(&owner));
    for what in ["created team", "created board", "changed team members", "deleted team"] {
        assert!(log["log"].to_string().contains(what), "{what}");
    }
}

/// Pull a board from `cursor` the way the app does, page by page.
fn pull_all(s: &Srv, token: &str, board: &str, mut cursor: i64) -> (Vec<Value>, i64) {
    let mut all = Vec::new();
    for _ in 0..20 {
        let r = s.sync(token, json!({ board: cursor }), json!([]));
        all.extend(r["changes"].as_array().unwrap().iter().cloned());
        cursor = r["boards"][board].as_i64().unwrap();
        if !r["more"].as_bool().unwrap() {
            return (all, cursor);
        }
    }
    panic!("never finished pulling");
}

#[test]
fn restore_reaches_every_app() {
    let (s, code, dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let t = tallystone_server::store::now() - 60_000;
    let item = |kind: &str, uid: &str, board: &str, name: &str, at: i64| json!({ "kind": kind, "uid": uid, "boardUid": board, "data": { "name": name }, "updatedAt": at });
    let (board, late) = ("b".repeat(32), "c".repeat(32));
    let card = |n: usize| format!("{n:032x}");

    // More items than fit in one page (2000).
    let mut changes = vec![item("board", &board, &board, "Big", t)];
    changes.extend((1..=4500).map(|n| item("card", &card(n), &board, "before", t)));
    let r = s.sync(&owner, json!({}), json!(changes));
    assert!(r["results"].as_array().unwrap().iter().all(|x| x["ok"] == true));
    let name = s.call("POST", "/api/v1/server/backups", Some(json!({})), Some(&owner)).1["name"].as_str().unwrap().to_string();

    // After the backup: every card edited, one card and one board added, one card deleted.
    let edited = t + 30_000;
    let mut changes: Vec<Value> = (2..=4500).map(|n| item("card", &card(n), &board, "after", edited)).collect();
    changes.push(item("card", &card(9999), &board, "new", edited));
    changes.push(json!({ "kind": "card", "uid": card(1), "boardUid": board, "data": {}, "updatedAt": edited, "deleted": true }));
    changes.push(item("board", &late, &late, "Late", edited));
    changes.push(item("card", &card(8888), &late, "late card", edited));
    s.sync(&owner, json!({}), json!(changes));
    let (_, cursor) = pull_all(&s, &owner, &board, 0);
    let (_, late_cursor) = pull_all(&s, &owner, &late, 0);

    let (st, info) = s.call("POST", &format!("/api/v1/server/backups/{name}/restore"), Some(json!({})), Some(&owner));
    assert_eq!(st, 200, "{info}");
    assert!(!dir.join("restore-tmp").exists());

    // An app that was up to date gets every change, newer than its own copy.
    let (got, _) = pull_all(&s, &owner, &board, cursor);
    let find = |uid: &str| got.iter().find(|e| e["uid"] == uid).unwrap_or_else(|| panic!("{uid} missing"));
    for n in 1..=4500 {
        let e = find(&card(n));
        assert_eq!(e["data"]["name"], "before");
        assert_eq!(e["deleted"], false);
        assert!(e["updatedAt"].as_i64().unwrap() > edited);
    }
    assert_eq!(find(&card(9999))["deleted"], true);
    // A board shared since then is unshared, without deleting what's in it.
    let (got, _) = pull_all(&s, &owner, &late, late_cursor);
    assert_eq!(got.len(), 1);
    assert_eq!((&got[0]["kind"], &got[0]["deleted"]), (&json!("board"), &json!(true)));
    // New members get everything too.
    assert!(pull_all(&s, &owner, &board, 0).0.len() >= 4501);
}

#[test]
fn opening_repairs_shared_revisions() {
    use tallystone_server::store;
    let dir = std::env::temp_dir().join(format!("tallystone-revs-{}", store::random_hex(4)));
    let conn = store::open(&dir).unwrap();
    for n in 0..5 {
        conn.execute("INSERT INTO entities (kind, uid, board_uid, data, updated_at, rev) VALUES ('card', ?1, 'b', '{}', 1, 7)", [format!("u{n}")]).unwrap();
    }
    store::set_meta(&conn, "rev", "7").unwrap();
    drop(conn);
    let conn = store::open(&dir).unwrap();
    let (n, low, high): (i64, i64, i64) = conn.query_row("SELECT COUNT(DISTINCT rev), MIN(rev), MAX(rev) FROM entities", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!((n, low), (5, 8));
    assert_eq!(store::meta(&conn, "rev").unwrap(), high.to_string());
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deleting_a_card_takes_others_comments_along() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let member = tok(&s.join(&s.invite(&owner, "member"), "Mel"));
    let (board, card, comment) = ("b".repeat(32), "c".repeat(32), "d".repeat(32));
    let put = |kind: &str, uid: &str, data: Value| json!({ "kind": kind, "uid": uid, "boardUid": board, "data": data, "updatedAt": 1 });
    let del = |kind: &str, uid: &str| json!({ "kind": kind, "uid": uid, "boardUid": "", "data": {}, "updatedAt": 2, "deleted": true });
    s.sync(&owner, json!({}), json!([put("board", &board, json!({ "name": "B" })), put("card", &card, json!({})), put("comment", &comment, json!({ "cardUid": card }))]));
    // Not on its own, but along with the card.
    assert_eq!(s.sync(&member, json!({}), json!([del("comment", &comment)]))["results"][0]["ok"], false);
    let r = s.sync(&member, json!({}), json!([del("card", &card), del("comment", &comment)]));
    assert!(r["results"].as_array().unwrap().iter().all(|x| x["ok"] == true), "{r}");
}

#[test]
fn activity_hides_boards_you_cannot_open() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let member = tok(&s.join(&s.invite(&owner, "member"), "Mel"));
    let put = |kind: &str, uid: &str, board: &str, data: Value| json!({ "kind": kind, "uid": uid, "boardUid": board, "data": data, "updatedAt": 1 });
    let (open, secret) = ("a".repeat(32), "b".repeat(32));
    s.sync(&owner, json!({}), json!([put("board", &open, &open, json!({ "name": "Open" }))]));
    let mut changes = vec![put("board", &secret, &secret, json!({ "name": "Secret" }))];
    changes.extend((0..100).map(|n| put("card", &format!("{n:032x}"), &secret, json!({ "title": "Layoffs" }))));
    s.sync(&owner, json!({}), json!(changes));
    s.call("PUT", &format!("/api/v1/boards/{secret}/access"), Some(json!({ "access": "restricted", "members": [] })), Some(&owner));
    let seen = |t: &str| s.call("GET", "/api/v1/activity", None, Some(t)).1["activity"].as_array().unwrap().clone();
    // Hidden items don't use up the list either.
    assert_eq!(seen(&member).len(), 1);
    assert_eq!(seen(&member)[0]["board"], "Open");
    assert_eq!(seen(&owner).len(), 80);
}

#[test]
fn invites_end_with_their_creator() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let admin = || s.join(&s.invite(&owner, "admin"), "Ada");
    let uid = |j: &Value| j["user"]["uid"].as_str().unwrap().to_string();
    // Removed, banned and demoted admins.
    let (a, b, c) = (admin(), admin(), admin());
    let codes = [&a, &b, &c].map(|j| s.invite(&tok(j), "admin"));
    assert_eq!(s.call("DELETE", &format!("/api/v1/members/{}", uid(&a)), None, Some(&owner)).0, 200);
    assert_eq!(s.call("POST", &format!("/api/v1/members/{}/ban", uid(&b)), Some(json!({})), Some(&owner)).0, 200);
    assert_eq!(s.call("PATCH", &format!("/api/v1/members/{}", uid(&c)), Some(json!({ "role": "member" })), Some(&owner)).0, 200);
    for code in &codes {
        assert!(s.join(code, "Back")["token"].is_null());
    }
    // Everyone else's still work.
    assert_eq!(s.join(&s.invite(&owner, "admin"), "Zoe")["user"]["role"], "admin");
}

#[test]
fn smtp_password_stays_with_its_server() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let save = |v: Value| s.call("PATCH", "/api/v1/extras", Some(v), Some(&owner)).1["smtpPassSet"].clone();
    assert_eq!(save(json!({ "smtpHost": "mail.example.com", "smtpPort": "587", "smtpPass": "pw" })), true);
    assert_eq!(save(json!({ "smtpHost": "mail.example.com", "smtpPort": "587", "smtpFrom": "a@example.com", "smtpPass": "" })), true);
    assert_eq!(save(json!({ "smtpHost": "evil.example.com", "smtpPass": "" })), false);
    assert_eq!(save(json!({ "smtpHost": "new.example.com", "smtpPass": "pw2" })), true);
    assert_eq!(save(json!({ "smtpPort": "25" })), false);
}

#[test]
fn strangers_cannot_stop_the_server() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let open = |head: &str| {
        let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        c.write_all(head.as_bytes()).unwrap();
        c
    };
    // A body size nobody could store used to end the process.
    drop(open("POST /api/v1/join HTTP/1.1\r\nHost: x\r\nContent-Length: 90000000000000\r\n\r\n{"));
    // Far more stalled requests than there are threads, of every kind.
    let mut held = Vec::new();
    for n in 0..120 {
        let path = ["/api/v1/join", "/api/v1/wait", "/api/v1/sync", "/api/v1/blobs/x"][n % 4];
        held.push(open(&format!("POST {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer nope\r\nContent-Length: 5000\r\n\r\n{{")));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    let t = std::time::Instant::now();
    assert_eq!(s.call("GET", "/api/v1/info", None, None).0, 200);
    let board = "b".repeat(32);
    let big = "x".repeat(50_000);
    let r = s.sync(&owner, json!({}), json!([{ "kind": "board", "uid": board, "boardUid": board, "data": { "name": "B", "description": big }, "updatedAt": 1 }]));
    assert_eq!(r["results"][0]["ok"], true);
    assert!(t.elapsed() < std::time::Duration::from_secs(5));
    // Once they let go, others can join again.
    drop(held);
    assert!(s.join(&s.invite(&owner, "member"), "Mel")["token"].is_string());
}

#[test]
fn people_only_speak_for_themselves() {
    let (s, code, _dir) = server();
    let oj = s.join(&code, "Olive");
    let mj = s.join(&s.invite(&tok(&oj), "member"), "Mel");
    let (owner, mel) = (tok(&oj), tok(&mj));
    let (ouid, muid) = (oj["user"]["uid"].as_str().unwrap(), mj["user"]["uid"].as_str().unwrap());
    let b = "b".repeat(32);
    let put = |kind: &str, uid: &str, at: i64, data: Value| json!({ "kind": kind, "uid": uid, "boardUid": b, "data": data, "updatedAt": at });
    let who = |uid: &str, key: &str| s.sync(&owner, json!({ &b: 0 }), json!([]))["changes"].as_array().unwrap().iter().find(|e| e["uid"] == uid).unwrap()["data"][key].clone();
    s.sync(&mel, json!({}), json!([
        put("board", &b, 1, json!({ "name": "B" })),
        put("comment", "fake", 1, json!({ "body": "I quit", "authorUid": ouid })),
        put("comment", "real", 1, json!({ "body": "hi", "authorUid": muid })),
        put("time_entry", "time", 1, json!({ "memberUid": ouid })),
    ]));
    assert_eq!(who("fake", "authorUid"), Value::Null);
    assert_eq!(who("time", "memberUid"), Value::Null);
    assert_eq!(who("real", "authorUid"), muid);
    // Editing doesn't change whose comment it is, in either direction.
    s.sync(&mel, json!({}), json!([put("comment", "real", 2, json!({ "body": "edited", "authorUid": ouid }))]));
    assert_eq!((who("real", "authorUid"), who("real", "body")), (json!(muid), json!("edited")));
}

#[test]
fn phone_links_work_once_and_only_for_cards() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let b = "b".repeat(32);
    let put = |kind: &str, uid: &str, deleted: bool| json!([{ "kind": kind, "uid": uid, "boardUid": b, "data": { "title": "x" }, "updatedAt": 1, "deleted": deleted }]);
    s.sync(&owner, json!({}), put("board", &b, false));
    let link = || s.call("POST", "/api/v1/me/phone", Some(json!({})), Some(&owner)).1["code"].as_str().unwrap().to_string();
    let swap = |c: &str| s.call("POST", "/api/v1/phone", Some(json!({ "code": c })), None);
    let c = link();
    // The code itself isn't a sign-in.
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&c)).0, 401);
    let phone = tok(&swap(&c).1);
    assert_eq!(swap(&c).0, 400);
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&phone)).1["user"]["name"], "Olive");
    assert_eq!(s.call("GET", "/api/v1/wait?since=0", None, Some(&phone)).0, 200);
    assert_eq!(s.sync(&phone, json!({}), put("card", "c1", false))["results"][0]["ok"], true);
    // Nothing else, although the link's owner could.
    for (kind, del) in [("card", true), ("board", true), ("board", false), ("comment", false)] {
        assert_eq!(s.call("POST", "/api/v1/sync", Some(json!({ "boards": {}, "changes": put(kind, &b, del) })), Some(&phone)).0, 403);
    }
    for (m, p) in [("GET", "/api/v1/members"), ("POST", "/api/v1/invites"), ("GET", "/api/v1/server/export"), ("POST", "/api/v1/me/phone"), ("PATCH", "/api/v1/me"), ("GET", "/api/v1/boards")] {
        assert_eq!(s.call(m, p, Some(json!({ "role": "owner" })), Some(&phone)).0, 403, "{p}");
    }
    assert_eq!(s.call("DELETE", "/api/v1/me/phone", None, Some(&owner)).0, 200);
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&phone)).0, 401);
    // Removing a member signs out their phone.
    let mj = s.join(&s.invite(&owner, "member"), "Mel");
    let c = s.call("POST", "/api/v1/me/phone", Some(json!({})), Some(&tok(&mj))).1["code"].as_str().unwrap().to_string();
    let phone = tok(&swap(&c).1);
    s.call("DELETE", &format!("/api/v1/members/{}", mj["user"]["uid"].as_str().unwrap()), None, Some(&owner));
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&phone)).0, 401);
}

#[test]
fn presence_hides_boards_you_cannot_open() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let mel = tok(&s.join(&s.invite(&owner, "member"), "Mel"));
    let (open, secret) = ("a".repeat(32), "b".repeat(32));
    for b in [&open, &secret] {
        s.sync(&owner, json!({}), json!([{ "kind": "board", "uid": b, "boardUid": b, "data": { "name": "B" }, "updatedAt": 1 }]));
    }
    s.call("PUT", &format!("/api/v1/boards/{secret}/access"), Some(json!({ "access": "restricted", "members": [] })), Some(&owner));
    let seen = |board: &str, t: &str| {
        s.call("POST", "/api/v1/presence", Some(json!({ "boardUid": board, "cardUid": "c1", "typing": true })), Some(&owner));
        s.call("GET", "/api/v1/wait?since=0", None, Some(t)).1["presence"][0].clone()
    };
    let p = seen(&secret, &mel);
    assert_eq!((&p["name"], &p["boardUid"], &p["cardUid"], &p["typing"]), (&json!("Olive"), &Value::Null, &Value::Null, &json!(false)));
    assert_eq!(seen(&secret, &owner)["boardUid"], secret.as_str());
    assert_eq!(seen(&open, &mel)["cardUid"], "c1");
}

#[test]
fn bans_end_the_invite_they_used() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let (used, other) = (s.invite(&owner, "member"), s.invite(&owner, "member"));
    let mel = s.join(&used, "Mel");
    s.call("POST", &format!("/api/v1/members/{}/ban", mel["user"]["uid"].as_str().unwrap()), Some(json!({})), Some(&owner));
    assert!(s.join(&used, "Mel again")["token"].is_null());
    assert!(s.join(&other, "Zoe")["token"].is_string());
}

fn put_blob(s: &Srv, token: &str, bytes: &str) -> u16 {
    s.raw("PUT", &format!("/api/v1/blobs/{}", tallystone_server::store::hash(bytes)), Some(bytes.into()), Some(token), &[]).0
}

#[test]
fn storage_has_a_limit() {
    let (s, code, dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let mj = s.join(&s.invite(&owner, "member"), "Mel");
    let mel = tok(&mj);
    assert_eq!(put_blob(&s, &mel, "one"), 200);
    let (_, info) = s.call("PATCH", "/api/v1/server", Some(json!({ "storageLimitGb": 4 })), Some(&owner));
    assert_eq!(info["config"]["storageLimitGb"], 4);
    // Pretend Mel already stored a gigabyte: a quarter of the space.
    let conn = tallystone_server::store::open(&dir).unwrap();
    conn.execute("INSERT INTO files (hash, size, user_uid) VALUES ('x', 1073741824, ?1)", [mj["user"]["uid"].as_str().unwrap()]).unwrap();
    assert_eq!(put_blob(&s, &mel, "two"), 507);
    assert_eq!(put_blob(&s, &mel, "one"), 200); // already here
    assert_eq!(put_blob(&s, &owner, "two"), 200);
    // Full: nothing new, but deleting still works.
    conn.execute("INSERT INTO files (hash, size) VALUES ('y', 4294967296)", []).unwrap();
    assert_eq!(put_blob(&s, &owner, "three"), 507);
    let b = "b".repeat(32);
    let change = |deleted: bool| json!([{ "kind": "board", "uid": b, "boardUid": b, "data": { "name": "B" }, "updatedAt": 1, "deleted": deleted }]);
    let r = s.sync(&owner, json!({}), change(false));
    assert!(r["results"][0]["error"].as_str().unwrap().contains("out of storage"));
    s.call("PATCH", "/api/v1/server", Some(json!({ "storageLimitGb": 50 })), Some(&owner));
    assert_eq!(s.sync(&owner, json!({}), change(false))["results"][0]["ok"], true);
}

#[test]
fn email_password_stays_out_of_the_database() {
    use tallystone_server::store;
    let dir = std::env::temp_dir().join(format!("tallystone-secret-{}", store::random_hex(4)));
    let secret = "correct-horse-battery";
    let has = |p: &std::path::Path| std::fs::read(p).unwrap_or_default().windows(secret.len()).any(|w| w == secret.as_bytes());
    // As an older version left it: in the database and a backup.
    let conn = store::open(&dir).unwrap();
    conn.execute("DELETE FROM meta WHERE key = 'backupsCleaned'", []).unwrap();
    store::set_meta(&conn, "smtpPass", secret).unwrap();
    let backups = dir.join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    let old = backups.join("community-20260101-000000.db");
    conn.execute("VACUUM INTO ?1", [old.to_string_lossy().to_string()]).unwrap();
    let made = std::fs::metadata(&old).unwrap().modified().unwrap();
    drop(conn);
    assert!(has(&old));

    let conn = store::open(&dir).unwrap();
    assert_eq!(store::smtp_pass(&conn).as_deref(), Some(secret));
    assert!(!has(&old));
    assert_eq!(std::fs::metadata(&old).unwrap().modified().unwrap(), made);
    drop(conn);
    assert!(!has(&dir.join("community.db")) && !has(&dir.join("community.db-wal")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn upgrade_requests_do_not_hang() {
    let (s, _code, _dir) = server();
    let held: Vec<_> = (0..8)
        .map(|_| {
            let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
            c.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: upgrade\r\n\r\n").unwrap();
            c
        })
        .collect();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let t = std::time::Instant::now();
    assert_eq!(s.call("GET", "/api/v1/info", None, None).0, 200);
    assert!(t.elapsed() < std::time::Duration::from_secs(5));
    drop(held);
}

#[test]
fn server_api_keys() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let admin = tok(&s.join(&s.invite(&owner, "admin"), "Ada"));
    let ext = |m: &str, p: &str, b: Option<Value>, key: &str| s.call(m, &format!("/api/ext/v1{p}"), b, Some(key));
    // A board with two lists and a label, restricted so only the owner sees it.
    let (b, todo, done, bug) = ("b".repeat(32), "1".repeat(32), "2".repeat(32), "3".repeat(32));
    let put = |kind: &str, uid: &str, data: Value| json!({ "kind": kind, "uid": uid, "boardUid": b, "data": data, "updatedAt": 1 });
    s.sync(&owner, json!({}), json!([put("board", &b, json!({ "name": "Ops" })), put("list", &todo, json!({ "name": "To do", "position": 0 })),
        put("list", &done, json!({ "name": "Done", "position": 1, "isDone": true })), put("label", &bug, json!({ "name": "Bug", "color": "red" }))]));
    s.call("PUT", &format!("/api/v1/boards/{b}/access"), Some(json!({ "access": "restricted", "members": [] })), Some(&owner));

    // Only the owner makes keys, and only sees them once.
    assert_eq!(s.call("POST", "/api/v1/server/api-keys", Some(json!({ "name": "x" })), Some(&admin)).0, 403);
    let make = |access: &str| s.call("POST", "/api/v1/server/api-keys", Some(json!({ "name": format!("{access} bot"), "access": access })), Some(&owner)).1;
    let (read, write) = (make("read")["key"].as_str().unwrap().to_string(), make("write")["key"].as_str().unwrap().to_string());
    assert!(read.starts_with("tsk_"));
    let (_, list) = s.call("GET", "/api/v1/server/api-keys", None, Some(&owner));
    assert_eq!(list["keys"].as_array().unwrap().len(), 2);
    assert!(!list.to_string().contains(&read));
    assert!(list["address"]["url"].as_str().unwrap().ends_with("/api/ext/v1"));

    assert_eq!(ext("GET", "", None, "tsk_nope").0, 401);
    assert_eq!(s.call("GET", "/api/ext/v1/boards", None, None).0, 401);
    assert_eq!(ext("GET", "", None, &read).1["key"]["access"], "read");
    // Keys see every shared board, even restricted ones.
    let (_, boards) = ext("GET", "/boards", None, &read);
    assert_eq!(boards["boards"][0]["name"], "Ops");
    assert_eq!(ext("POST", &format!("/boards/{b}/cards"), Some(json!({ "title": "x" })), &read).0, 403);
    // A key is nothing else: no member routes, no syncing.
    for (m, p) in [("GET", "/api/v1/members"), ("POST", "/api/v1/sync"), ("GET", "/api/v1/server"), ("GET", "/api/v1/me")] {
        assert_eq!(s.call(m, p, Some(json!({})), Some(&write)).0, 401, "{p}");
    }

    // Writing.
    let (st, card) = ext("POST", &format!("/boards/{b}/cards"), Some(json!({ "title": "Disk almost full", "labels": ["bug"], "dueDate": "2027-03-01", "priority": 3 })), &write);
    assert_eq!(st, 201, "{card}");
    assert_eq!((&card["listId"], &card["labels"][0]["name"], &card["priority"]), (&json!(todo), &json!("Bug"), &json!(3)));
    let id = card["id"].as_str().unwrap();
    for bad in [json!({ "dueDate": "tomorrow" }), json!({ "priority": 9 }), json!({ "listId": "nope" }), json!({ "labels": ["Nope"] }), json!({ "title": "" }), json!({})] {
        assert_eq!(ext("PATCH", &format!("/cards/{id}"), Some(bad.clone()), &write).0, 400, "{bad}");
    }
    let (_, moved) = ext("PATCH", &format!("/cards/{id}"), Some(json!({ "listId": done, "completed": true, "dueDate": null })), &write);
    assert_eq!((&moved["listId"], &moved["completed"], &moved["dueDate"], &moved["title"]), (&json!(done), &json!(true), &Value::Null, &json!("Disk almost full")));
    assert_eq!(ext("POST", &format!("/cards/{id}/comments"), Some(json!({ "body": "Cleaned up." })), &write).0, 201);
    let (_, full) = ext("GET", &format!("/cards/{id}"), None, &read);
    assert_eq!(full["comments"][0]["body"], "Cleaned up.");
    assert_eq!(ext("GET", &format!("/boards/{b}/cards?completed=true&q=disk"), None, &read).1["cards"].as_array().unwrap().len(), 1);
    assert_eq!(ext("GET", &format!("/boards/{b}"), None, &read).1["lists"][1]["cards"][0]["id"], id);
    // Members' apps get the card like any other change.
    let pulled = s.sync(&owner, json!({ &b: 0 }), json!([]));
    assert!(pulled["changes"].as_array().unwrap().iter().any(|e| e["uid"] == id && e["data"]["completed"] == true));
    let act = s.call("GET", "/api/v1/activity", None, Some(&owner)).1["activity"][0].clone();
    assert_eq!((&act["title"], &act["by"]), (&json!("Cleaned up."), &json!("write bot")));
    assert_eq!(ext("DELETE", &format!("/cards/{id}"), None, &write).1["deleted"], true);
    assert_eq!(ext("GET", &format!("/cards/{id}"), None, &read).0, 404);

    // Revoking works at once.
    let kid = s.call("GET", "/api/v1/server/api-keys", None, Some(&owner)).1["keys"][0]["id"].as_i64().unwrap();
    s.call("DELETE", &format!("/api/v1/server/api-keys/{kid}"), None, Some(&owner));
    assert_eq!(ext("GET", "", None, &write).0, 401);
    let log = s.call("GET", "/api/v1/modlog", None, Some(&owner)).1["log"].to_string();
    assert!(log.contains("created an API key") && log.contains("revoked an API key"));
}

#[test]
fn mcp_tools_for_ai_apps() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let (b, todo) = ("b".repeat(32), "1".repeat(32));
    let put = |kind: &str, uid: &str, data: Value| json!({ "kind": kind, "uid": uid, "boardUid": b, "data": data, "updatedAt": 1 });
    s.sync(&owner, json!({}), json!([put("board", &b, json!({ "name": "Ops" })), put("list", &todo, json!({ "name": "To do", "position": 0 }))]));
    let make = |access: &str| s.call("POST", "/api/v1/server/api-keys", Some(json!({ "name": access, "access": access })), Some(&owner)).1["key"].as_str().unwrap().to_string();
    let (read, write) = (make("read"), make("write"));
    let url = "/api/ext/v1/mcp";
    let rpc = |key: &str, method: &str, params: Value| s.call("POST", url, Some(json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params })), Some(key));
    // A tool's answer, or its error message.
    let tool = |key: &str, name: &str, args: Value| -> Result<Value, String> {
        let (st, r) = rpc(key, "tools/call", json!({ "name": name, "arguments": args }));
        assert_eq!((st, &r["id"]), (200, &json!(7)), "{r}");
        let text = r["result"]["content"][0]["text"].as_str().unwrap().to_string();
        if r["result"]["isError"] == true { Err(text) } else { Ok(serde_json::from_str(&text).unwrap()) }
    };

    // Keys are needed, and members' own tokens don't do.
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
    assert_eq!(s.call("POST", url, Some(hello.clone()), None).0, 401);
    assert_eq!(s.call("POST", url, Some(hello), Some(&owner)).0, 401);
    assert_eq!(s.call("GET", url, None, Some(&read)).0, 405);

    // Apps from before 2026-07-28 start with a handshake.
    let init = |v: &str| rpc(&read, "initialize", json!({ "protocolVersion": v, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } })).1["result"].clone();
    assert_eq!(init("2025-06-18")["protocolVersion"], "2025-06-18");
    assert_eq!(init("1999-01-01")["protocolVersion"], "2025-11-25");
    assert!(init("2025-06-18")["resultType"].is_null());
    let (st, empty) = s.raw("POST", url, Some(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string()), Some(&read), &[]);
    assert_eq!((st, empty.as_str()), (202, ""));

    // Newer ones name the version in each request.
    let meta = |v: &str| json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": v, "io.modelcontextprotocol/clientCapabilities": {} } });
    let found = rpc(&read, "server/discover", meta("2026-07-28")).1["result"].clone();
    assert_eq!((&found["resultType"], &found["supportedVersions"][0], &found["cacheScope"]), (&json!("complete"), &json!("2026-07-28"), &json!("private")));
    let (st, bad) = rpc(&read, "tools/list", meta("2099-01-01"));
    assert_eq!((st, &bad["error"]["code"]), (400, &json!(-32022)));
    let listed = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": meta("2026-07-28") }).to_string();
    let sent = |method: &str| s.raw("POST", url, Some(listed.clone()), Some(&read), &[("MCP-Protocol-Version", "2026-07-28"), ("Mcp-Method", method)]);
    assert_eq!((sent("tools/list").0, sent("tools/call").0), (200, 400));
    assert_eq!(rpc(&read, "nope", meta("2026-07-28")).0, 404);

    // Malformed messages are answered, not dropped.
    for body in ["{", "[]", "{}", r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#] {
        let (st, r) = s.raw("POST", url, Some(body.into()), Some(&read), &[]);
        assert!(st == 400 && r.contains("\"error\""), "{body}: {st} {r}");
    }
    assert_eq!(rpc(&read, "tools/call", json!({ "name": "drop_everything" })).1["error"]["code"], -32602);

    // Read keys see and use only the tools that read.
    let names = |key: &str| rpc(key, "tools/list", json!({})).1["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(!names(&read).contains(&"create_card".to_string()) && names(&write).contains(&"delete_card".to_string()));
    assert_eq!(tool(&read, "list_boards", json!({})).unwrap()["boards"][0]["name"], "Ops");
    for (t, a) in [("create_card", json!({ "boardId": b, "title": "x" })), ("delete_card", json!({ "cardId": "x" }))] {
        assert!(tool(&read, t, a).unwrap_err().contains("only read"));
    }

    // Members only sync when something changed, not each time an AI looks.
    let version = || s.call("GET", "/api/v1/wait?since=0", None, Some(&owner)).1["version"].as_u64().unwrap();
    let before = version();
    tool(&read, "get_board", json!({ "boardId": b })).unwrap();
    assert_eq!(version(), before);
    let card = tool(&write, "create_card", json!({ "boardId": b, "title": "Disk & \"quotes\" \u{e9}", "description": "\u{e9}".repeat(400) })).unwrap();
    assert!(version() > before);
    let id = card["id"].as_str().unwrap();

    let board = tool(&read, "get_board", json!({ "boardId": b })).unwrap();
    let short = &board["lists"][0]["cards"][0];
    assert_eq!((short["description"].as_str().unwrap().chars().count(), &short["descriptionCut"]), (301, &json!(true)));
    tool(&write, "add_comment", json!({ "cardId": id, "body": "On it" })).unwrap();
    let full = tool(&read, "get_card", json!({ "cardId": id })).unwrap();
    assert_eq!((full["description"].as_str().unwrap().chars().count(), &full["comments"][0]["body"]), (400, &json!("On it")));
    assert_eq!(tool(&write, "update_card", json!({ "cardId": id, "completed": true })).unwrap()["completed"], true);
    let find = |a: Value| tool(&read, "find_cards", a).unwrap()["cards"].as_array().unwrap().len();
    assert_eq!((find(json!({ "boardId": b, "text": "disk &", "completed": true })), find(json!({ "boardId": b, "completed": false }))), (1, 0));

    // Mistakes come back as something the AI can act on.
    assert_eq!(tool(&write, "update_card", json!({ "completed": true })).unwrap_err(), "cardId is required");
    assert!(tool(&write, "update_card", json!({ "cardId": id, "dueDate": "tomorrow" })).unwrap_err().contains("dueDate"));
    assert_eq!(tool(&write, "delete_card", json!({ "cardId": id })).unwrap()["deleted"], true);
    assert!(tool(&read, "get_card", json!({ "cardId": id })).is_err());
}

#[test]
fn server_api_rate_limit() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    // Requests are counted per key id for the whole process, and the other tests' servers
    // use the first few ids at the same time: take one they don't.
    let make = || s.call("POST", "/api/v1/server/api-keys", Some(json!({ "name": "busy" })), Some(&owner)).1["key"].as_str().unwrap().to_string();
    let key = (0..20).map(|_| make()).last().unwrap();
    let codes: Vec<u16> = (0..245).map(|_| s.call("GET", "/api/ext/v1", None, Some(&key)).0).collect();
    assert!(codes[..230].iter().all(|c| *c == 200));
    assert_eq!(*codes.last().unwrap(), 429);
}

#[test]
fn server_api_for_code_and_web_pages() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    // The description needs no key and points at the address the caller used.
    let (st, spec) = s.call("GET", "/api/ext/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    assert_eq!(spec["openapi"], "3.1.0");
    assert_eq!(spec["servers"][0]["url"], "http://localhost/api/ext/v1");
    assert!(spec["paths"]["/boards/{boardId}/cards"]["post"].is_object());
    // Web pages may call the API (it uses keys, never cookies), and only the API.
    let (st, head) = s.raw("OPTIONS", "/api/ext/v1/boards", None, None, &[("Origin", "https://example.com"), ("Access-Control-Request-Method", "POST")]);
    assert_eq!(st, 204);
    let key = s.call("POST", "/api/v1/server/api-keys", Some(json!({ "name": "web" })), Some(&owner)).1["key"].as_str().unwrap().to_string();
    let full = |path: &str, token: &str| {
        let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        write!(c, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAuthorization: Bearer {token}\r\n\r\n").unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        out.to_ascii_lowercase()
    };
    assert!(full("/api/ext/v1/boards", &key).contains("access-control-allow-origin: *"));
    assert!(!full("/api/v1/members", &owner).contains("access-control-allow-origin"));
    let _ = head;
    // The key also works in the X-Api-Key header.
    assert_eq!(s.raw("GET", "/api/ext/v1/boards", None, None, &[("X-Api-Key", &key)]).0, 200);
}

#[test]
fn only_owners_hold_api_keys() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let admin = tok(&s.join(&s.invite(&owner, "admin"), "Ada"));
    let editor = tok(&s.join(&s.invite(&owner, "member"), "Eve"));
    let make = |t: &str, name: &str| s.call("POST", "/api/v1/server/api-keys", Some(json!({ "name": name, "access": "write" })), Some(t));
    // Nobody but an owner makes, lists or revokes keys.
    for t in [&admin, &editor] {
        assert_eq!(make(t, "nope").0, 403);
        assert_eq!(s.call("GET", "/api/v1/server/api-keys", None, Some(t)).0, 403);
        assert_eq!(s.call("DELETE", "/api/v1/server/api-keys/1", None, Some(t)).0, 403);
    }
    let works = |key: &str| s.call("GET", "/api/ext/v1/boards", None, Some(key)).0;

    // A second owner's key stops working when they stop being an owner, and stays revoked.
    let co = s.join(&s.invite(&owner, "owner"), "Cora");
    let (co_uid, co_tok) = (co["user"]["uid"].as_str().unwrap().to_string(), tok(&co));
    let key = make(&co_tok, "co bot").1["key"].as_str().unwrap().to_string();
    assert_eq!(works(&key), 200);
    let role = |r: &str| s.call("PATCH", &format!("/api/v1/members/{co_uid}"), Some(json!({ "role": r })), Some(&owner)).0;
    assert_eq!(role("admin"), 200);
    assert_eq!(works(&key), 401, "demoted owner's key is dead");
    assert_eq!(role("owner"), 200);
    assert_eq!(works(&key), 401, "promoting again doesn't bring it back");

    // Even a key left in the database is refused once its maker isn't an active owner.
    let key = make(&co_tok, "co bot 2").1["key"].as_str().unwrap().to_string();
    let conn = tallystone_server::store::open(&_dir).unwrap();
    conn.execute("UPDATE users SET role = 'admin' WHERE uid = ?1", [&co_uid]).unwrap();
    assert_eq!(works(&key), 401);
    conn.execute("UPDATE users SET role = 'owner' WHERE uid = ?1", [&co_uid]).unwrap();
    assert_eq!(works(&key), 200);

    // Removed or banned owners take their keys with them.
    let keys = |n: i64| conn.query_row("SELECT COUNT(*) FROM api_keys WHERE created_by = ?1", [&co_uid], |r| r.get::<_, i64>(0)).unwrap() == n;
    assert!(keys(1));
    assert_eq!(s.call("POST", &format!("/api/v1/members/{co_uid}/ban"), Some(json!({})), Some(&owner)).0, 200);
    assert!(keys(0));
    assert_eq!(works(&key), 401);
    let dee = s.join(&s.invite(&owner, "owner"), "Dee");
    let dkey = make(&tok(&dee), "dee bot").1["key"].as_str().unwrap().to_string();
    assert_eq!(works(&dkey), 200);
    assert_eq!(s.call("DELETE", &format!("/api/v1/members/{}", dee["user"]["uid"].as_str().unwrap()), None, Some(&owner)).0, 200);
    assert_eq!(works(&dkey), 401);
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM api_keys", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn removed_boards_stay_their_creators() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let mel = s.join(&s.invite(&owner, "member"), "Mel");
    let (mt, mel_uid) = (tok(&mel), mel["user"]["uid"].as_str().unwrap().to_string());
    let zoe = tok(&s.join(&s.invite(&owner, "member"), "Zoe"));
    let b = "b".repeat(32);
    let board = |t: &str, at: i64, deleted: bool| s.sync(t, json!({}), json!([{ "kind": "board", "uid": b, "boardUid": b, "data": { "name": "Mine" }, "updatedAt": at, "deleted": deleted }]))["results"][0].clone();
    assert_eq!(board(&mt, 1, false)["ok"], true);
    assert_eq!(board(&mt, 2, true)["ok"], true);
    assert_eq!(board(&zoe, 3, false)["ok"], false, "someone else can't take it over");
    assert_eq!(board(&mt, 4, false)["ok"], true, "its creator can share it again");
    let (_, access) = s.call("GET", &format!("/api/v1/boards/{b}/access"), None, Some(&owner));
    assert_eq!(access["createdBy"], mel_uid.as_str());
    assert_eq!(s.call("PUT", &format!("/api/v1/boards/{b}/access"), Some(json!({ "access": "restricted", "members": [] })), Some(&zoe)).0, 403);
}

#[test]
fn bad_dates_are_dropped_and_cannot_stop_the_server() {
    let (s, code, dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let b = "b".repeat(32);
    let r = s.sync(&owner, json!({}), json!([
        { "kind": "board", "uid": b, "boardUid": b, "data": { "name": "B" }, "updatedAt": 1 },
        { "kind": "card", "uid": "c1", "boardUid": b, "data": { "title": "Bad", "dueDate": "000000000é", "startDate": "soon" }, "updatedAt": 1 },
        { "kind": "card", "uid": "c2", "boardUid": b, "data": { "title": "Good", "dueDate": "2027-01-05T09:30" }, "updatedAt": 1 },
    ]));
    assert!(r["results"].as_array().unwrap().iter().all(|x| x["ok"] == true));
    let all = s.sync(&owner, json!({ &b: 0 }), json!([]));
    let card = |uid: &str| all["changes"].as_array().unwrap().iter().find(|c| c["uid"] == uid).unwrap()["data"].clone();
    assert!(card("c1").get("dueDate").is_none() && card("c1").get("startDate").is_none());
    assert_eq!(card("c2")["dueDate"], "2027-01-05T09:30");
    // Even if a bad date got stored (an older server let them in), the server keeps answering.
    let conn = tallystone_server::store::open(&dir).unwrap();
    conn.execute("UPDATE entities SET data = json_set(data, '$.dueDate', '000000000é') WHERE uid = 'c2'", []).unwrap();
    assert_eq!(s.call("GET", "/api/v1/info", None, None).0, 200);
}

#[test]
fn files_only_reach_people_who_can_open_their_board() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let mel = tok(&s.join(&s.invite(&owner, "member"), "Mel"));
    let (open, secret) = ("a".repeat(32), "b".repeat(32));
    let (pic, doc) = ("wallpaper bytes", "secret plans");
    let hash = tallystone_server::store::hash;
    assert_eq!(put_blob(&s, &owner, pic), 200);
    assert_eq!(put_blob(&s, &owner, doc), 200);
    s.sync(&owner, json!({}), json!([
        { "kind": "board", "uid": open, "boardUid": open, "data": { "name": "Open", "wallpaper": hash(pic) }, "updatedAt": 1 },
        { "kind": "board", "uid": secret, "boardUid": secret, "data": { "name": "Secret" }, "updatedAt": 1 },
        { "kind": "attachment", "uid": "a1", "boardUid": secret, "data": { "cardUid": "c1", "blob": hash(doc) }, "updatedAt": 1 },
    ]));
    s.call("PUT", &format!("/api/v1/boards/{secret}/access"), Some(json!({ "access": "restricted", "members": [] })), Some(&owner));
    let get = |t: &str, h: &str| s.raw("GET", &format!("/api/v1/blobs/{h}"), None, Some(t), &[]);
    assert_eq!(get(&mel, &hash(pic)), (200, pic.to_string()));
    assert_eq!(get(&mel, &hash(doc)).0, 404, "not on a board Mel can open");
    assert_eq!(get(&owner, &hash(doc)).1, doc);
    // Uploaders can always check their own files (apps do before sharing them).
    assert_eq!(put_blob(&s, &mel, "draft"), 200);
    assert_eq!(s.raw("HEAD", &format!("/api/v1/blobs/{}", hash("draft")), None, Some(&mel), &[]).0, 200);
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    write!(c, "GET /api/v1/blobs/{} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {mel}\r\n\r\n", hash(pic)).unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    assert!(out.to_ascii_lowercase().contains("x-content-type-options: nosniff"));
}

#[test]
fn restoring_keeps_bans_and_revocations() {
    let (s, code, dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let mel = s.join(&s.invite(&owner, "member"), "Mel");
    let zoe = s.join(&s.invite(&owner, "member"), "Zoe");
    let key = s.call("POST", "/api/v1/server/api-keys", Some(json!({ "name": "bot" })), Some(&owner)).1["key"].as_str().unwrap().to_string();
    s.sync(&owner, json!({}), json!([{ "kind": "board", "uid": "w1", "boardUid": "w1", "data": { "name": "W" }, "updatedAt": 1 }]));
    let hook = s.call("POST", "/api/v1/hooks", Some(json!({ "kind": "incoming", "boardUid": "w1" })), Some(&owner)).1["secret"].as_str().unwrap().to_string();
    let name = s.call("POST", "/api/v1/server/backups", Some(json!({})), Some(&owner)).1["name"].as_str().unwrap().to_string();

    // After the backup: Mel is banned, Zoe removed, the key and the webhook revoked.
    s.call("POST", &format!("/api/v1/members/{}/ban", mel["user"]["uid"].as_str().unwrap()), Some(json!({})), Some(&owner));
    s.call("DELETE", &format!("/api/v1/members/{}", zoe["user"]["uid"].as_str().unwrap()), None, Some(&owner));
    let kid = s.call("GET", "/api/v1/server/api-keys", None, Some(&owner)).1["keys"][0]["id"].as_i64().unwrap();
    s.call("DELETE", &format!("/api/v1/server/api-keys/{kid}"), None, Some(&owner));
    let hid = s.call("GET", "/api/v1/hooks", None, Some(&owner)).1["hooks"][0]["id"].as_i64().unwrap();
    s.call("DELETE", &format!("/api/v1/hooks/{hid}"), None, Some(&owner));

    assert_eq!(s.call("POST", &format!("/api/v1/server/backups/{name}/restore"), Some(json!({})), Some(&owner)).0, 200);
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&tok(&mel))).0, 401);
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&tok(&zoe))).0, 401);
    assert_eq!(s.call("GET", "/api/ext/v1", None, Some(&key)).0, 401);
    assert_eq!(s.raw("POST", &format!("/hooks/{hook}"), Some(json!({ "text": "x" }).to_string()), None, &[]).0, 404);
    assert_eq!(s.call("GET", "/api/v1/bans", None, Some(&owner)).1["bans"].as_array().unwrap().len(), 1);
    assert_eq!(s.call("GET", "/api/v1/me", None, Some(&owner)).0, 200, "nobody is signed out");
    let _ = dir;
}

#[test]
fn one_member_cannot_take_every_wait_slot() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let mel = tok(&s.join(&s.invite(&owner, "member"), "Mel"));
    let v = s.call("GET", "/api/v1/wait?since=0", None, Some(&owner)).1["version"].as_u64().unwrap();
    let held: Vec<_> = (0..8)
        .map(|_| {
            let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
            write!(c, "GET /api/v1/wait?since={v} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {owner}\r\n\r\n").unwrap();
            c
        })
        .collect();
    // The held waits register on their own threads, which can take a while on a busy
    // machine. A wait from version 0 answers at once, so it probes for a free slot
    // without blocking: once all eight are taken it gets 429.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut status = 0;
    while std::time::Instant::now() < deadline {
        status = s.call("GET", "/api/v1/wait?since=0", None, Some(&owner)).0;
        if status == 429 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(status, 429, "the ninth wait from one member is refused");
    // Others still wait as usual (a change wakes them).
    let t = std::time::Instant::now();
    assert_eq!(s.call("GET", "/api/v1/wait?since=0", None, Some(&mel)).0, 200);
    assert!(t.elapsed() < std::time::Duration::from_secs(5));
    drop(held);
}

#[test]
fn sync_takes_a_bounded_number_of_changes() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let many: Vec<Value> = (0..20_001).map(|n| json!({ "kind": "card", "uid": format!("c{n}"), "boardUid": "", "data": {}, "updatedAt": 1, "deleted": true })).collect();
    assert_eq!(s.call("POST", "/api/v1/sync", Some(json!({ "boards": {}, "changes": many })), Some(&owner)).0, 413);
}

#[test]
fn discord_bridge_is_for_owners() {
    let (s, code, _dir) = server();
    let owner = tok(&s.join(&code, "Olive"));
    let admin = tok(&s.join(&s.invite(&owner, "admin"), "Ada"));
    assert_eq!(s.call("PATCH", "/api/v1/extras", Some(json!({ "discordBoard": "x" })), Some(&admin)).0, 403);
    assert_eq!(s.call("PATCH", "/api/v1/extras", Some(json!({ "digestHour": "7" })), Some(&admin)).0, 200);
    assert_eq!(s.call("PATCH", "/api/v1/extras", Some(json!({ "discordBoard": "x" })), Some(&owner)).0, 200);
}

#[test]
fn first_owner_invite_stays_out_of_the_database() {
    use tallystone_server::store;
    let dir = std::env::temp_dir().join(format!("tallystone-owner-{}", store::random_hex(4)));
    let cfg = Config { data_dir: dir.clone(), bind: "127.0.0.1:0".into(), name: None, public_url: None };
    let code = tallystone_server::init(&cfg).unwrap().expect("owner invite");
    assert_eq!(tallystone_server::init(&cfg).unwrap().as_deref(), Some(code.as_str()), "the same code after a restart");
    let conn = store::open(&dir).unwrap();
    assert!(store::meta(&conn, "ownerInvite").is_none());
    let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    let has = |p: &std::path::Path| std::fs::read(p).unwrap_or_default().windows(code.len()).any(|w| w == code.as_bytes());
    assert!(!has(&dir.join("community.db")) && !has(&dir.join("community.db-wal")));
    store::redeem(&conn, &code, &store::Profile { device: "d", name: "Olive", color: "sky", avatar: "", bio: "" }).unwrap();
    assert!(tallystone_server::init(&cfg).unwrap().is_none());
    assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !has(&e.path())));
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}
