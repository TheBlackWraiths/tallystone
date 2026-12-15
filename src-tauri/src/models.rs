use rusqlite::Row;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: i64,
    pub name: String,
    pub position: i64,
    pub description: String,
    pub color: String,
    pub starred: bool,
    /// Set when the workspace came from a community (its boards are shared there).
    pub community: Option<i64>,
}

impl Workspace {
    pub const COLS: &'static str = "id, name, position, description, color, starred, community";
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Workspace {
            id: r.get(0)?,
            name: r.get(1)?,
            position: r.get(2)?,
            description: r.get(3)?,
            color: r.get(4)?,
            starred: r.get(5)?,
            community: r.get(6)?,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub id: i64,
    pub workspace_id: i64,
    pub name: String,
    pub description: String,
    pub position: i64,
    pub starred: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub background: String,
    pub archived: bool,
    pub default_view: String,
    pub list_width: i64,
    /// Blob hash of the wallpaper image ("" for none).
    pub wallpaper: String,
    /// "subtle" or "solid" label chips.
    pub label_style: String,
    pub card_aging: bool,
    /// Kanban swimlanes: "", "member", "priority" or "label".
    pub swimlanes: String,
}

impl Board {
    pub const COLS: &'static str = "id, workspace_id, name, description, position, starred, created_at, updated_at, \
        background, archived, default_view, list_width, wallpaper, label_style, card_aging, swimlanes";
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Board {
            id: r.get(0)?,
            workspace_id: r.get(1)?,
            name: r.get(2)?,
            description: r.get(3)?,
            position: r.get(4)?,
            starred: r.get(5)?,
            created_at: r.get(6)?,
            updated_at: r.get(7)?,
            background: r.get(8)?,
            archived: r.get(9)?,
            default_view: r.get(10)?,
            list_width: r.get(11)?,
            wallpaper: r.get(12)?,
            label_style: r.get(13)?,
            card_aging: r.get(14)?,
            swimlanes: r.get(15)?,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    pub id: i64,
    pub board_id: i64,
    pub name: String,
    pub position: i64,
    pub wip_limit: i64,
    pub archived: bool,
    pub color: String,
    pub is_done: bool,
}

impl List {
    pub const COLS: &'static str = "id, board_id, name, position, wip_limit, archived, color, is_done";
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(List {
            id: r.get(0)?,
            board_id: r.get(1)?,
            name: r.get(2)?,
            position: r.get(3)?,
            wip_limit: r.get(4)?,
            archived: r.get(5)?,
            color: r.get(6)?,
            is_done: r.get(7)?,
        })
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: i64,
    pub list_id: i64,
    pub board_id: i64,
    pub title: String,
    pub description: String,
    pub priority: i64,
    pub due_date: Option<String>,
    pub start_date: Option<String>,
    pub completed: bool,
    pub completed_at: Option<i64>,
    pub archived: bool,
    pub position: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub estimate: i64,
    pub recurrence: String,
    pub milestone_id: Option<i64>,
    pub checklist_total: i64,
    pub checklist_done: i64,
    pub attachment_count: i64,
    pub comment_count: i64,
    pub time_spent: i64,
    pub timer_started: Option<i64>,
    pub blocked_by: i64,
    pub label_ids: Vec<i64>,
    pub member_ids: Vec<i64>,
    /// Color name, "image:<attachment id>", or "".
    pub cover: String,
    pub is_template: bool,
    pub remind_at: Option<i64>,
    pub snoozed_until: Option<i64>,
    pub remind_repeat: String,
}

impl Card {
    pub const SELECT: &'static str = "SELECT c.id, c.list_id, l.board_id, c.title, c.description, c.priority, c.due_date, \
        c.start_date, c.completed, c.completed_at, c.archived, c.position, c.created_at, c.updated_at, \
        c.estimate, c.recurrence, c.milestone_id, \
        (SELECT COUNT(*) FROM checklist_items i WHERE i.card_id = c.id), \
        (SELECT COUNT(*) FROM checklist_items i WHERE i.card_id = c.id AND i.done = 1), \
        (SELECT COUNT(*) FROM attachments a WHERE a.card_id = c.id), \
        (SELECT COUNT(*) FROM comments m WHERE m.card_id = c.id), \
        (SELECT COALESCE(SUM(t.ended_at - t.started_at), 0) / 60000 FROM time_entries t WHERE t.card_id = c.id AND t.ended_at IS NOT NULL), \
        (SELECT t.started_at FROM time_entries t WHERE t.card_id = c.id AND t.ended_at IS NULL LIMIT 1), \
        (SELECT COUNT(*) FROM card_dependencies d JOIN cards x ON x.id = d.depends_on_id WHERE d.card_id = c.id AND x.completed = 0), \
        c.cover, c.is_template, c.remind_at, c.snoozed_until, c.remind_repeat \
        FROM cards c JOIN lists l ON l.id = c.list_id";
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Card {
            id: r.get(0)?,
            list_id: r.get(1)?,
            board_id: r.get(2)?,
            title: r.get(3)?,
            description: r.get(4)?,
            priority: r.get(5)?,
            due_date: r.get(6)?,
            start_date: r.get(7)?,
            completed: r.get(8)?,
            completed_at: r.get(9)?,
            archived: r.get(10)?,
            position: r.get(11)?,
            created_at: r.get(12)?,
            updated_at: r.get(13)?,
            estimate: r.get(14)?,
            recurrence: r.get(15)?,
            milestone_id: r.get(16)?,
            checklist_total: r.get(17)?,
            checklist_done: r.get(18)?,
            attachment_count: r.get(19)?,
            comment_count: r.get(20)?,
            time_spent: r.get(21)?,
            timer_started: r.get(22)?,
            blocked_by: r.get(23)?,
            label_ids: Vec::new(),
            member_ids: Vec::new(),
            cover: r.get(24)?,
            is_template: r.get(25)?,
            remind_at: r.get(26)?,
            snoozed_until: r.get(27)?,
            remind_repeat: r.get(28)?,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub id: i64,
    pub board_id: i64,
    pub name: String,
    pub color: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChecklistItem {
    pub id: i64,
    pub card_id: i64,
    pub parent_id: Option<i64>,
    pub text: String,
    pub done: bool,
    pub position: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: i64,
    pub card_id: i64,
    pub name: String,
    pub path: String,
    pub size: i64,
    pub created_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: i64,
    pub board_id: i64,
    pub card_id: Option<i64>,
    pub member_id: Option<i64>,
    pub action: String,
    pub created_at: i64,
}

impl Activity {
    pub const COLS: &'static str = "id, board_id, card_id, member_id, action, created_at";
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Activity {
            id: r.get(0)?,
            board_id: r.get(1)?,
            card_id: r.get(2)?,
            member_id: r.get(3)?,
            action: r.get(4)?,
            created_at: r.get(5)?,
        })
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub color: String,
    pub avatar: String,
    pub bio: String,
    /// Set when this profile belongs to a community account.
    pub community: bool,
}

impl Member {
    pub const COLS: &'static str = "id, name, email, color, avatar, bio, uid IS NOT NULL";
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Member { id: r.get(0)?, name: r.get(1)?, email: r.get(2)?, color: r.get(3)?, avatar: r.get(4)?, bio: r.get(5)?, community: r.get(6)? })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceMember {
    pub member: Member,
    pub role: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: i64,
    pub card_id: i64,
    pub member_id: Option<i64>,
    pub body: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// Thread parent (replies are one level deep).
    pub parent_id: Option<i64>,
    pub reactions: Vec<Reaction>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub emoji: String,
    pub member_ids: Vec<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomField {
    pub id: i64,
    pub board_id: i64,
    pub name: String,
    pub kind: String,
    pub options: Vec<String>,
    pub position: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldValue {
    pub card_id: i64,
    pub field_id: i64,
    pub value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeEntry {
    pub id: i64,
    pub card_id: i64,
    pub member_id: Option<i64>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub note: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    pub id: i64,
    pub board_id: i64,
    pub name: String,
    pub due_date: Option<String>,
    pub completed: bool,
}

/// Lightweight reference to a card, possibly on another board.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardRef {
    pub id: i64,
    pub title: String,
    pub completed: bool,
    pub board_id: i64,
    pub board_name: String,
    pub list_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardData {
    pub board: Board,
    pub lists: Vec<List>,
    pub cards: Vec<Card>,
    pub labels: Vec<Label>,
    pub members: Vec<WorkspaceMember>,
    pub fields: Vec<CustomField>,
    pub field_values: Vec<FieldValue>,
    pub milestones: Vec<Milestone>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDetail {
    pub card: Card,
    pub list_name: String,
    pub checklist: Vec<ChecklistItem>,
    pub attachments: Vec<Attachment>,
    pub activity: Vec<Activity>,
    pub comments: Vec<Comment>,
    pub time_entries: Vec<TimeEntry>,
    pub blocked_by: Vec<CardRef>,
    pub blocking: Vec<CardRef>,
    pub links: Vec<CardRef>,
}

/// A card with location context, used by cross-board views.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRow {
    pub card: Card,
    pub board_name: String,
    pub list_name: String,
    pub workspace_id: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub kind: String,
    pub id: i64,
    pub title: String,
    pub subtitle: String,
    pub board_id: i64,
    pub workspace_id: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    pub id: i64,
    pub name: String,
    pub query: String,
    pub created_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub board_id: Option<i64>,
    pub card_id: Option<i64>,
    pub member_id: Option<i64>,
    pub read: bool,
    pub created_at: i64,
}

impl Notification {
    pub const COLS: &'static str = "id, kind, title, body, board_id, card_id, member_id, read, created_at";
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Notification {
            id: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(2)?,
            body: r.get(3)?,
            board_id: r.get(4)?,
            card_id: r.get(5)?,
            member_id: r.get(6)?,
            read: r.get(7)?,
            created_at: r.get(8)?,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Webhook {
    pub id: i64,
    pub url: String,
    pub events: String,
    pub enabled: bool,
    pub last_status: String,
    pub created_at: i64,
    pub name: String,
    pub format: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    pub list_names: Vec<String>,
    pub card_count: usize,
}

#[derive(Serialize, Deserialize, Default)]
pub struct TemplateData {
    pub lists: Vec<TemplateList>,
    pub labels: Vec<TemplateLabel>,
}

#[derive(Serialize, Deserialize)]
pub struct TemplateList {
    pub name: String,
    #[serde(default)]
    pub cards: Vec<TemplateCard>,
}

#[derive(Serialize, Deserialize)]
pub struct TemplateCard {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub priority: i64,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub checklist: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct TemplateLabel {
    pub name: String,
    pub color: String,
}
