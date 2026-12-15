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
