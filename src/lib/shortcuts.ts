/** Customizable keyboard shortcuts. Combos are strings like "Ctrl+Shift+K" or "N". */
export interface ShortcutDef {
  id: string;
  label: string;
  combo: string;
  board?: boolean; // only active on a board
}

export const SHORTCUT_DEFS: ShortcutDef[] = [
  { id: "palette", label: "Command palette & search", combo: "Ctrl+K" },
  { id: "capture", label: "Quick capture", combo: "Ctrl+Shift+Space" },
  { id: "undo", label: "Undo", combo: "Ctrl+Z" },
  { id: "redo", label: "Redo", combo: "Ctrl+Shift+Z" },
  { id: "sidebar", label: "Toggle sidebar", combo: "Ctrl+B" },
  { id: "newBoard", label: "New board", combo: "Ctrl+Shift+N" },
  { id: "settings", label: "Settings", combo: "Ctrl+," },
  { id: "focus", label: "Focus mode & Pomodoro", combo: "Ctrl+Shift+F" },
  { id: "myTasks", label: "Go to My tasks", combo: "G T" },
  { id: "planner", label: "Go to Planner", combo: "G P" },
  { id: "inbox", label: "Go to Inbox", combo: "G I" },
  { id: "home", label: "Go to Boards", combo: "G B" },
  { id: "newCard", label: "New card in first list", combo: "N", board: true },
  { id: "newList", label: "Add a list", combo: "L", board: true },
  { id: "filter", label: "Open filters", combo: "F", board: true },
  { id: "activity", label: "Toggle activity panel", combo: "A", board: true },
  { id: "viewKanban", label: "Board view", combo: "1", board: true },
  { id: "viewTable", label: "Table view", combo: "2", board: true },
  { id: "viewList", label: "List view", combo: "3", board: true },
  { id: "viewCalendar", label: "Calendar view", combo: "4", board: true },
  { id: "viewTimeline", label: "Timeline view", combo: "5", board: true },
  { id: "viewDashboard", label: "Dashboard view", combo: "6", board: true },
  { id: "viewWorkload", label: "Workload view", combo: "7", board: true },
  { id: "help", label: "Show shortcuts", combo: "?" },
];

export function bindings(overrides: Record<string, string>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const d of SHORTCUT_DEFS) out[d.id] = overrides[d.id] ?? d.combo;
  return out;
}

const keyName = (e: KeyboardEvent) => {
  if (e.key === " ") return "Space";
  if (e.key.length === 1) return e.key.toUpperCase();
  return e.key;
};

/** Combo string for a key event, e.g. "Ctrl+Shift+K". Returns "" for bare modifier presses. */
export function comboFromEvent(e: KeyboardEvent): string {
  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return "";
  const parts: string[] = [];
  if (e.ctrlKey || e.metaKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  const k = keyName(e);
  // Shift is implied by symbols like "?" so only record it alongside modifiers or letters.
  if (e.shiftKey && (parts.length || /^[A-Z]$/.test(k) || k === "Space")) parts.push("Shift");
  parts.push(k);
  return parts.join("+");
}

/** Matches a single-step combo. Two-step sequences ("G T") are handled by the caller. */
export function matches(combo: string, e: KeyboardEvent): boolean {
  return comboFromEvent(e).toLowerCase() === combo.toLowerCase();
}
