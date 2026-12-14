//! Board import from CSV files (Asana, Jira, Notion, spreadsheets) and Asana JSON exports.
use super::{BoardFile, CardFile, ListFile};
use crate::error::{bad, AppResult};
use crate::models::TemplateLabel;
use std::collections::HashMap;

/// Parse CSV text (RFC 4180: quoted fields, doubled quotes, newlines in quotes).
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}');
    // Some exports (e.g. European Excel) use semicolons.
    let first = text.lines().next().unwrap_or("");
    let sep = if first.matches(';').count() > first.matches(',').count() { ';' } else { ',' };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == sep {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|f| !f.trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            field.push(c);
        }
    }
    row.push(field);
    if row.iter().any(|f| !f.trim().is_empty()) {
        rows.push(row);
    }
    rows
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

fn month(s: &str) -> Option<u32> {
    let s = s.to_lowercase();
    MONTHS.iter().position(|m| s.starts_with(m)).map(|i| i as u32 + 1)
}

fn year(y: i64) -> i64 {
    if y < 100 { 2000 + y } else { y }
}

/// Best-effort date parsing into YYYY-MM-DD.
pub fn parse_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    // Notion ranges: "January 5, 2024 → January 9, 2024" — keep the start.
    let s = s.split('→').next().unwrap_or(s).trim();
    let fmt = |y: i64, m: u32, d: u32| (1..=12).contains(&m) && (1..=31).contains(&d) && (1970..=2200).contains(&y)
        .then_some(()).is_some();
    let out = |y: i64, m: u32, d: u32| fmt(y, m, d).then(|| format!("{y:04}-{m:02}-{d:02}"));
    let num = |x: &str| x.trim().parse::<i64>().ok();
    // ISO: 2024-01-05 or 2024-01-05T10:00:00Z
    if s.len() >= 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        return out(num(&s[0..4])?, num(&s[5..7])? as u32, num(&s[8..10])? as u32);
    }
    let words: Vec<&str> = s.split(|c: char| c == ' ' || c == ',').filter(|w| !w.is_empty()).collect();
    // Jira: 05/Jan/24 9:00 AM
    let date_part = words.first().copied().unwrap_or("");
    let parts: Vec<&str> = date_part.split(['/', '.', '-']).collect();
    if parts.len() == 3 {
        if let Some(m) = month(parts[1]) {
            return out(year(num(parts[2])?), m, num(parts[0])? as u32);
        }
        let (a, b, c) = (num(parts[0])?, num(parts[1])?, num(parts[2])?);
        if a > 31 {
            return out(a, b as u32, c as u32); // 2024/01/05
        }
        // Prefer US month/day (Asana, Notion US) unless the first number can't be a month.
        return if a > 12 { out(year(c), b as u32, a as u32) } else { out(year(c), a as u32, b as u32) };
    }
    // "January 5 2024" / "Jan 5, 2024" / "5 January 2024"
    if words.len() >= 3 {
        if let Some(m) = month(words[0]) {
            return out(year(num(words[2])?), m, num(words[1])? as u32);
        }
        if let Some(m) = month(words[1]) {
            return out(year(num(words[2])?), m, num(words[0])? as u32);
        }
    }
    None
}

fn priority(s: &str) -> i64 {
    match s.trim().to_lowercase().as_str() {
        "highest" | "urgent" | "critical" | "blocker" | "p0" => 4,
        "high" | "p1" => 3,
        "medium" | "normal" | "p2" => 2,
        "low" | "lowest" | "minor" | "trivial" | "p3" | "p4" => 1,
        _ => 0,
    }
}

const LABEL_COLORS: [&str; 7] = ["sky", "emerald", "amber", "violet", "rose", "teal", "red"];

/// Which column holds what, from header names used by common tools.
struct Columns {
    title: Option<usize>,
    list: Option<usize>,
    description: Vec<usize>,
    due: Option<usize>,
    start: Option<usize>,
    labels: Vec<usize>,
    priority: Option<usize>,
    done: Option<usize>,
    assignees: Vec<usize>,
    subtask_of: Option<usize>,
}

fn find(headers: &[String], names: &[&str]) -> Option<usize> {
    names.iter().find_map(|n| headers.iter().position(|h| h == n))
}

fn find_all(headers: &[String], names: &[&str]) -> Vec<usize> {
    headers.iter().enumerate().filter(|(_, h)| names.contains(&h.as_str())).map(|(i, _)| i).collect()
}

fn columns(raw: &[String]) -> Columns {
    let h: Vec<String> = raw.iter().map(|s| s.trim().to_lowercase()).collect();
    Columns {
        title: find(&h, &["name", "title", "summary", "task name", "task", "card", "card name", "issue"]).or(Some(0)),
        list: find(&h, &["section/column", "section", "column", "list", "status", "stage", "state", "list name"]),
        description: find_all(&h, &["description", "notes", "desc", "details", "body"]),
        due: find(&h, &["due date", "due", "due on", "deadline", "date"]),
        start: find(&h, &["start date", "start", "start on"]),
        labels: find_all(&h, &["tags", "labels", "label", "tag", "components", "component/s", "type", "issue type"]),
        priority: find(&h, &["priority"]),
        done: find(&h, &["completed at", "completed", "done", "resolved", "resolution", "status category", "complete"]),
        assignees: find_all(&h, &["assignee", "assignees", "assigned to", "owner", "members", "person"]),
        subtask_of: find(&h, &["parent task", "parent", "parent summary", "sub-task of"]),
    }
}

fn is_done(header: &str, value: &str) -> bool {
    let v = value.trim().to_lowercase();
    if v.is_empty() {
        return false;
    }
    match header {
        // Asana "Completed At" holds a date when done; Jira "Resolved"/"Resolution" a value.
        "completed at" | "resolved" => true,
        "resolution" => !["unresolved", "none"].contains(&v.as_str()),
        _ => ["yes", "true", "done", "complete", "completed", "1", "x", "✓", "__yes__"].contains(&v.as_str()),
    }
}

fn split_multi(v: &str) -> Vec<String> {
    v.split([',', ';', '|']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Convert CSV rows into a board: one list per status/section, labels from tags.
pub fn from_csv(text: &str, name: &str, _members: &[String]) -> AppResult<BoardFile> {
    let rows = parse_csv(text);
    let Some((head, body)) = rows.split_first() else { return Err(bad("The CSV file is empty")) };
    if body.is_empty() {
        return Err(bad("The CSV file has headers but no rows"));
    }
    let c = columns(head);
    let lower: Vec<String> = head.iter().map(|s| s.trim().to_lowercase()).collect();
    let get = |r: &Vec<String>, i: Option<usize>| i.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();

    let mut list_order: Vec<String> = Vec::new();
    let mut lists: HashMap<String, Vec<CardFile>> = HashMap::new();
    let mut label_order: Vec<String> = Vec::new();
    let mut subtasks: Vec<(String, String, bool)> = Vec::new();
    let mut index: HashMap<String, (String, usize)> = HashMap::new();

    for r in body {
        let title = get(r, c.title);
        if title.is_empty() {
            continue;
        }
        let done = c.done.map(|i| is_done(&lower[i], r.get(i).map(String::as_str).unwrap_or(""))).unwrap_or(false);
        let parent = get(r, c.subtask_of);
        if !parent.is_empty() {
            subtasks.push((parent, title, done));
            continue;
        }
        let mut labels = Vec::new();
        for &i in &c.labels {
            for l in split_multi(r.get(i).map(String::as_str).unwrap_or("")) {
                if !label_order.iter().any(|x| x.eq_ignore_ascii_case(&l)) {
                    label_order.push(l.clone());
                }
                labels.push(l);
            }
        }
        let description = c.description.iter().filter_map(|&i| r.get(i)).map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        let assignees = c.assignees.iter().flat_map(|&i| split_multi(r.get(i).map(String::as_str).unwrap_or(""))).collect();
        let mut list = get(r, c.list);
        if list.is_empty() {
            list = if done { "Done".into() } else { "To do".into() };
        }
        if !lists.contains_key(&list) {
            list_order.push(list.clone());
        }
        let cards = lists.entry(list.clone()).or_default();
        index.insert(title.to_lowercase(), (list.clone(), cards.len()));
        cards.push(CardFile {
            title,
            description,
            priority: c.priority.map(|i| priority(r.get(i).map(String::as_str).unwrap_or(""))).unwrap_or(0),
            due_date: parse_date(&get(r, c.due)),
            start_date: parse_date(&get(r, c.start)),
            completed: done,
            labels,
            assignees,
            ..Default::default()
        });
    }
    // Asana/Jira sub-tasks become checklist items on their parent when it's in the file.
    for (parent, title, done) in subtasks {
        if let Some((list, i)) = index.get(&parent.to_lowercase()) {
            if let Some(card) = lists.get_mut(list).and_then(|v| v.get_mut(*i)) {
                card.checklist.push((title, done));
                continue;
            }
        }
        let list = list_order.first().cloned().unwrap_or_else(|| "To do".into());
        if !lists.contains_key(&list) {
            list_order.push(list.clone());
        }
        lists.entry(list).or_default().push(CardFile { title, completed: done, ..Default::default() });
    }
    if list_order.is_empty() {
        return Err(bad("No cards found. The CSV needs a title column such as Name, Title or Summary."));
    }
    let done_names = ["done", "complete", "completed", "closed", "resolved", "finished"];
    Ok(BoardFile {
        format: "tallystone-board".into(),
        name: name.to_string(),
        description: String::new(),
        background: String::new(),
        labels: label_order
            .iter()
            .enumerate()
            .map(|(i, n)| TemplateLabel { name: n.clone(), color: LABEL_COLORS[i % LABEL_COLORS.len()].into() })
            .collect(),
        fields: vec![],
        lists: list_order
            .into_iter()
            .map(|n| ListFile {
                is_done: done_names.contains(&n.to_lowercase().as_str()),
                cards: lists.remove(&n).unwrap_or_default(),
                name: n,
                wip_limit: 0,
                color: String::new(),
            })
            .collect(),
    })
}

/// Asana JSON export ({"data": [task, ...]}).
pub fn from_asana_json(v: &serde_json::Value, name: &str) -> AppResult<BoardFile> {
    let mut lines = vec![vec![
        "Name".to_string(), "Section/Column".into(), "Notes".into(), "Due Date".into(), "Start Date".into(),
        "Tags".into(), "Completed".into(), "Assignee".into(), "Parent task".into(),
    ]];
    fn push(lines: &mut Vec<Vec<String>>, t: &serde_json::Value, parent: &str) {
        let s = |k: &str| t[k].as_str().unwrap_or("").to_string();
        let section = t["memberships"].as_array().and_then(|m| m.iter().find_map(|x| x["section"]["name"].as_str())).unwrap_or("").to_string();
        let tags = t["tags"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        lines.push(vec![
            s("name"), section, s("notes"), s("due_on"), s("start_on"), tags,
            if t["completed"] == true { "yes".into() } else { String::new() },
            t["assignee"]["name"].as_str().unwrap_or("").to_string(),
            parent.to_string(),
        ]);
        for sub in t["subtasks"].as_array().into_iter().flatten() {
            push(lines, sub, t["name"].as_str().unwrap_or(""));
        }
    }
    for t in v["data"].as_array().into_iter().flatten() {
        push(&mut lines, t, "");
    }
    let csv = lines
        .iter()
        .map(|r| r.iter().map(|f| format!("\"{}\"", f.replace('"', "\"\""))).collect::<Vec<_>>().join(","))
        .collect::<Vec<_>>()
        .join("\n");
    let name = v["data"][0]["projects"][0]["name"].as_str().unwrap_or(name);
    from_csv(&csv, name, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_date("2024-01-05").as_deref(), Some("2024-01-05"));
        assert_eq!(parse_date("2024-01-05T10:00:00Z").as_deref(), Some("2024-01-05"));
        assert_eq!(parse_date("05/Jan/24 9:00 AM").as_deref(), Some("2024-01-05"));
        assert_eq!(parse_date("01/31/2024").as_deref(), Some("2024-01-31"));
        assert_eq!(parse_date("31/01/2024").as_deref(), Some("2024-01-31"));
        assert_eq!(parse_date("January 5, 2024").as_deref(), Some("2024-01-05"));
        assert_eq!(parse_date("January 5, 2024 → January 9, 2024").as_deref(), Some("2024-01-05"));
        assert_eq!(parse_date("nope"), None);
    }

    #[test]
    fn csv_quotes() {
        let r = parse_csv("a,b\n\"x, y\",\"he said \"\"hi\"\"\nnext\"\n");
        assert_eq!(r, vec![vec!["a", "b"], vec!["x, y", "he said \"hi\"\nnext"]]);
    }

    #[test]
    fn jira_csv() {
        let csv = "Summary,Status,Priority,Labels,Labels,Due date,Assignee,Resolution\n\
                   Fix login,In Progress,High,auth,urgent,05/Jan/24 9:00 AM,Sam,\n\
                   Ship it,Done,Low,,,,,Done\n";
        let b = from_csv(csv, "Jira", &[]).unwrap();
        assert_eq!(b.lists.len(), 2);
        assert_eq!(b.lists[0].name, "In Progress");
        let c = &b.lists[0].cards[0];
        assert_eq!((c.priority, c.due_date.as_deref(), c.labels.len(), c.completed), (3, Some("2024-01-05"), 2, false));
        assert_eq!(c.assignees, vec!["Sam".to_string()]);
        assert!(b.lists[1].is_done && b.lists[1].cards[0].completed);
    }

    #[test]
    fn asana_csv_subtasks() {
        let csv = "Task ID,Created At,Completed At,Name,Section/Column,Assignee,Due Date,Tags,Notes,Parent task\n\
                   1,2024-01-01,,Plan launch,Backlog,,2024-02-01,\"Marketing, Q1\",Some notes,\n\
                   2,2024-01-01,2024-01-03,Write copy,Backlog,,,,,Plan launch\n";
        let b = from_csv(csv, "Asana", &[]).unwrap();
        let c = &b.lists[0].cards[0];
        assert_eq!(c.title, "Plan launch");
        assert_eq!(c.checklist, vec![("Write copy".to_string(), true)]);
        assert_eq!(b.labels.len(), 2);
    }
}
