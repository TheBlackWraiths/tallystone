// App-styled replacements for the browser's own pickers, tooltips and text
// field menu, which can't be styled with CSS.
import { CalendarDays, ChevronLeft, ChevronRight, Clipboard, Copy, Scissors, TextCursorInput, X } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useStore } from "../../lib/store";
import { cn, dateStr, parseDate, todayStr } from "../../lib/utils";
import { useContextMenu } from "./index";

// ---------- Floating panel (portal, flips to stay on screen) ----------

export function Floating({
  anchor,
  open,
  onClose,
  children,
  className,
  align = "left",
}: {
  anchor: React.RefObject<HTMLElement | null>;
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  className?: string;
  align?: "left" | "right";
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number; up: boolean } | null>(null);
  useLayoutEffect(() => {
    if (!open) return setPos(null);
    const place = () => {
      const a = anchor.current?.getBoundingClientRect();
      const el = ref.current;
      if (!a || !el) return;
      const w = el.offsetWidth;
      const h = el.offsetHeight;
      const up = a.bottom + 6 + h > window.innerHeight - 8 && a.top - 6 - h > 8;
      let left = align === "right" ? a.right - w : a.left;
      left = Math.max(8, Math.min(left, window.innerWidth - w - 8));
      setPos({ left, top: up ? a.top - 6 - h : a.bottom + 6, up });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [open, anchor, align]);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!ref.current?.contains(t) && !anchor.current?.contains(t)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    // Scrolling the page underneath would leave the panel behind.
    const scroll = (e: Event) => !ref.current?.contains(e.target as Node) && onClose();
    document.addEventListener("mousedown", down);
    window.addEventListener("keydown", key, true);
    window.addEventListener("scroll", scroll, true);
    return () => {
      document.removeEventListener("mousedown", down);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("scroll", scroll, true);
    };
  }, [open, onClose, anchor]);
  if (!open) return null;
  return createPortal(
    <div
      ref={ref}
      style={{ left: pos?.left ?? -9999, top: pos?.top ?? -9999 }}
      className={cn(
        "fixed z-[60] rounded-xl border border-line-strong bg-panel p-2 text-fg shadow-xl shadow-black/25",
        pos && (pos.up ? "anim-fade" : "anim-drop"),
        className,
      )}
      onMouseDown={(e) => e.stopPropagation()}
    >
      {children}
    </div>,
    document.body,
  );
}

// ---------- Calendar ----------

const pad = (n: number) => String(n).padStart(2, "0");
const dayNames = (weekStart: number) => {
  const base = new Date(2024, 0, 7); // a Sunday
  return Array.from({ length: 7 }, (_, i) => {
    const d = new Date(base);
    d.setDate(7 + ((i + weekStart) % 7));
    return d.toLocaleDateString(undefined, { weekday: "narrow" });
  });
};

export function Calendar({ value, onPick }: { value: string; onPick: (v: string) => void }) {
  const weekStart = useStore((s) => s.settings.weekStart);
  const today = todayStr();
  const initial = value ? parseDate(value) : new Date();
  const [month, setMonth] = useState(new Date(initial.getFullYear(), initial.getMonth(), 1));
  const [focus, setFocus] = useState(value || today);
  const grid = useMemo(() => {
    const first = new Date(month);
    const offset = (first.getDay() - weekStart + 7) % 7;
    const start = new Date(first);
    start.setDate(1 - offset);
    return Array.from({ length: 42 }, (_, i) => {
      const d = new Date(start);
      d.setDate(start.getDate() + i);
      return d;
    });
  }, [month, weekStart]);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => ref.current?.focus(), []);
  const move = (days: number) => {
    const d = parseDate(focus);
    d.setDate(d.getDate() + days);
    setFocus(dateStr(d));
    if (d.getMonth() !== month.getMonth() || d.getFullYear() !== month.getFullYear()) setMonth(new Date(d.getFullYear(), d.getMonth(), 1));
  };
  const shift = (n: number) => setMonth(new Date(month.getFullYear(), month.getMonth() + n, 1));
  return (
    <div
      ref={ref}
      tabIndex={0}
      style={{ outline: "none" }}
      className="w-64"
      onKeyDown={(e) => {
        const k: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };
        if (k[e.key]) {
          e.preventDefault();
          move(k[e.key]);
        } else if (e.key === "Enter") {
          e.preventDefault();
          onPick(focus);
        } else if (e.key === "PageUp" || e.key === "PageDown") {
          e.preventDefault();
          shift(e.key === "PageUp" ? -1 : 1);
        }
      }}
    >
      <div className="mb-1.5 flex items-center gap-1 px-0.5">
        <span className="flex-1 pl-1 text-[13px] font-semibold">{month.toLocaleDateString(undefined, { month: "long", year: "numeric" })}</span>
        <button type="button" aria-label="Previous month" onClick={() => shift(-1)} className="press flex h-7 w-7 items-center justify-center rounded-md text-muted hover:bg-hover hover:text-fg">
          <ChevronLeft size={15} />
        </button>
        <button type="button" aria-label="Next month" onClick={() => shift(1)} className="press flex h-7 w-7 items-center justify-center rounded-md text-muted hover:bg-hover hover:text-fg">
          <ChevronRight size={15} />
        </button>
      </div>
      <div className="grid grid-cols-7 gap-0.5 text-center">
        {dayNames(weekStart).map((d, i) => (
          <div key={i} className="pb-1 text-[11px] font-medium text-subtle">{d}</div>
        ))}
        {grid.map((d) => {
          const s = dateStr(d);
          const out = d.getMonth() !== month.getMonth();
          return (
            <button
              type="button"
              key={s}
              onClick={() => onPick(s)}
              className={cn(
                "relative flex h-8 items-center justify-center rounded-md text-[12.5px] tabular-nums transition-colors",
                s === value ? "bg-primary font-semibold text-primary-fg" : out ? "text-subtle/60 hover:bg-hover" : "hover:bg-hover",
                s === focus && s !== value && "ring-1 ring-line-strong",
              )}
            >
              {d.getDate()}
              {s === today && <span className={cn("absolute bottom-1 h-1 w-1 rounded-full", s === value ? "bg-primary-fg" : "bg-fg")} />}
            </button>
          );
        })}
      </div>
    </div>
  );
}

const quickDates = (): [string, string][] => {
  const t = new Date();
  const nextWeek = new Date(t);
  nextWeek.setDate(t.getDate() + ((8 - t.getDay()) % 7 || 7));
  return [
    ["Today", todayStr()],
    ["Tomorrow", todayStr(1)],
    ["Next week", dateStr(nextWeek)],
  ];
};

export const formatDateLabel = (v: string, withTime = false) => {
  if (!v) return "";
  const [d, t] = v.split("T");
  const date = parseDate(d);
  const sameYear = date.getFullYear() === new Date().getFullYear();
  const label = date.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric", ...(sameYear ? {} : { year: "numeric" }) });
  if (!withTime || !t) return label;
  const [h, m] = t.split(":").map(Number);
  return `${label}, ${new Date(2000, 0, 1, h, m).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`;
};

/**
 * Date field with an app-styled calendar. `value` is "YYYY-MM-DD" (or
 * "YYYY-MM-DDTHH:MM" with `time`), "" when empty; `onChange` gets the same.
 */
export function DateInput({
  value,
  onChange,
  time,
  placeholder = "Pick a date",
  className,
  bare,
  disabled,
  clearable = true,
  icon = !bare,
  "aria-label": ariaLabel,
}: {
  value: string | null | undefined;
  onChange: (v: string) => void;
  time?: boolean;
  placeholder?: string;
  className?: string;
  /** No border or background: sits inside another styled box or a table cell. */
  bare?: boolean;
  disabled?: boolean;
  clearable?: boolean;
  icon?: boolean;
  "aria-label"?: string;
}) {
  const v = value ?? "";
  const [open, setOpen] = useState(false);
  const btn = useRef<HTMLButtonElement>(null);
  const [day, clock] = v.split("T");
  const [t, setT] = useState(clock || "09:00");
  useEffect(() => setT(clock || "09:00"), [clock]);
  const pick = (d: string) => {
    onChange(time ? `${d}T${t}` : d);
    if (!time) setOpen(false);
  };
  return (
    <>
      <button
        ref={btn}
        type="button"
        disabled={disabled}
        aria-label={ariaLabel}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        onKeyDown={(e) => {
          if (clearable && v && (e.key === "Delete" || e.key === "Backspace")) {
            e.preventDefault();
            onChange("");
          }
        }}
        className={cn(
          "group/di inline-flex min-w-0 items-center gap-2 text-left text-[13px] outline-none disabled:opacity-50",
          bare ? "rounded px-1 hover:bg-hover" : "h-8 rounded-lg border border-line-strong bg-app px-2.5 hover:border-subtle focus-visible:border-subtle",
          open && !bare && "border-subtle",
          className,
        )}
      >
        {icon && <CalendarDays size={14} className="shrink-0 text-muted" />}
        <span className={cn("min-w-0 flex-1 truncate", !v && "text-subtle")}>{v ? formatDateLabel(v, time) : placeholder}</span>
        {clearable && v && !disabled && (
          <span
            role="button"
            aria-label="Clear date"
            onClick={(e) => {
              e.stopPropagation();
              onChange("");
              setOpen(false);
            }}
            className="hidden shrink-0 rounded p-0.5 text-subtle hover:bg-hover hover:text-fg group-hover/di:block"
          >
            <X size={12} />
          </span>
        )}
      </button>
      <Floating anchor={btn} open={open} onClose={() => setOpen(false)}>
        <Calendar value={day ?? ""} onPick={pick} />
        <div className="mt-2 flex items-center gap-1 border-t border-line pt-2">
          {time ? (
            <>
              <TimeInput value={t} onChange={(nt) => { setT(nt); if (day) onChange(`${day}T${nt}`); }} />
              <span className="flex-1" />
              <button type="button" onClick={() => setOpen(false)} className="h-7 rounded-md bg-primary px-3 text-[12px] font-medium text-primary-fg">Done</button>
            </>
          ) : (
            <>
              {quickDates().map(([l, d]) => (
                <button key={l} type="button" onClick={() => pick(d)} className="h-7 rounded-md px-2 text-[12px] text-muted hover:bg-hover hover:text-fg">{l}</button>
              ))}
              <span className="flex-1" />
              {clearable && v && (
                <button type="button" onClick={() => { onChange(""); setOpen(false); }} className="h-7 rounded-md px-2 text-[12px] text-muted hover:bg-hover hover:text-fg">Clear</button>
              )}
            </>
          )}
        </div>
      </Floating>
    </>
  );
}

/** "HH:MM" time with hour and minute steppers (type or use the arrow keys). */
export function TimeInput({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [h, m] = (value || "09:00").split(":").map(Number);
  const set = (nh: number, nm: number) => onChange(`${pad((nh + 24) % 24)}:${pad((nm + 60) % 60)}`);
  const part = (n: number, which: "h" | "m") => (
    <input
      aria-label={which === "h" ? "Hour" : "Minute"}
      value={pad(n)}
      inputMode="numeric"
      onChange={(e) => {
        const x = Number(e.target.value.replace(/\D/g, "").slice(-2));
        if (which === "h" && x < 24) set(x, m);
        if (which === "m" && x < 60) set(h, x);
      }}
      onKeyDown={(e) => {
        const d = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : 0;
        if (!d) return;
        e.preventDefault();
        if (which === "h") set(h + d, m);
        else set(h, m + d * 5);
      }}
      onFocus={(e) => e.target.select()}
      className="w-6 bg-transparent text-center tabular-nums outline-none"
    />
  );
  return (
    <div className="flex h-7 items-center rounded-md border border-line-strong bg-app px-1.5 text-[12.5px] focus-within:border-subtle">
      {part(h, "h")}
      <span className="text-subtle">:</span>
      {part(m, "m")}
    </div>
  );
}

// ---------- Color picker ----------

const hexToHsv = (hex: string): [number, number, number] => {
  const m = /^#?([\da-f]{6})$/i.exec(hex.trim());
  const n = m ? parseInt(m[1], 16) : 0x888888;
  const r = ((n >> 16) & 255) / 255, g = ((n >> 8) & 255) / 255, b = (n & 255) / 255;
  const max = Math.max(r, g, b), d = max - Math.min(r, g, b);
  let h = 0;
  if (d) h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [(h * 60 + 360) % 360, max ? d / max : 0, max];
};
const hsvToHex = (h: number, s: number, v: number) => {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return Math.round((v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255).toString(16).padStart(2, "0");
  };
  return `#${f(5)}${f(3)}${f(1)}`;
};

function useDrag(onMove: (x: number, y: number) => void) {
  return (e: React.PointerEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    const at = (ev: { clientX: number; clientY: number }) => {
      const r = el.getBoundingClientRect();
      onMove(Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)), Math.max(0, Math.min(1, (ev.clientY - r.top) / r.height)));
    };
    el.setPointerCapture(e.pointerId);
    at(e);
    const move = (ev: PointerEvent) => at(ev);
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };
}

/** Saturation/brightness square, hue slider and a hex field. */
export function ColorPicker({ value, onChange, presets }: { value: string; onChange: (hex: string) => void; presets?: string[] }) {
  const [hsv, setHsv] = useState(() => hexToHsv(value));
  const [text, setText] = useState(value);
  useEffect(() => {
    if (hsvToHex(...hsv).toLowerCase() !== value.toLowerCase()) setHsv(hexToHsv(value));
    setText(value);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);
  const emit = (n: [number, number, number]) => {
    setHsv(n);
    onChange(hsvToHex(...n));
  };
  const sv = useDrag((x, y) => emit([hsv[0], x, 1 - y]));
  const hue = useDrag((x) => emit([x * 359.9, hsv[1], hsv[2]]));
  const keyNudge = (e: React.KeyboardEvent, dx: number, dy: number, which: "sv" | "h") => {
    e.preventDefault();
    if (which === "h") emit([Math.max(0, Math.min(359.9, hsv[0] + dx * 4)), hsv[1], hsv[2]]);
    else emit([hsv[0], Math.max(0, Math.min(1, hsv[1] + dx * 0.02)), Math.max(0, Math.min(1, hsv[2] - dy * 0.02))]);
  };
  const arrows = (which: "sv" | "h") => (e: React.KeyboardEvent) => {
    const m: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    if (m[e.key]) keyNudge(e, ...m[e.key], which);
  };
  return (
    <div className="w-56 space-y-2.5">
      <div
        role="slider"
        tabIndex={0}
        aria-label="Saturation and brightness"
        aria-valuetext={hsvToHex(...hsv)}
        onPointerDown={sv}
        onKeyDown={arrows("sv")}
        className="relative h-36 cursor-crosshair touch-none rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-subtle"
        style={{ background: `linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, hsl(${hsv[0]} 100% 50%))` }}
      >
        <span
          className="pointer-events-none absolute h-3.5 w-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow-[0_0_0_1px_rgb(0_0_0/0.35)]"
          style={{ left: `${hsv[1] * 100}%`, top: `${(1 - hsv[2]) * 100}%`, background: hsvToHex(...hsv) }}
        />
      </div>
      <div
        role="slider"
        tabIndex={0}
        aria-label="Hue"
        aria-valuemin={0}
        aria-valuemax={360}
        aria-valuenow={Math.round(hsv[0])}
        onPointerDown={hue}
        onKeyDown={arrows("h")}
        className="relative h-3 touch-none rounded-full outline-none focus-visible:ring-2 focus-visible:ring-subtle"
        style={{ background: "linear-gradient(to right, #f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00)" }}
      >
        <span
          className="pointer-events-none absolute top-1/2 h-4 w-4 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow-[0_0_0_1px_rgb(0_0_0/0.35)]"
          style={{ left: `${(hsv[0] / 360) * 100}%`, background: `hsl(${hsv[0]} 100% 50%)` }}
        />
      </div>
      <div className="flex items-center gap-2">
        <span className="h-7 w-7 shrink-0 rounded-md border border-line-strong" style={{ background: value }} />
        <input
          value={text}
          spellCheck={false}
          aria-label="Hex color"
          onChange={(e) => {
            setText(e.target.value);
            const t = e.target.value.trim();
            const hex = t.startsWith("#") ? t : `#${t}`;
            if (/^#[\da-f]{6}$/i.test(hex)) onChange(hex.toLowerCase());
          }}
          className="h-7 min-w-0 flex-1 rounded-md border border-line-strong bg-app px-2 font-mono text-[12px] uppercase outline-none focus:border-subtle"
        />
      </div>
      {presets && (
        <div className="flex flex-wrap gap-1.5">
          {presets.map((p) => (
            <button
              key={p}
              type="button"
              aria-label={p}
              onClick={() => onChange(p)}
              className={cn("press h-5 w-5 rounded-full border border-black/20", p.toLowerCase() === value.toLowerCase() && "ring-2 ring-fg ring-offset-2 ring-offset-panel")}
              style={{ background: p }}
            />
          ))}
        </div>
      )}
    </div>
  );
}

// ---------- Tooltips for every title="…" ----------

/**
 * Shows an app-styled tooltip for any element with a `title`, instead of the
 * browser's. The title is moved aside while hovering so both don't show.
 */
export function TooltipHost() {
  const [tip, setTip] = useState<{ text: string; x: number; y: number; below: boolean } | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: 0, top: 0 });
  useEffect(() => {
    let el: HTMLElement | null = null;
    let timer = 0;
    let warm = 0; // after one tooltip, the next shows faster
    const restore = () => {
      window.clearTimeout(timer);
      if (el?.dataset.tip !== undefined) {
        if (!el.hasAttribute("title")) el.setAttribute("title", el.dataset.tip);
        delete el.dataset.tip;
      }
      el = null;
      setTip(null);
    };
    const over = (e: PointerEvent) => {
      if (e.pointerType === "touch") return;
      const t = (e.target as HTMLElement).closest?.("[title]") as HTMLElement | null;
      if (t === el) return;
      restore();
      if (!t) return;
      const text = t.getAttribute("title") ?? "";
      if (!text.trim()) return;
      el = t;
      t.dataset.tip = text;
      t.removeAttribute("title");
      timer = window.setTimeout(() => {
        if (el !== t || !t.isConnected) return;
        const r = t.getBoundingClientRect();
        warm = Date.now();
        const below = r.bottom + 44 < window.innerHeight;
        setTip({ text, x: r.left + r.width / 2, y: below ? r.bottom : r.top, below });
      }, Date.now() - warm < 800 ? 80 : 450);
    };
    const out = (e: PointerEvent) => {
      if (el && !el.contains(e.relatedTarget as Node)) restore();
    };
    document.addEventListener("pointerover", over, true);
    document.addEventListener("pointerout", out, true);
    window.addEventListener("pointerdown", restore, true);
    window.addEventListener("keydown", restore, true);
    window.addEventListener("scroll", restore, true);
    window.addEventListener("blur", restore);
    return () => {
      restore();
      document.removeEventListener("pointerover", over, true);
      document.removeEventListener("pointerout", out, true);
      window.removeEventListener("pointerdown", restore, true);
      window.removeEventListener("keydown", restore, true);
      window.removeEventListener("scroll", restore, true);
      window.removeEventListener("blur", restore);
    };
  }, []);
  useLayoutEffect(() => {
    if (!tip || !ref.current) return;
    const w = ref.current.offsetWidth;
    const h = ref.current.offsetHeight;
    setPos({
      left: Math.max(6, Math.min(tip.x - w / 2, window.innerWidth - w - 6)),
      top: tip.below ? tip.y + 6 : tip.y - h - 6,
    });
  }, [tip]);
  if (!tip) return null;
  return createPortal(
    <div ref={ref} role="tooltip" className="app-tooltip" style={pos}>
      {tip.text}
    </div>,
    document.body,
  );
}

// ---------- Right-click menu for text fields ----------

const editable = (t: EventTarget | null): HTMLInputElement | HTMLTextAreaElement | HTMLElement | null => {
  const el = t as HTMLElement | null;
  if (!el?.closest) return null;
  const f = el.closest("input, textarea, [contenteditable=''], [contenteditable='true']") as HTMLElement | null;
  if (!f) return null;
  if (f instanceof HTMLInputElement && !["text", "search", "url", "email", "tel", "password", "number", ""].includes(f.type)) return null;
  return f;
};

/**
 * Replaces the browser's own right-click menu: text fields get an app-styled
 * Cut / Copy / Paste / Select all menu, and elsewhere nothing shows unless a
 * component opened its own menu.
 */
export function useNativeMenuReplacement() {
  const open = useContextMenu((s) => s.open);
  useEffect(() => {
    const onMenu = (e: MouseEvent) => {
      if (e.defaultPrevented) return;
      const f = editable(e.target);
      if (!f) {
        e.preventDefault();
        return;
      }
      const field = f as HTMLInputElement;
      const isInput = f instanceof HTMLInputElement || f instanceof HTMLTextAreaElement;
      const selected = isInput ? (field.selectionEnd ?? 0) > (field.selectionStart ?? 0) : !!window.getSelection()?.toString();
      const readOnly = isInput ? field.readOnly || field.disabled : false;
      const run = (cmd: "cut" | "copy" | "selectAll") => {
        f.focus();
        document.execCommand(cmd);
      };
      const items = [
        ...(!readOnly && selected ? [{ label: "Cut", icon: Scissors, hint: "Ctrl X", onClick: () => run("cut") }] : []),
        ...(selected ? [{ label: "Copy", icon: Copy, hint: "Ctrl C", onClick: () => run("copy") }] : []),
        ...(!readOnly
          ? [
              {
                label: "Paste",
                icon: Clipboard,
                hint: "Ctrl V",
                onClick: async () => {
                  f.focus();
                  const text = await navigator.clipboard.readText().catch(() => "");
                  if (text) document.execCommand("insertText", false, text);
                },
              },
            ]
          : []),
        { label: "Select all", icon: TextCursorInput, hint: "Ctrl A", onClick: () => run("selectAll") },
      ];
      open(e as unknown as React.MouseEvent, items);
    };
    window.addEventListener("contextmenu", onMenu);
    return () => window.removeEventListener("contextmenu", onMenu);
  }, [open]);
}
