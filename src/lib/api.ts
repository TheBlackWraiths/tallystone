import { invoke } from "@tauri-apps/api/core";

export interface Workspace { id: number; name: string; position: number; description: string; color: string; starred: boolean; /** Set when it came from a community. */ community: number | null }
export type BoardViewKind = "kanban" | "table" | "calendar" | "timeline" | "list" | "dashboard" | "workload";
export interface Board {
  id: number; workspaceId: number; name: string; description: string; position: number; starred: boolean;
  createdAt: number; updatedAt: number; background: string; archived: boolean; defaultView: BoardViewKind; listWidth: number;
  wallpaper: string; labelStyle: "subtle" | "solid"; cardAging: boolean; swimlanes: Swimlanes;
}
export type Swimlanes = "" | "member" | "priority" | "label";
export interface List {
  id: number; boardId: number; name: string; position: number; wipLimit: number; archived: boolean; color: string; isDone: boolean;
}
export interface Card {
  id: number; listId: number; boardId: number; title: string; description: string; priority: number;
  dueDate: string | null; startDate: string | null; completed: boolean; completedAt: number | null; archived: boolean;
  position: number; createdAt: number; updatedAt: number; estimate: number; recurrence: string; milestoneId: number | null;
  checklistTotal: number; checklistDone: number; attachmentCount: number; commentCount: number; timeSpent: number;
  timerStarted: number | null; blockedBy: number; labelIds: number[]; memberIds: number[];
  cover: string; isTemplate: boolean; remindAt: number | null; snoozedUntil: number | null; remindRepeat: string;
}
export interface Presence { uid: string; name: string; memberId: number | null; boardId: number | null; cardId: number | null; typing: boolean }
export interface CommunityActivity { kind: string; title: string | null; deleted: boolean; completed: boolean; at: number; board: string; by: string | null; byUid: string | null }
export interface DigestConfig { enabled: boolean; url: string; frequency: "daily" | "weekly"; hour: number; workspaceId: number; lastSent: string }
export interface KeyResult {
  id: number; goalId: number; title: string; kind: "number" | "cards"; startValue: number; target: number; current: number;
  unit: string; cardIds: number[]; cardsDone: number; progress: number;
}
export interface Goal {
  id: number; workspaceId: number; title: string; description: string; dueDate: string | null; color: string; createdAt: number;
  keyResults: KeyResult[]; progress: number;
}
export interface Label { id: number; boardId: number; name: string; color: string }
export interface ChecklistItem { id: number; cardId: number; parentId: number | null; text: string; done: boolean; position: number }
export interface Attachment { id: number; cardId: number; name: string; path: string; size: number; createdAt: number }
export interface Activity { id: number; boardId: number; cardId: number | null; memberId: number | null; action: string; createdAt: number }
export interface Member { id: number; name: string; email: string; color: string; avatar: string; bio: string; community: boolean }
export type Role = "owner" | "admin" | "member" | "viewer";
export interface WorkspaceMember { member: Member; role: Role }
export interface Comment {
  id: number; cardId: number; memberId: number | null; body: string; createdAt: number; updatedAt: number;
  parentId: number | null; reactions: { emoji: string; memberIds: number[] }[];
}
export type FieldKind = "text" | "number" | "date" | "select" | "checkbox";
export interface CustomField { id: number; boardId: number; name: string; kind: FieldKind; options: string[]; position: number }
export interface FieldValue { cardId: number; fieldId: number; value: string }
export interface TimeEntry { id: number; cardId: number; memberId: number | null; startedAt: number; endedAt: number | null; note: string }
export interface Milestone { id: number; boardId: number; name: string; dueDate: string | null; completed: boolean }
export interface CardRef { id: number; title: string; completed: boolean; boardId: number; boardName: string; listName: string }
export interface BoardData {
  board: Board; lists: List[]; cards: Card[]; labels: Label[]; members: WorkspaceMember[];
  fields: CustomField[]; fieldValues: FieldValue[]; milestones: Milestone[];
}
export interface CardDetail {
  card: Card; listName: string; checklist: ChecklistItem[]; attachments: Attachment[]; activity: Activity[];
  comments: Comment[]; timeEntries: TimeEntry[]; blockedBy: CardRef[]; blocking: CardRef[]; links: CardRef[];
}
export interface TaskRow { card: Card; boardName: string; listName: string; workspaceId: number }
export interface SearchResult { kind: "board" | "list" | "card"; id: number; title: string; subtitle: string; boardId: number; workspaceId: number }
export interface Template { id: number; name: string; description: string; builtin: boolean; listNames: string[]; cardCount: number }
export interface CardPatch {
  title?: string; description?: string; priority?: number; dueDate?: string; startDate?: string; completed?: boolean;
  estimate?: number; recurrence?: string; milestoneId?: number;
}
export interface SearchQuery {
  text?: string; workspaceId?: number | null; boardId?: number | null; priorities?: number[]; memberIds?: number[];
  labelNames?: string[]; due?: string; status?: string; includeArchived?: boolean; sort?: string;
}
export interface SavedSearch { id: number; name: string; query: string; createdAt: number }
export interface Notification {
  id: number; kind: string; title: string; body: string; boardId: number | null; cardId: number | null;
  memberId: number | null; read: boolean; createdAt: number;
}
export interface ImportResult { webhooksDisabled: number; automationsDisabled: number; digestDisabled: boolean; notice: string | null }
export interface RunningTimer { cardId: number; boardId: number; title: string; startedAt: number }

// Automation rule shapes (mirrors src-tauri/src/automation.rs)
export type Trigger =
  | { type: "card_created"; listId?: number | null }
  | { type: "card_moved"; listId?: number | null }
  | { type: "card_completed" }
  | { type: "label_added"; labelId?: number | null }
  | { type: "member_assigned"; memberId?: number | null }
  | { type: "comment_added" }
  | { type: "due_changed" }
  | { type: "manual" };
export type Condition =
  | { type: "in_list"; listId: number }
  | { type: "has_label"; labelId: number }
  | { type: "lacks_label"; labelId: number }
  | { type: "priority_at_least"; value: number }
  | { type: "title_contains"; value: string }
  | { type: "has_member"; memberId: number }
  | { type: "unassigned" }
  | { type: "has_due_date" }
  | { type: "no_due_date" }
  | { type: "overdue" }
  | { type: "is_complete"; value: boolean }
  | { type: "due_within_days"; days: number }
  | { type: "checklist_done" }
  | { type: "description_contains"; value: string };
export type Action =
  | { type: "move_to_list"; listId: number }
  | { type: "set_priority"; value: number }
  | { type: "add_label"; labelId: number }
  | { type: "remove_label"; labelId: number }
  | { type: "set_complete"; value: boolean }
  | { type: "assign_member"; memberId: number }
  | { type: "unassign_member"; memberId: number }
  | { type: "set_due_in_days"; days: number }
  | { type: "clear_due" }
  | { type: "set_milestone"; milestoneId: number }
  | { type: "archive" }
  | { type: "restore" }
  | { type: "add_comment"; text: string }
  | { type: "add_checklist_item"; text: string }
  | { type: "notify"; text: string }
  | { type: "set_cover"; cover: string }
  | { type: "move_to_top" }
  | { type: "move_to_bottom" }
  | { type: "copy_to_list"; listId: number }
  | { type: "set_start_in_days"; days: number }
  | { type: "remind_in_hours"; hours: number }
  | { type: "clear_assignees" }
  | { type: "clear_labels" }
  | { type: "create_card"; listId: number; title: string }
  | { type: "post_webhook"; url: string; text: string };
export interface Rule { trigger: Trigger; conditions: Condition[]; actions: Action[] }
export interface Automation { id: number; boardId: number; name: string; enabled: boolean; rule: Rule; runCount: number; lastRunAt: number | null }
export interface AutomationRun {
  id: number; automationId: number; automationName: string; cardId: number | null; cardTitle: string | null;
  status: string; message: string; createdAt: number;
}

export interface Bucket { id: number; name: string; color: string; open: number; done: number; overdue: number; estimate: number }
export interface Analytics {
  totals: {
    total: number; completed: number; overdue: number; dueToday: number; dueWeek: number; unscheduled: number;
    blocked: number; estimateMinutes: number; loggedMinutes: number; avgCycleHours: number;
  };
  byPriority: Bucket[]; byList: Bucket[]; byMember: Bucket[]; byLabel: Bucket[]; byBoard: Bucket[];
  daily: { date: string; created: number; completed: number }[];
}
export interface BackupInfo { name: string; size: number; createdAt: number; auto: boolean }
export type WebhookFormat = "json" | "discord" | "slack";
export interface Webhook { id: number; name: string; url: string; events: string; format: WebhookFormat; enabled: boolean; lastStatus: string; createdAt: number }
export interface WebhookDelivery { id: number; event: string; ok: boolean; status: string; durationMs: number; payload: string; createdAt: number }
export interface DeliveryResult { ok: boolean; status: string; durationMs: number }
export interface ApiStatus { running: boolean; port: number; token: string }

const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);

export type CommunityRole = "owner" | "admin" | "member" | "viewer";
export interface CommunitySummary { id: number; name: string; connected: boolean; revoked: boolean; role: CommunityRole | null; lastError: string | null; boardIds: number[]; sharedWorkspaceIds: number[]; pendingRequests?: number; pending?: boolean }

export interface CommunityStatus {
  communities: CommunitySummary[];
  active: number;
  readOnlyBoardIds: number[];
  pending: boolean;
  /** Join requests waiting for your approval (admins). */
  pendingRequests?: number;
  connected: boolean;
  revoked: boolean;
  url: string | null;
  communityName: string | null;
  userName: string | null;
  userUid: string | null;
  role: CommunityRole | null;
  lastSync: number | null;
  lastError: string | null;
  linkedBoardIds: number[];
  renamed: boolean;
  nameTaken: string | null;
  peer: boolean;
  /** The server id, for communities joined with a tallystone:// link. */
  peerId?: string | null;
  host: { running: boolean; port: number | null; lanUrl: string | null; publicUrl: string | null; publicId: string | null };
}
export interface RemoteBoard { uid: string; name: string; cards: number; createdBy: string | null; localBoardId: number | null }
export interface CommunityMember { uid: string; name: string; color: string; avatar: string; bio: string; role: CommunityRole; createdAt: number; lastSeen: number }
export interface CommunityTeam { uid: string; name: string; color: string; members: string[]; boards: number }
export type AccessRole = "editor" | "viewer";
export interface CommunityBan { id: number; name: string; bannedBy: string | null; createdAt: number; enforced: boolean }
export interface CommunityInvite { id: number; role: CommunityRole; usesLeft: number; expiresAt: number | null; createdBy: string | null; createdAt: number }

export const api = {
  listWorkspaces: () => call<Workspace[]>("list_workspaces"),
  createWorkspace: (name: string) => call<Workspace>("create_workspace", { name }),
  renameWorkspace: (id: number, name: string) => call<void>("rename_workspace", { id, name }),
  updateWorkspace: (id: number, name: string, description: string, color: string) => call<void>("update_workspace", { id, name, description, color }),
  toggleStarWorkspace: (id: number) => call<void>("toggle_star_workspace", { id }),
  deleteWorkspace: (id: number) => call<void>("delete_workspace", { id }),

  listBoards: () => call<Board[]>("list_boards"),
  createBoard: (workspaceId: number, name: string, templateId?: number | null) =>
    call<number>("create_board", { workspaceId, name, templateId: templateId ?? null }),
  updateBoard: (id: number, name: string, description: string) => call<void>("update_board", { id, name, description }),
  setBoardWallpaper: (boardId: number, image: string) => call<string>("set_board_wallpaper", { boardId, image }),
  getBlob: (hash: string) => call<string>("get_blob", { hash }),
  updateBoardDisplay: (boardId: number, labelStyle: string, cardAging: boolean, swimlanes: string) =>
    call<void>("update_board_display", { boardId, labelStyle, cardAging, swimlanes }),
  setCardCover: (cardId: number, cover: string) => call<void>("set_card_cover", { cardId, cover }),
  setCardTemplate: (cardId: number, isTemplate: boolean) => call<void>("set_card_template", { cardId, isTemplate }),
  createFromTemplate: (templateId: number, listId: number, top: boolean) => call<number>("create_from_template", { templateId, listId, top }),
  attachmentImage: (id: number) => call<string>("attachment_image", { id }),
  communityPresence: (boardId: number | null, cardId: number | null, typing: boolean, away = false) =>
    call<void>("community_presence", { boardId, cardId, typing, away }),
  communityActivity: () => call<CommunityActivity[]>("community_activity"),
  getDigest: () => call<DigestConfig>("get_digest"),
  saveDigest: (config: DigestConfig) => call<void>("save_digest", { config }),
  sendDigestNow: (url: string, frequency: string, workspaceId: number) => call<string>("send_digest_now", { url, frequency, workspaceId }),
  previewDigest: (frequency: string, workspaceId: number) => call<string>("preview_digest", { frequency, workspaceId }),
  replyComment: (cardId: number, parentId: number, body: string) => call<number>("reply_comment", { cardId, parentId, body }),
  toggleReaction: (commentId: number, emoji: string) => call<void>("toggle_reaction", { commentId, emoji }),
  setCardReminder: (cardId: number, remindAt: number | null, repeat: string) => call<void>("set_card_reminder", { cardId, remindAt, repeat }),
  snoozeCard: (cardId: number, until: number | null, notificationId?: number) => call<void>("snooze_card", { cardId, until, notificationId: notificationId ?? null }),
  exportIcs: (boardId: number | null, path: string) => call<void>("export_ics", { boardId, path }),
  setQuickAddShortcut: (shortcut: string) => call<void>("set_quick_add_shortcut", { shortcut }),
  getQuickAddShortcut: () => call<string>("get_quick_add_shortcut"),
  listGoals: (workspaceId: number) => call<Goal[]>("list_goals", { workspaceId }),
  saveGoal: (id: number | null, workspaceId: number, title: string, description: string, dueDate: string | null, color: string) =>
    call<number>("save_goal", { id, workspaceId, title, description, dueDate, color }),
  deleteGoal: (id: number) => call<void>("delete_goal", { id }),
  saveKeyResult: (id: number | null, goalId: number, title: string, kind: string, startValue: number, target: number, current: number, unit: string) =>
    call<number>("save_key_result", { id, goalId, title, kind, startValue, target, current, unit }),
  setKeyResultValue: (id: number, current: number) => call<void>("set_key_result_value", { id, current }),
  deleteKeyResult: (id: number) => call<void>("delete_key_result", { id }),
  toggleKeyResultCard: (keyResultId: number, cardId: number) => call<void>("toggle_key_result_card", { keyResultId, cardId }),
  updateBoardLayout: (id: number, background: string, defaultView: string, listWidth: number) =>
    call<void>("update_board_layout", { id, background, defaultView, listWidth }),
  toggleStarBoard: (id: number) => call<void>("toggle_star_board", { id }),
  archiveBoard: (id: number, archived: boolean) => call<void>("archive_board", { id, archived }),
  duplicateBoard: (id: number, name: string, includeCards: boolean) => call<number>("duplicate_board", { id, name, includeCards }),
  deleteBoard: (id: number) => call<void>("delete_board", { id }),
  getBoardData: (id: number) => call<BoardData>("get_board_data", { id }),
  listBoardActivity: (boardId: number, limit = 100) => call<Activity[]>("list_board_activity", { boardId, limit }),

  search: (query: string) => call<SearchResult[]>("search", { query }),
  advancedSearch: (query: SearchQuery) => call<TaskRow[]>("advanced_search", { query }),
  listSavedSearches: () => call<SavedSearch[]>("list_saved_searches"),
  saveSearch: (name: string, query: string) => call<number>("save_search", { name, query }),
  deleteSavedSearch: (id: number) => call<void>("delete_saved_search", { id }),

  listTemplates: () => call<Template[]>("list_templates"),
  saveBoardAsTemplate: (boardId: number, name: string, description: string, includeCards: boolean) =>
    call<void>("save_board_as_template", { boardId, name, description, includeCards }),
  deleteTemplate: (id: number) => call<void>("delete_template", { id }),

  getSettings: () => call<Record<string, string>>("get_settings"),
  setSetting: (key: string, value: string) => call<void>("set_setting", { key, value }),

  createList: (boardId: number, name: string) => call<number>("create_list", { boardId, name }),
  renameList: (id: number, name: string) => call<void>("rename_list", { id, name }),
  updateList: (id: number, wipLimit: number, color: string, isDone: boolean) => call<void>("update_list", { id, wipLimit, color, isDone }),
  moveList: (id: number, index: number) => call<void>("move_list", { id, index }),
  archiveList: (id: number, archived: boolean) => call<void>("archive_list", { id, archived }),
  listArchivedLists: (boardId: number) => call<List[]>("list_archived_lists", { boardId }),
  sortList: (id: number, by: string) => call<void>("sort_list", { id, by }),
  moveAllCards: (from: number, to: number) => call<void>("move_all_cards", { from, to }),
  deleteList: (id: number) => call<void>("delete_list", { id }),

  createCard: (listId: number, title: string, top = false, patch?: CardPatch) => call<Card>("create_card", { listId, title, top, patch: patch ?? null }),
  updateCard: (id: number, patch: CardPatch) => call<Card>("update_card", { id, patch }),
  /** Undo "mark complete": also removes the next occurrence a recurring card scheduled. */
  uncompleteCard: (id: number) => call<Card>("uncomplete_card", { id }),
  boardOfList: (listId: number) => call<number | null>("board_of_list", { listId }),
  moveCard: (id: number, listId: number, index: number) => call<void>("move_card", { id, listId, index }),
  duplicateCard: (id: number) => call<number>("duplicate_card", { id }),
  archiveCard: (id: number, archived: boolean) => call<void>("archive_card", { id, archived }),
  listArchivedCards: (boardId: number) => call<Card[]>("list_archived_cards", { boardId }),
  deleteCard: (id: number) => call<void>("delete_card", { id }),
  getCard: (id: number) => call<Card>("get_card", { id }),
  getCardDetail: (id: number) => call<CardDetail>("get_card_detail", { id }),

  createLabel: (boardId: number, name: string, color: string) => call<Label>("create_label", { boardId, name, color }),
  updateLabel: (id: number, name: string, color: string) => call<void>("update_label", { id, name, color }),
  deleteLabel: (id: number) => call<void>("delete_label", { id }),
  toggleCardLabel: (cardId: number, labelId: number) => call<void>("toggle_card_label", { cardId, labelId }),

  addChecklistItem: (cardId: number, text: string, parentId?: number | null) => call<number>("add_checklist_item", { cardId, text, parentId: parentId ?? null }),
  updateChecklistItem: (id: number, text?: string, done?: boolean) => call<void>("update_checklist_item", { id, text: text ?? null, done: done ?? null }),
  deleteChecklistItem: (id: number) => call<void>("delete_checklist_item", { id }),
  convertChecklistItem: (id: number) => call<number>("convert_checklist_item", { id }),

  addAttachment: (cardId: number, source: string) => call<void>("add_attachment", { cardId, source }),
  openAttachment: (id: number) => call<void>("open_attachment", { id }),
  deleteAttachment: (id: number) => call<void>("delete_attachment", { id }),

  addComment: (cardId: number, body: string) => call<number>("add_comment", { cardId, body }),
  updateComment: (id: number, body: string) => call<void>("update_comment", { id, body }),
  deleteComment: (id: number) => call<void>("delete_comment", { id }),
  toggleCardMember: (cardId: number, memberId: number) => call<void>("toggle_card_member", { cardId, memberId }),
  addDependency: (cardId: number, dependsOnId: number) => call<void>("add_dependency", { cardId, dependsOnId }),
  removeDependency: (cardId: number, dependsOnId: number) => call<void>("remove_dependency", { cardId, dependsOnId }),
  addCardLink: (a: number, b: number) => call<void>("add_card_link", { a, b }),
  removeCardLink: (a: number, b: number) => call<void>("remove_card_link", { a, b }),
  findCards: (query: string, exclude: number) => call<CardRef[]>("find_cards", { query, exclude }),
  saveCustomField: (boardId: number, id: number | null, name: string, kind: FieldKind, options: string[]) =>
    call<number>("save_custom_field", { boardId, id, name, kind, options }),
  deleteCustomField: (id: number) => call<void>("delete_custom_field", { id }),
  setFieldValue: (cardId: number, fieldId: number, value: string) => call<void>("set_field_value", { cardId, fieldId, value }),
  startTimer: (cardId: number) => call<void>("start_timer", { cardId }),
  stopTimer: () => call<void>("stop_timer"),
  runningTimer: () => call<RunningTimer | null>("running_timer"),
  addTimeEntry: (cardId: number, minutes: number, note = "") => call<void>("add_time_entry", { cardId, minutes, note }),
  deleteTimeEntry: (id: number) => call<void>("delete_time_entry", { id }),
  saveMilestone: (boardId: number, id: number | null, name: string, dueDate: string | null, completed: boolean) =>
    call<number>("save_milestone", { boardId, id, name, dueDate, completed }),
  deleteMilestone: (id: number) => call<void>("delete_milestone", { id }),

  listMembers: () => call<Member[]>("list_members"),
  saveMember: (id: number | null, name: string, email: string, color: string) => call<number>("save_member", { id, name, email, color }),
  deleteMember: (id: number) => call<void>("delete_member", { id }),
  listWorkspaceMembers: (workspaceId: number) => call<WorkspaceMember[]>("list_workspace_members", { workspaceId }),
  setWorkspaceRole: (workspaceId: number, memberId: number, role: Role | "none") => call<void>("set_workspace_role", { workspaceId, memberId, role }),

  listNotifications: (limit = 100) => call<Notification[]>("list_notifications", { limit }),
  markNotificationsRead: (ids?: number[]) => call<void>("mark_notifications_read", { ids: ids ?? null }),
  clearNotifications: () => call<void>("clear_notifications"),
  checkReminders: () => call<Notification[]>("check_reminders"),

  myTasks: (includeDone = false) => call<TaskRow[]>("my_tasks", { includeDone }),
  upcomingTasks: (days: number) => call<TaskRow[]>("upcoming_tasks", { days }),
  listPlan: (date: string) => call<TaskRow[]>("list_plan", { date }),
  planAdd: (date: string, cardId: number) => call<void>("plan_add", { date, cardId }),
  planRemove: (date: string, cardId: number) => call<void>("plan_remove", { date, cardId }),
  planReorder: (date: string, cardIds: number[]) => call<void>("plan_reorder", { date, cardIds }),
  planCarryOver: (from: string, date: string) => call<number>("plan_carry_over", { from, date }),

  listAutomations: (boardId: number) => call<Automation[]>("list_automations", { boardId }),
  saveAutomation: (boardId: number, id: number | null, name: string, rule: Rule) => call<number>("save_automation", { boardId, id, name, rule }),
  toggleAutomation: (id: number, enabled: boolean) => call<void>("toggle_automation", { id, enabled }),
  deleteAutomation: (id: number) => call<void>("delete_automation", { id }),
  runAutomation: (id: number) => call<number>("run_automation", { id }),
  listAutomationRuns: (boardId: number, limit = 100) => call<AutomationRun[]>("list_automation_runs", { boardId, limit }),
  bulkUpdateCards: (ids: number[], action: Action) => call<void>("bulk_update_cards", { ids, action }),
  bulkDeleteCards: (ids: number[]) => call<void>("bulk_delete_cards", { ids }),

  getAnalytics: (workspaceId: number | null, boardId: number | null, days = 14) => call<Analytics>("get_analytics", { workspaceId, boardId, days }),

  createBackup: () => call<string>("create_backup"),
  listBackups: () => call<BackupInfo[]>("list_backups"),
  restoreBackup: (name: string) => call<void>("restore_backup", { name }),
  deleteBackup: (name: string) => call<void>("delete_backup", { name }),
  openDataFolder: () => call<void>("open_data_folder"),
  exportAll: (path: string) => call<void>("export_all", { path }),
  /** Replaces all data. Webhooks, automations and the digest from the file arrive switched off; `notice` says so. */
  importAll: (path: string) => call<ImportResult>("import_all", { path }),
  exportBoard: (boardId: number, path: string) => call<void>("export_board", { boardId, path }),
  importBoard: (workspaceId: number, path: string) => call<number>("import_board", { workspaceId, path }),
  exportBoardCsv: (boardId: number, path: string) => call<void>("export_board_csv", { boardId, path }),

  listWebhooks: () => call<Webhook[]>("list_webhooks"),
  saveWebhook: (w: { id: number | null; name: string; url: string; events: string; format: WebhookFormat; enabled: boolean }) => call<number>("save_webhook", w),
  listWebhookDeliveries: (webhookId: number) => call<WebhookDelivery[]>("list_webhook_deliveries", { webhookId }),
  previewWebhook: (format: WebhookFormat, event: string) => call<string>("preview_webhook", { format, event }),
  deleteWebhook: (id: number) => call<void>("delete_webhook", { id }),
  testWebhook: (id: number) => call<DeliveryResult>("test_webhook", { id }),
  apiStatus: () => call<ApiStatus>("api_status"),
  setApiEnabled: (enabled: boolean, port?: number) => call<ApiStatus>("set_api_enabled", { enabled, port: port ?? null }),
  regenerateApiToken: () => call<ApiStatus>("regenerate_api_token"),

  // Community sync
  communityStatus: () => call<CommunityStatus>("community_status"),
  communityConnect: (link: string, name: string) => call<CommunityStatus>("community_connect", { link, name }),
  communityDisconnect: (leave: boolean) => call<void>("community_disconnect", { leave }),
  communityShareBoard: (boardId: number, community?: number) => call<void>("community_share_board", { boardId, community: community ?? null }),
  communityShareWorkspace: (workspaceId: number, community?: number) => call<void>("community_share_workspace", { workspaceId, community: community ?? null }),
  communityUnshareWorkspace: (workspaceId: number, unlink: boolean) => call<void>("community_unshare_workspace", { workspaceId, unlink }),
  communityServerDownload: (what: "backup" | "export", path: string, name?: string) => call<void>("community_server_download", { what, name: name ?? null, path }),
  communityExtra: <T = any>(method: "GET" | "POST" | "PATCH" | "DELETE", path: string, body?: unknown) =>
    call<T>("community_extra", { method, path, body: body ?? null }),
  communityMobileLink: () => call<string>("community_mobile_link"),
  discordRegister: (appId: string, botToken: string) => call<void>("discord_register", { appId, botToken }),
  getCrashReports: () => call<boolean>("get_crash_reports"),
  setCrashReports: (on: boolean) => call<void>("set_crash_reports", { on }),
  cardCode: (cardId: number) => call<string | null>("card_code", { cardId }),
  boardListUids: (boardUid: string) => call<{ uid: string; name: string }[]>("board_list_uids", { boardUid }),
  communitySelect: (id: number) => call<CommunityStatus>("community_select", { id }),
  communityAdd: () => call<CommunityStatus>("community_add"),
  communityUnlinkBoard: (boardId: number, removeForEveryone: boolean) => call<void>("community_unlink_board", { boardId, removeForEveryone }),
  communityRemoteBoards: () => call<RemoteBoard[]>("community_remote_boards"),
  communityJoinBoard: (uid: string, name: string, workspaceId: number) => call<number>("community_join_board", { uid, name, workspaceId }),
  communitySyncNow: () => call<void>("community_sync_now"),
  communityMembers: () => call<CommunityMember[]>("community_members"),
  communitySetRole: (uid: string, role: CommunityRole) => call<void>("community_set_role", { uid, role }),
  communityRemoveMember: (uid: string) => call<void>("community_remove_member", { uid }),
  communityRename: (name: string) => call<void>("community_rename", { name }),
  communityCreateInvite: (role: CommunityRole, uses: number, hours: number) => call<{ code: string; link: string }>("community_create_invite", { role, uses, hours }),
  communityInvites: () => call<CommunityInvite[]>("community_invites"),
  communityRevokeInvite: (id: number) => call<void>("community_revoke_invite", { id }),
  communityHostStart: (port: number, name: string) => call<CommunityStatus>("community_host_start", { port, name }),
  communityHostStop: () => call<void>("community_host_stop"),
  communitySetPublicUrl: (url: string) => call<void>("community_set_public_url", { url }),
  communitySetName: (name: string) => call<void>("community_set_name", { name }),
  communityBanMember: (uid: string) => call<void>("community_ban_member", { uid }),
  communityBoardAccess: (boardId: number) =>
    call<{ access: "everyone" | "restricted"; members: { uid: string; role: AccessRole }[]; teams?: { uid: string; role: AccessRole }[]; createdBy: string | null; canManage: boolean }>("community_board_access", { boardId }),
  /** `teams` undefined leaves the board's teams as they are (older servers have none). */
  communitySetBoardAccess: (boardId: number, access: string, members: { uid: string; role: string }[], teams?: { uid: string; role: string }[]) =>
    call<void>("community_set_board_access", { boardId, access, members, teams: teams ?? null }),
  /** A board that belongs to the community (owners and admins); returns the local board id. */
  communityCreateBoard: (name: string, access: "everyone" | "restricted", teams: { uid: string; role: string }[], members: { uid: string; role: string }[] = []) =>
    call<number>("community_create_board", { name, access, teams, members }),
  communityModlog: () => call<{ id: number; actor: string; action: string; target: string; details: string; at: number }[]>("community_modlog"),
  communitySettings: () => call<{ requireApproval: boolean }>("community_settings"),
  communitySetApproval: (require: boolean) => call<{ requireApproval: boolean }>("community_set_approval", { require }),
  communityPending: () => call<CommunityMember[]>("community_pending"),
  communityReviewJoin: (uid: string, approve: boolean) => call<void>("community_review_join", { uid, approve }),
  communityBans: () => call<CommunityBan[]>("community_bans"),
  communityUnban: (id: number) => call<void>("community_unban", { id }),
  communityHostReachable: () => call<boolean>("community_host_reachable"),
  saveProfile: (name: string, color: string, avatar: string, bio: string) => call<void>("save_profile", { name, color, avatar, bio }),

  // Dev builds only
  seedDemoData: () => call<number>("seed_demo_data"),
  clearDemoData: () => call<void>("clear_demo_data"),
};
