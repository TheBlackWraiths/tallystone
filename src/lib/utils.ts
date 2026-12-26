import type { Card } from "./api";
import { locale } from "./i18n";

export const cn = (...c: (string | number | false | null | undefined)[]) => c.filter((x) => typeof x === "string" && x).join(" ");

export const PRIORITIES = ["None", "Low", "Medium", "High", "Urgent"] as const;

export const LABEL_COLORS: Record<string, { chip: string; dot: string }> = {
  slate: { chip: "bg-neutral-400/15 text-neutral-300 light:text-neutral-700", dot: "bg-neutral-400" },
  red: { chip: "bg-red-400/15 text-red-300 light:text-red-700", dot: "bg-red-400/80" },
  amber: { chip: "bg-amber-400/15 text-amber-200 light:text-amber-800", dot: "bg-amber-400/80" },
  emerald: { chip: "bg-emerald-400/15 text-emerald-300 light:text-emerald-800", dot: "bg-emerald-400/80" },
  sky: { chip: "bg-sky-400/15 text-sky-300 light:text-sky-800", dot: "bg-sky-400/80" },
  violet: { chip: "bg-violet-400/15 text-violet-300 light:text-violet-800", dot: "bg-violet-400/80" },
  rose: { chip: "bg-rose-400/15 text-rose-300 light:text-rose-800", dot: "bg-rose-400/80" },
  teal: { chip: "bg-teal-400/15 text-teal-300 light:text-teal-800", dot: "bg-teal-400/80" },
};
export const labelColor = (c: string) => LABEL_COLORS[c] ?? LABEL_COLORS.slate;

const pad = (n: number) => String(n).padStart(2, "0");
export const todayStr = (offsetDays = 0) => {
  const d = new Date();
  d.setDate(d.getDate() + offsetDays);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
};

export type DueState = "overdue" | "today" | "soon" | "later" | "done" | null;
export function dueState(card: Pick<Card, "dueDate" | "completed">): DueState {
  if (!card.dueDate) return null;
  if (card.completed) return "done";
  const today = todayStr();
  if (card.dueDate < today) return "overdue";
  if (card.dueDate === today) return "today";
  if (card.dueDate <= todayStr(3)) return "soon";
  return "later";
}

export const DUE_STYLES: Record<Exclude<DueState, null>, string> = {
  overdue: "bg-rose-400/15 text-rose-300 light:text-rose-700",
  today: "bg-amber-400/15 text-amber-200 light:text-amber-800",
  soon: "bg-amber-400/10 text-amber-200/90 light:text-amber-800",
  later: "text-muted",
  done: "bg-emerald-400/15 text-emerald-300 light:text-emerald-800",
};

export function formatDue(date: string) {
  const [y, m, d] = date.split("-").map(Number);
  const dt = new Date(y, m - 1, d);
  const sameYear = y === new Date().getFullYear();
  return dt.toLocaleDateString(locale(), { month: "short", day: "numeric", ...(sameYear ? {} : { year: "numeric" }) });
}

export function timeAgo(ms: number) {
  const s = Math.floor((Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ago`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h ago`;
  const d = Math.floor(h / 24);
  if (d < 7) return `${d}d ago`;
  return new Date(ms).toLocaleDateString(locale(), { month: "short", day: "numeric", year: "numeric" });
}

export function formatSize(b: number) {
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
  return `${(b / 1024 / 1024).toFixed(1)} MB`;
}

/** Common snooze / remind-me times, as [label, epoch ms]. */
export function snoozeTimes(now = new Date()): [string, number][] {
  const at = (days: number, hour: number) => {
    const d = new Date(now);
    d.setDate(d.getDate() + days);
    d.setHours(hour, 0, 0, 0);
    return d.getTime();
  };
  const toMonday = ((8 - now.getDay()) % 7) || 7;
  const evening = at(0, 18);
  return [
    ["In 1 hour", now.getTime() + 3_600_000],
    ...(evening - now.getTime() > 2 * 3_600_000 ? ([["This evening", evening]] as [string, number][]) : []),
    ["Tomorrow morning", at(1, 9)],
    ["Next week", at(toMonday, 9)],
  ];
}

export const formatWhen = (ms: number) =>
  new Date(ms).toLocaleString(locale(), { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

export const errMsg = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong");

export const isTyping = (e: KeyboardEvent) => {
  const t = e.target as HTMLElement | null;
  return !!t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable);
};

/** Solid swatches for avatars, list status dots and board backgrounds. */
export const SWATCH: Record<string, string> = {
  slate: "bg-neutral-500",
  red: "bg-red-500",
  amber: "bg-amber-500",
  emerald: "bg-emerald-500",
  sky: "bg-sky-500",
  violet: "bg-violet-500",
  rose: "bg-rose-500",
  teal: "bg-teal-500",
};
export const SWATCH_NAMES = Object.keys(SWATCH);
export const swatch = (c: string) => SWATCH[c] ?? SWATCH.slate;
/** The swatches as hex, for places that also take any custom color. */
export const SWATCH_HEX: Record<string, string> = {
  slate: "#737373",
  red: "#fb2c36",
  amber: "#fe9a00",
  emerald: "#00bc7d",
  sky: "#00a6f4",
  violet: "#8e51ff",
  rose: "#ff2056",
  teal: "#00bba7",
};
/** A swatch name or "#rrggbb" as hex; anything else is slate. */
export const colorHex = (c: string) => (/^#[\da-f]{6}$/i.test(c) ? c.toLowerCase() : (SWATCH_HEX[c] ?? SWATCH_HEX.slate));

/** Board backgrounds: subtle solid tints applied behind the canvas. */
export const BOARD_BACKGROUNDS: Record<string, string> = {
  "": "",
  slate: "#1b1f27",
  red: "#2a1717",
  amber: "#2a2213",
  emerald: "#13261e",
  sky: "#132331",
  violet: "#1f1a30",
  rose: "#2b1620",
  teal: "#12272a",
};
export const BOARD_BACKGROUNDS_LIGHT: Record<string, string> = {
  "": "",
  slate: "#eef0f4",
  red: "#fbeeee",
  amber: "#fbf4e6",
  emerald: "#ebf6f0",
  sky: "#eaf3fa",
  violet: "#f2effa",
  rose: "#fbeef3",
  teal: "#e9f6f6",
};

export const ACCENTS: Record<string, { dark: string; light: string }> = {
  neutral: { dark: "#e5e5e5", light: "#171717" },
  sky: { dark: "#38bdf8", light: "#0284c7" },
  violet: { dark: "#a78bfa", light: "#7c3aed" },
  emerald: { dark: "#34d399", light: "#059669" },
  amber: { dark: "#fbbf24", light: "#d97706" },
  rose: { dark: "#fb7185", light: "#e11d48" },
};

export const initials = (name: string) =>
  name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((p) => p[0]!.toUpperCase())
    .join("") || "?";

export function formatMinutes(m: number) {
  if (m <= 0) return "0m";
  const h = Math.floor(m / 60);
  const r = m % 60;
  return h ? (r ? `${h}h ${r}m` : `${h}h`) : `${r}m`;
}

/** Parse "1h 30m", "90m", "1.5h", "90" (minutes) into minutes. */
export function parseDuration(s: string): number | null {
  const t = s.trim().toLowerCase();
  if (!t) return 0;
  if (/^\d+(\.\d+)?$/.test(t)) return Math.round(Number(t));
  let total = 0;
  let matched = false;
  for (const m of t.matchAll(/(\d+(?:\.\d+)?)\s*(h|m)/g)) {
    matched = true;
    total += Number(m[1]) * (m[2] === "h" ? 60 : 1);
  }
  return matched ? Math.round(total) : null;
}

export const parseDate = (s: string) => {
  const [y, m, d] = s.split("-").map(Number);
  return new Date(y, m - 1, d);
};
export const dateStr = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
export const addDays = (s: string, n: number) => {
  const d = parseDate(s);
  d.setDate(d.getDate() + n);
  return dateStr(d);
};
export const daysBetween = (a: string, b: string) => Math.round((parseDate(b).getTime() - parseDate(a).getTime()) / 86400000);

export const RECURRENCES: [string, string][] = [
  ["", "Does not repeat"],
  ["daily", "Daily"],
  ["weekdays", "Every weekday"],
  ["weekly", "Weekly"],
  ["biweekly", "Every 2 weeks"],
  ["monthly", "Monthly"],
  ["yearly", "Yearly"],
];

export function formatClock(sec: number) {
  const s = Math.max(0, Math.round(sec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return h ? `${h}:${pad(m)}:${pad(r)}` : `${pad(m)}:${pad(r)}`;
}

/** True for plain http:// addresses outside this computer and the local network. */
export function isExposed(url: string): boolean {
  const host = /^\s*http:\/\/(\[[^\]]+\]|[^/:?#\s]+)/i.exec(url)?.[1]?.toLowerCase();
  if (!host) return false;
  if (host === "localhost" || /\.(localhost|local|lan|home|internal)$/.test(host)) return false;
  if (/^(127|10)\.|^192\.168\.|^169\.254\.|^172\.(1[6-9]|2\d|3[01])\./.test(host) && /^[\d.]+$/.test(host)) return false;
  if (host.startsWith("[")) return !/^\[(::1\]|f[cd]|fe80:)/.test(host);
  return host.includes("."); // single names only exist on a local network
}
