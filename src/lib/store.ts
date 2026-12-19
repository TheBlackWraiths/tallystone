import { useSyncExternalStore } from "react";
import { create } from "zustand";
import {
  api, type Board, type BoardData, type BoardViewKind, type Card, type CardPatch, type CommunityStatus, type Member, type Role,
  type Presence, type RunningTimer, type Workspace,
} from "./api";

/** Throttled "I'm typing" report for the card you have open (shared boards only). */
let lastTyping = 0;
export function reportTyping() {
  const s = useStore.getState();
  if (!s.board || s.openCardId === null || Date.now() - lastTyping < 2500) return;
  lastTyping = Date.now();
  api.communityPresence(s.board.board.id, s.openCardId, true).catch(() => {});
}

/** Others in the community currently on a board (or card). */
export function usePresence(boardId: number | null | undefined, cardId?: number | null): Presence[] {
  return useStore((s) => s.presence).filter((p) => p.boardId === boardId && (cardId === undefined || p.cardId === cardId));
}
import { dueState, errMsg, todayStr } from "./utils";
import { t, tf } from "./i18n";

export type View = "home" | "board" | "templates" | "settings" | "mytasks" | "planner" | "inbox" | "analytics" | "search" | "workspace" | "goals";
export type DueFilter = "any" | "overdue" | "today" | "week" | "none";
export type StatusFilter = "all" | "open" | "done";

export interface Filters {
  text: string;
  priorities: number[];
  labelIds: number[];
  memberIds: number[];
  due: DueFilter;
  status: StatusFilter;
}
export const EMPTY_FILTERS: Filters = { text: "", priorities: [], labelIds: [], memberIds: [], due: "any", status: "all" };
export const filtersActive = (f: Filters) =>
  !!f.text || f.priorities.length > 0 || f.labelIds.length > 0 || f.memberIds.length > 0 || f.due !== "any" || f.status !== "all";

export interface Settings {
  theme: "dark" | "light" | "system" | "custom";
  customTheme: CustomTheme;
  autoUpdate: boolean;
  accent: string;
  density: "comfortable" | "compact";
  confirmDelete: boolean;
  showBadges: boolean;
  newCardPosition: "bottom" | "top";
  desktopNotifications: boolean;
  notifyDue: boolean;
  notifyMentions: boolean;
  notifyAssigned: boolean;
  notifyAutomation: boolean;
  reminderDays: number;
  pomodoroWork: number;
  pomodoroBreak: number;
  captureListId: number;
  weekStart: number;
  reduceMotion: boolean;
  shortcuts: Record<string, string>;
}
/** Every color token a custom theme can change. */
export const THEME_TOKENS = [
  ["app", "Background", "The window behind everything"],
  ["panel", "Panels", "Sidebar, header and menus"],
  ["card", "Cards", "Cards, inputs and raised surfaces"],
  ["hover", "Hover", "Highlight under the pointer"],
  ["line", "Borders", "Dividers and outlines"],
  ["line-strong", "Strong borders", "Inputs and emphasized outlines"],
  ["fg", "Text", "Headings and main text"],
  ["muted", "Secondary text", "Descriptions and labels"],
  ["subtle", "Faint text", "Hints and placeholders"],
  ["accent", "Accent", "Selection, progress and highlights"],
] as const;
export type ThemeToken = (typeof THEME_TOKENS)[number][0];
export interface CustomTheme {
  base: "dark" | "light";
  colors: Record<ThemeToken, string>;
}
export const THEME_PRESETS: Record<string, CustomTheme> = {
  Graphite: { base: "dark", colors: { app: "#111111", panel: "#141414", card: "#1a1a1a", hover: "#202020", line: "#262626", "line-strong": "#303030", fg: "#f5f5f5", muted: "#a3a3a3", subtle: "#737373", accent: "#e5e5e5" } },
  Midnight: { base: "dark", colors: { app: "#0b0f19", panel: "#0f1422", card: "#151b2c", hover: "#1b2336", line: "#1f2840", "line-strong": "#2b3654", fg: "#eef2ff", muted: "#a5b0cf", subtle: "#6b7697", accent: "#818cf8" } },
  Forest: { base: "dark", colors: { app: "#0e1411", panel: "#111915", card: "#16201b", hover: "#1c2822", line: "#213029", "line-strong": "#2d4036", fg: "#ecf5ef", muted: "#a2b8aa", subtle: "#6a8173", accent: "#4ade80" } },
  Ember: { base: "dark", colors: { app: "#151010", panel: "#1a1313", card: "#211818", hover: "#2a1e1e", line: "#302222", "line-strong": "#3f2c2c", fg: "#fbefeb", muted: "#c4aaa3", subtle: "#8b726b", accent: "#fb923c" } },
  Paper: { base: "light", colors: { app: "#f6f4ef", panel: "#fbfaf7", card: "#ffffff", hover: "#efece4", line: "#e4e0d6", "line-strong": "#d3cec1", fg: "#22201b", muted: "#5d584d", subtle: "#9a9486", accent: "#b45309" } },
  Frost: { base: "light", colors: { app: "#f3f6fa", panel: "#f9fbfd", card: "#ffffff", hover: "#e9eef5", line: "#dde4ee", "line-strong": "#c8d2e0", fg: "#162033", muted: "#4f5d75", subtle: "#8d99ae", accent: "#2563eb" } },
};

export const DEFAULT_SETTINGS: Settings = {
  theme: "dark",
  customTheme: THEME_PRESETS.Midnight,
  autoUpdate: true,
  accent: "neutral",
  density: "comfortable",
  confirmDelete: true,
  showBadges: true,
  newCardPosition: "bottom",
  desktopNotifications: true,
  notifyDue: true,
  notifyMentions: true,
  notifyAssigned: true,
  notifyAutomation: true,
  reminderDays: 1,
  pomodoroWork: 25,
  pomodoroBreak: 5,
  captureListId: 0,
  weekStart: 1,
  reduceMotion: false,
  shortcuts: {},
};

function parseSettings(raw: Record<string, string>): Settings {
  const s: Settings = { ...DEFAULT_SETTINGS };
  for (const k of Object.keys(DEFAULT_SETTINGS) as (keyof Settings)[]) {
    const v = raw[k];
    if (v === undefined || v === "") continue;
    const def = DEFAULT_SETTINGS[k];
    try {
      const parsed = typeof def === "boolean" ? v === "true" : typeof def === "number" ? Number(v) : typeof def === "object" ? JSON.parse(v) : v;
      if (typeof def === "number" && Number.isNaN(parsed)) continue;
      (s as unknown as Record<string, unknown>)[k] = parsed;
    } catch {
      /* keep default */
    }
  }
  return s;
}

export interface Confirm {
  title: string;
  message: string;
  action: string;
  onConfirm: () => void | Promise<void>;
  /** Ask even when "Confirm before deleting" is off (for things that can't be undone at all). */
  always?: boolean;
}

export interface HistoryEntry {
  label: string;
  undo: () => Promise<unknown>;
  redo: () => Promise<unknown>;
}
/** Undo history, kept separately for each board (key 0 is everything outside a board). */
const histories = new Map<number, { undo: HistoryEntry[]; redo: HistoryEntry[] }>();
function history(boardId: number | null) {
  const key = boardId ?? 0;
  let h = histories.get(key);
  if (!h) histories.set(key, (h = { undo: [], redo: [] }));
  return h;
}
const historyKey = (s: { view: View; boardId: number | null }) => (s.view === "board" ? s.boardId : null);

/** What a card looked like, so bulk changes, sorting and reassignment can be undone. */
export interface CardSnap {
  id: number; listId: number; index: number; priority: number; dueDate: string | null; startDate: string | null;
  milestoneId: number | null; completed: boolean; archived: boolean; labelIds: number[]; memberIds: number[];
}

/** Snapshot cards on the open board (by id) before changing them. */
export function snapCards(ids: number[]): CardSnap[] {
  const board = useStore.getState().board;
  if (!board) return [];
  const want = new Set(ids);
  const order = new Map<number, number>();
  for (const l of board.lists) board.cards.filter((c) => c.listId === l.id).sort((a, b) => a.position - b.position).forEach((c, i) => order.set(c.id, i));
  return board.cards.filter((c) => want.has(c.id)).map((c) => ({
    id: c.id, listId: c.listId, index: order.get(c.id) ?? 0, priority: c.priority, dueDate: c.dueDate, startDate: c.startDate,
    milestoneId: c.milestoneId, completed: c.completed, archived: c.archived, labelIds: [...c.labelIds], memberIds: [...c.memberIds],
  }));
}

/** Put cards back the way a snapshot recorded them. Cards deleted since are skipped. */
export async function restoreCards(snaps: CardSnap[]) {
  const sorted = [...snaps].sort((a, b) => a.listId - b.listId || a.index - b.index);
  for (const s of sorted) {
    const cur = await api.getCard(s.id).catch(() => null);
    if (!cur) continue;
    if (cur.archived !== s.archived) await api.archiveCard(s.id, s.archived);
    await api.moveCard(s.id, s.listId, s.index);
    const patch: CardPatch = {};
    if (cur.priority !== s.priority) patch.priority = s.priority;
    if (cur.dueDate !== s.dueDate) patch.dueDate = s.dueDate ?? "";
    if (cur.startDate !== s.startDate) patch.startDate = s.startDate ?? "";
    if (cur.milestoneId !== s.milestoneId) patch.milestoneId = s.milestoneId ?? 0;
    if (Object.keys(patch).length) await api.updateCard(s.id, patch);
    // Moving can change completion (done lists), so compare again afterwards.
    const now = await api.getCard(s.id);
    if (now.completed && !s.completed) await api.uncompleteCard(s.id);
    else if (!now.completed && s.completed) await api.updateCard(s.id, { completed: true });
    for (const l of new Set([...now.labelIds, ...s.labelIds])) if (now.labelIds.includes(l) !== s.labelIds.includes(l)) await api.toggleCardLabel(s.id, l);
    for (const m of new Set([...now.memberIds, ...s.memberIds])) if (now.memberIds.includes(m) !== s.memberIds.includes(m)) await api.toggleCardMember(s.id, m);
  }
}

export interface Pomodoro {
  mode: "work" | "break";
  endsAt: number | null;
  remaining: number; // seconds when paused
  cardId: number | null;
  sessions: number;
}

interface State {
  ready: boolean;
  workspaces: Workspace[];
  boards: Board[];
  members: Member[];
  currentMemberId: number | null;
  workspaceId: number | null;
  boardId: number | null;
  view: View;
  boardView: BoardViewKind;
  board: BoardData | null;
  settings: Settings;
  sidebarCollapsed: boolean;
  openCardId: number | null;
  filters: Filters;
  searchOpen: boolean;
  shortcutsOpen: boolean;
  activityOpen: boolean;
  newBoardOpen: boolean;
  composeListId: number | null;
  presetTemplate: number | null;
  filterOpen: boolean;
  addListOpen: boolean;
  boardSettings: string | null;
  captureOpen: boolean;
  focusOpen: boolean;
  pomodoro: Pomodoro;
  timer: RunningTimer | null;
  unread: number;
  /** Other community members and what they're looking at. */
  presence: Presence[];
  selected: number[];
  pendingSearch: string | null;
  toast: string | null;
  confirm: Confirm | null;
  historyVersion: number;
  community: CommunityStatus | null;

  init: () => Promise<void>;
  refreshNav: () => Promise<void>;
  refreshMembers: () => Promise<void>;
  refreshUnread: () => Promise<void>;
  refreshTimer: () => Promise<void>;
  refreshCommunity: () => Promise<void>;
  selectWorkspace: (id: number) => void;
  openBoard: (id: number) => Promise<void>;
  openCard: (cardId: number, boardId: number) => Promise<void>;
  reloadBoard: () => Promise<void>;
  setView: (v: View) => void;
  setBoardView: (v: BoardViewKind) => void;
  setSetting: <K extends keyof Settings>(k: K, v: Settings[K]) => void;
  set: (p: Partial<State>) => void;
  setFilters: (p: Partial<Filters>) => void;
  notify: (msg: string) => void;
  run: <T>(fn: () => Promise<T>) => Promise<T | undefined>;
  /** Like run, but says whether it worked, so callers only report success when it did. */
  runOk: (fn: () => Promise<unknown>) => Promise<boolean>;
  /** Run a change on cards of the open board, and record it so it can be undone. */
  changeCards: (label: string, ids: number[], fn: () => Promise<unknown>) => Promise<boolean>;
  toggleCardLabel: (cardId: number, labelId: number) => Promise<boolean>;
  toggleCardMember: (cardId: number, memberId: number) => Promise<boolean>;
  ask: (c: Confirm) => void;
  record: (e: HistoryEntry) => void;
  undo: () => Promise<void>;
  redo: () => Promise<void>;
  editCard: (card: Card, patch: CardPatch, label?: string) => Promise<Card | undefined>;
  moveCardTo: (card: Card, listId: number, index: number) => Promise<void>;
  archiveCard: (card: Card) => Promise<void>;
  toggleSelected: (id: number, on?: boolean) => void;
}

let toastTimer: number | undefined;

export const useStore = create<State>((set, get) => ({
  ready: false,
  workspaces: [],
  boards: [],
  members: [],
  currentMemberId: null,
  workspaceId: null,
  boardId: null,
  view: "home",
  boardView: "kanban",
  board: null,
  settings: DEFAULT_SETTINGS,
  sidebarCollapsed: false,
  openCardId: null,
  filters: EMPTY_FILTERS,
  searchOpen: false,
  shortcutsOpen: false,
  activityOpen: false,
  newBoardOpen: false,
  composeListId: null,
  presetTemplate: null,
  filterOpen: false,
  addListOpen: false,
  boardSettings: null,
  captureOpen: false,
  focusOpen: false,
  pomodoro: { mode: "work", endsAt: null, remaining: 25 * 60, cardId: null, sessions: 0 },
  timer: null,
  unread: 0,
  presence: [],
  selected: [],
  pendingSearch: null,
  toast: null,
  confirm: null,
  historyVersion: 0,
  community: null,

  init: async () => {
    try {
      const raw = await api.getSettings();
      const settings = parseSettings(raw);
      set({
        settings,
        sidebarCollapsed: raw.sidebarCollapsed === "true",
        currentMemberId: Number(raw.currentMember) || null,
        pomodoro: { ...get().pomodoro, remaining: settings.pomodoroWork * 60 },
      });
      await Promise.all([get().refreshNav(), get().refreshMembers(), get().refreshUnread(), get().refreshTimer(), get().refreshCommunity()]);
      const { workspaces, boards } = get();
      const lastWs = Number(raw.lastWorkspace);
      const ws = workspaces.find((w) => w.id === lastWs) ?? workspaces[0];
      if (ws) set({ workspaceId: ws.id });
      const lastBoard = Number(raw.lastBoard);
      if (boards.some((b) => b.id === lastBoard && !b.archived)) await get().openBoard(lastBoard);
    } catch (e) {
      get().notify(errMsg(e));
    } finally {
      set({ ready: true });
    }
  },

  refreshCommunity: async () => {
    try {
      set({ community: await api.communityStatus() });
    } catch {
      /* status is best effort */
    }
  },

  refreshNav: async () => {
    const [workspaces, boards] = await Promise.all([api.listWorkspaces(), api.listBoards()]);
    const { workspaceId, boardId } = get();
    const patch: Partial<State> = { workspaces, boards };
    if (workspaceId !== null && !workspaces.some((w) => w.id === workspaceId)) {
      patch.workspaceId = workspaces[0]?.id ?? null;
    }
    if (boardId !== null && !boards.some((b) => b.id === boardId)) {
      patch.boardId = null;
      patch.board = null;
      if (get().view === "board") patch.view = "home";
    }
    set(patch);
  },

  refreshMembers: async () => {
    const [members, raw] = await Promise.all([api.listMembers(), api.getSettings()]);
    set({ members, currentMemberId: Number(raw.currentMember) || null });
  },

  refreshUnread: async () => {
    try {
      const n = await api.listNotifications(200);
      set({ unread: n.filter((x) => !x.read).length });
    } catch {
      /* ignore background refresh errors */
    }
  },

  refreshTimer: async () => {
    try {
      set({ timer: await api.runningTimer() });
    } catch {
      /* ignore */
    }
  },

  selectWorkspace: (id) => {
    set({ workspaceId: id, view: "home", boardId: null, board: null, openCardId: null, selected: [] });
    api.setSetting("lastWorkspace", String(id)).catch(() => {});
    api.setSetting("lastBoard", "").catch(() => {});
  },

  openBoard: async (id) => {
    try {
      const board = await api.getBoardData(id);
      const changed = get().boardId !== id || get().view !== "board";
      set({
        board,
        boardId: id,
        workspaceId: board.board.workspaceId,
        view: "board",
        ...(changed ? { filters: EMPTY_FILTERS, openCardId: null, selected: [], boardView: board.board.defaultView } : {}),
      });
      api.setSetting("lastBoard", String(id)).catch(() => {});
      api.setSetting("lastWorkspace", String(board.board.workspaceId)).catch(() => {});
    } catch (e) {
      get().notify(errMsg(e));
    }
  },

  openCard: async (cardId, boardId) => {
    try {
      // Show the card over its own board, so lists, labels and fields match the card.
      if (get().board?.board.id !== boardId || get().view !== "board") {
        await get().openBoard(boardId);
        if (get().board?.board.id !== boardId) return;
      }
      set({ openCardId: cardId });
    } catch (e) {
      get().notify(errMsg(e));
    }
  },

  reloadBoard: async () => {
    const id = get().boardId;
    if (id === null) return;
    try {
      const board = await api.getBoardData(id);
      // Drop selected cards that were archived, deleted or moved away.
      const sel = get().selected;
      const live = sel.filter((x) => board.cards.some((c) => c.id === x && !c.archived));
      set({ board, ...(live.length !== sel.length ? { selected: live } : {}) });
    } catch (e) {
      get().notify(errMsg(e));
    }
  },

  setView: (view) => set({ view, openCardId: null, selected: [] }),
  setBoardView: (boardView) => set({ boardView, selected: [] }),

  setSetting: (k, v) => {
    set({ settings: { ...get().settings, [k]: v } });
    api.setSetting(k, typeof v === "object" ? JSON.stringify(v) : String(v)).catch((e) => get().notify(errMsg(e)));
  },

  set: (p) => set(p),
  // A selection made before filtering could include cards you can no longer see.
  setFilters: (p) => set({ filters: { ...get().filters, ...p }, selected: [] }),

  notify: (msg) => {
    window.clearTimeout(toastTimer);
    set({ toast: msg });
    toastTimer = window.setTimeout(() => set({ toast: null }), 4000);
  },

  run: async (fn) => {
    try {
      return await fn();
    } catch (e) {
      get().notify(errMsg(e));
      return undefined;
    }
  },

  runOk: async (fn) => {
    try {
      await fn();
      return true;
    } catch (e) {
      get().notify(errMsg(e));
      return false;
    }
  },

  changeCards: async (label, ids, fn) => {
    const before = snapCards(ids);
    const ok = await get().runOk(fn);
    if (ok && before.length) get().record({ label, undo: () => restoreCards(before), redo: fn });
    await get().reloadBoard();
    return ok;
  },

  toggleCardLabel: async (cardId, labelId) => {
    const ok = await get().runOk(() => api.toggleCardLabel(cardId, labelId));
    if (ok) get().record({ label: t("Change labels"), undo: () => api.toggleCardLabel(cardId, labelId), redo: () => api.toggleCardLabel(cardId, labelId) });
    return ok;
  },

  toggleCardMember: async (cardId, memberId) => {
    const ok = await get().runOk(() => api.toggleCardMember(cardId, memberId));
    if (ok) get().record({ label: t("Change assignees"), undo: () => api.toggleCardMember(cardId, memberId), redo: () => api.toggleCardMember(cardId, memberId) });
    return ok;
  },

  ask: (c) => {
    if (get().settings.confirmDelete || c.always) set({ confirm: c });
    else Promise.resolve(c.onConfirm()).catch((e) => get().notify(errMsg(e)));
  },

  record: (e) => {
    const h = history(historyKey(get()));
    h.undo.push(e);
    if (h.undo.length > 100) h.undo.shift();
    h.redo.length = 0;
    set({ historyVersion: get().historyVersion + 1 });
  },

  undo: async () => {
    const h = history(historyKey(get()));
    const e = h.undo.pop();
    if (!e) return get().notify(t("Nothing to undo"));
    try {
      await e.undo();
      h.redo.push(e);
      get().notify(tf("Undid: {what}", { what: e.label }));
    } catch (err) {
      get().notify(errMsg(err));
    }
    set({ historyVersion: get().historyVersion + 1 });
    await get().reloadBoard();
  },

  redo: async () => {
    const h = history(historyKey(get()));
    const e = h.redo.pop();
    if (!e) return get().notify(t("Nothing to redo"));
    try {
      await e.redo();
      h.undo.push(e);
      get().notify(tf("Redid: {what}", { what: e.label }));
    } catch (err) {
      get().notify(errMsg(err));
    }
    set({ historyVersion: get().historyVersion + 1 });
    await get().reloadBoard();
  },

  editCard: async (card, patch, label) => {
    const inverse: CardPatch = {};
    const inv = inverse as Record<string, unknown>;
    const cur = card as unknown as Record<string, unknown>;
    for (const k of Object.keys(patch)) {
      const v = cur[k];
      inv[k] = k === "dueDate" || k === "startDate" ? (v ?? "") : k === "milestoneId" ? (v ?? 0) : v;
    }
    // Completing a recurring card schedules the next one: undo removes it again.
    const completing = patch.completed === true && !card.completed;
    if (completing) delete inv.completed;
    try {
      const updated = await api.updateCard(card.id, patch);
      get().record({
        label: label ?? t("Edit card"),
        undo: async () => {
          if (completing) await api.uncompleteCard(card.id);
          if (Object.keys(inverse).length) await api.updateCard(card.id, inverse);
        },
        redo: () => api.updateCard(card.id, patch),
      });
      await get().reloadBoard();
      return updated;
    } catch (e) {
      get().notify(errMsg(e));
      return undefined;
    }
  },

  moveCardTo: async (card, listId, index) => {
    const board = get().board;
    const from = card.listId;
    const fromIndex = board ? board.cards.filter((c) => c.listId === from).findIndex((c) => c.id === card.id) : 0;
    try {
      await api.moveCard(card.id, listId, index);
      get().record({
        label: t("Move card"),
        undo: () => api.moveCard(card.id, from, Math.max(0, fromIndex)),
        redo: () => api.moveCard(card.id, listId, index),
      });
    } catch (e) {
      get().notify(errMsg(e));
    }
    await get().reloadBoard();
  },

  archiveCard: async (card) => {
    try {
      await api.archiveCard(card.id, true);
      get().record({
        label: t("Archive card"),
        undo: () => api.archiveCard(card.id, false),
        redo: () => api.archiveCard(card.id, true),
      });
      get().notify(t("Card archived · Ctrl+Z to undo"));
    } catch (e) {
      get().notify(errMsg(e));
    }
    if (get().openCardId === card.id) set({ openCardId: null });
    await get().reloadBoard();
  },

  toggleSelected: (id, on) => {
    const sel = get().selected;
    const has = sel.includes(id);
    const want = on ?? !has;
    if (want && !has) set({ selected: [...sel, id] });
    if (!want && has) set({ selected: sel.filter((x) => x !== id) });
  },
}));

/** Role of the current profile in the given workspace's board data. */
export function currentRole(board: BoardData | null, memberId: number | null): Role | null {
  if (!board) return null;
  return board.members.find((m) => m.member.id === memberId)?.role ?? null;
}

/** Viewers are read-only; anyone not listed (legacy data) may edit. */
export function canEditBoard(s: Pick<State, "board" | "currentMemberId" | "community">): boolean {
  if (currentRole(s.board, s.currentMemberId) === "viewer") return false;
  // Community viewers can read shared boards but not change them.
  const c = s.community;
  // Read-only shared boards: you're a viewer in that community, or the board is view-only for you.
  return !(s.board && c?.readOnlyBoardIds?.includes(s.board.board.id));
}

export function useCanEdit(): boolean {
  return useStore(canEditBoard);
}

/** Whether a board is synced with the connected community. */
export function useIsShared(boardId: number | null | undefined): boolean {
  return useStore((s) => !!boardId && !!s.community?.connected && s.community.linkedBoardIds.includes(boardId));
}

export function matchesFilters(card: Card, f: Filters): boolean {
  if (f.text) {
    const q = f.text.toLowerCase();
    if (!card.title.toLowerCase().includes(q) && !card.description.toLowerCase().includes(q)) return false;
  }
  if (f.priorities.length && !f.priorities.includes(card.priority)) return false;
  if (f.labelIds.length && !f.labelIds.some((id) => card.labelIds.includes(id))) return false;
  if (f.memberIds.length && !f.memberIds.some((id) => (id === 0 ? card.memberIds.length === 0 : card.memberIds.includes(id)))) return false;
  if (f.status === "open" && card.completed) return false;
  if (f.status === "done" && !card.completed) return false;
  if (f.due !== "any") {
    const s = dueState(card);
    if (f.due === "none" && card.dueDate) return false;
    if (f.due === "overdue" && s !== "overdue") return false;
    if (f.due === "today" && card.dueDate !== todayStr()) return false;
    if (f.due === "week" && (!card.dueDate || card.dueDate > todayStr(7))) return false;
  }
  return true;
}

const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
const subscribeScheme = (cb: () => void) => {
  darkQuery.addEventListener("change", cb);
  return () => darkQuery.removeEventListener("change", cb);
};

/** Whether the app is showing a light theme (custom themes use their base; "system" follows Windows live). */
export function useIsLight(): boolean {
  const systemDark = useSyncExternalStore(subscribeScheme, () => darkQuery.matches);
  const theme = useStore((s) => s.settings.theme);
  const base = useStore((s) => s.settings.customTheme.base);
  return theme === "custom" ? base === "light" : theme === "light" || (theme === "system" && !systemDark);
}
