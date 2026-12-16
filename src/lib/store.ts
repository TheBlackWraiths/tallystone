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
}

interface HistoryEntry {
  label: string;
  undo: () => Promise<unknown>;
  redo: () => Promise<unknown>;
}
const undoStack: HistoryEntry[] = [];
const redoStack: HistoryEntry[] = [];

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
      if (get().board?.board.id !== boardId) {
        const board = await api.getBoardData(boardId);
        set({ board, boardId });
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
      set({ board: await api.getBoardData(id) });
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
  setFilters: (p) => set({ filters: { ...get().filters, ...p } }),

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

  ask: (c) => {
    if (get().settings.confirmDelete) set({ confirm: c });
    else Promise.resolve(c.onConfirm()).catch((e) => get().notify(errMsg(e)));
  },

  record: (e) => {
    undoStack.push(e);
    if (undoStack.length > 100) undoStack.shift();
    redoStack.length = 0;
    set({ historyVersion: get().historyVersion + 1 });
  },

  undo: async () => {
    const e = undoStack.pop();
    if (!e) return get().notify("Nothing to undo");
    try {
      await e.undo();
      redoStack.push(e);
      get().notify(`Undid: ${e.label}`);
    } catch (err) {
      get().notify(errMsg(err));
    }
    set({ historyVersion: get().historyVersion + 1 });
    await get().reloadBoard();
  },

  redo: async () => {
    const e = redoStack.pop();
    if (!e) return get().notify("Nothing to redo");
    try {
      await e.redo();
      undoStack.push(e);
      get().notify(`Redid: ${e.label}`);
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
    try {
      const updated = await api.updateCard(card.id, patch);
      get().record({
        label: label ?? "Edit card",
        undo: () => api.updateCard(card.id, inverse),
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
        label: "Move card",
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
        label: "Archive card",
        undo: () => api.archiveCard(card.id, false),
        redo: () => api.archiveCard(card.id, true),
      });
      get().notify("Card archived · Ctrl+Z to undo");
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
