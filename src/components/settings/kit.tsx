import { Loader2 } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { useStore, type Settings } from "../../lib/store";
import { cn } from "../../lib/utils";
import { t as tr, tNode } from "../../lib/i18n";
import { Input, Toggle } from "../ui";

/** A settings page: big header, then cards. */
export function Page({ icon: Icon, title, description, actions, children }: { icon: LucideIcon; title: string; description: string; actions?: ReactNode; children: ReactNode }) {
  return (
    <div className="mx-auto max-w-[760px] px-10 pb-20 pt-9">
      <header className="anim-rise mb-7 flex items-start gap-4">
        <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-line-strong bg-card">
          <Icon size={20} strokeWidth={1.75} />
        </div>
        <div className="min-w-0 flex-1">
          <h1 className="text-[22px] font-semibold tracking-tight">{tr(title)}</h1>
          <p className="mt-0.5 text-[13px] text-muted">{tr(description)}</p>
        </div>
        {actions}
      </header>
      <div className="stagger space-y-5">{children}</div>
    </div>
  );
}

/** A rounded group of related settings. */
export function Card({ title, description, children, className, actions, padded }: { title?: string; description?: ReactNode; children: ReactNode; className?: string; actions?: ReactNode; padded?: boolean }) {
  return (
    <section className={cn("rounded-2xl border border-line bg-panel", className)}>
      {(title || actions) && (
        <div className="flex items-start gap-4 px-5 pb-1 pt-4">
          <div className="min-w-0 flex-1">
            {title && <h2 className="text-[13.5px] font-semibold">{tr(title)}</h2>}
            {description && <p className="mt-0.5 text-xs leading-5 text-muted">{tNode(description)}</p>}
          </div>
          {actions}
        </div>
      )}
      <div className={cn(padded ? "p-5 pt-3" : "px-5 pb-1")}>{children}</div>
    </section>
  );
}

/** One setting: label and help on the left, the control on the right (or below with `stack`). */
export function Row({ title, desc, children, stack, icon: Icon }: { title: string; desc?: ReactNode; children?: ReactNode; stack?: boolean; icon?: LucideIcon }) {
  return (
    <div className={cn("flex gap-6 border-b border-line py-3.5 last:border-0", stack ? "flex-col gap-2.5" : "items-center")}>
      <div className="flex min-w-0 flex-1 gap-3">
        {Icon && <Icon size={16} strokeWidth={1.75} className="mt-0.5 shrink-0 text-muted" />}
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-medium">{title}</div>
          {desc && <div className="mt-0.5 text-xs leading-5 text-muted">{desc}</div>}
        </div>
      </div>
      {children && <div className={cn(stack ? "space-y-2" : "flex shrink-0 items-center gap-2", stack && Icon && "pl-7")}>{children}</div>}
    </div>
  );
}

/** Underlined tabs for splitting a long page into sections. */
export function Tabs<T extends string>({ tabs, value, onChange }: { tabs: { id: T; label: string; badge?: number }[]; value: T; onChange: (id: T) => void }) {
  return (
    <div role="tablist" className="flex gap-1 border-b border-line">
      {tabs.map((t) => (
        <button
          key={t.id}
          role="tab"
          aria-selected={value === t.id}
          onClick={() => onChange(t.id)}
          className={cn(
            "relative -mb-px flex h-9 items-center gap-1.5 border-b-2 px-3 text-[13px] transition-colors",
            value === t.id ? "border-accent font-medium text-fg" : "border-transparent text-muted hover:text-fg",
          )}
        >
          {t.label}
          {!!t.badge && <span className="rounded-full bg-accent px-1.5 text-[10.5px] font-semibold leading-4 text-accent-fg">{t.badge}</span>}
        </button>
      ))}
    </div>
  );
}

/** A row in a list of things (people, boards, invites): leading visual, text, trailing actions. */
export function Item({ lead, title, meta, children, tone }: { lead?: ReactNode; title: ReactNode; meta?: ReactNode; children?: ReactNode; tone?: "accent" }) {
  return (
    <div className={cn("anim-rise flex min-h-[44px] items-center gap-3 border-b border-line py-2 transition-colors last:border-0", tone === "accent" && "-mx-2 rounded-lg border-0 bg-accent/5 px-2")}>
      {lead}
      <div className="min-w-0 flex-1">
        <div className="truncate text-[13px]">{title}</div>
        {meta && <div className="truncate text-[11.5px] text-subtle">{meta}</div>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-1.5">{children}</div>}
    </div>
  );
}

/** Highlighted message inside a card or page. */
export function Notice({ tone = "info", icon: Icon, children, action }: { tone?: "info" | "warn" | "bad"; icon?: LucideIcon; children: ReactNode; action?: ReactNode }) {
  const c = { info: "border-accent/40 bg-accent/10", warn: "border-amber-500/40 bg-amber-500/10", bad: "border-rose-500/40 bg-rose-500/10" }[tone];
  return (
    <div className={cn("anim-drop flex items-center gap-2.5 rounded-xl border px-3.5 py-2.5 text-[12.5px] leading-5", c)}>
      {Icon && <Icon size={15} className={cn("shrink-0", Icon === Loader2 && "animate-spin")} />}
      <div className="min-w-0 flex-1">{children}</div>
      {action}
    </div>
  );
}

/** Placeholder text for an empty list. */
export function Empty({ children }: { children: ReactNode }) {
  return <p className="py-5 text-center text-[12.5px] text-subtle">{children}</p>;
}

/** Pill segmented control bound to a setting. */
export function Segmented<K extends keyof Settings>({ k, options }: { k: K; options: [Settings[K], string][] }) {
  const { settings, setSetting } = useStore();
  const idx = Math.max(0, options.findIndex(([v]) => v === settings[k]));
  return (
    <div className="relative flex rounded-lg border border-line-strong bg-app p-0.5">
      <span
        className="absolute bottom-0.5 top-0.5 rounded-md bg-card shadow-sm transition-all duration-300 ease-[var(--ease-out)]"
        style={{ left: `calc(${(idx * 100) / options.length}% + 2px)`, width: `calc(${100 / options.length}% - 4px)` }}
      />
      {options.map(([v, l]) => (
        <button
          key={String(v)}
          onClick={() => setSetting(k, v)}
          className={cn("relative h-7 flex-1 rounded-md px-3 text-xs transition-colors", settings[k] === v ? "text-fg" : "text-muted hover:text-fg")}
        >
          {l}
        </button>
      ))}
    </div>
  );
}

type BoolKey = { [P in keyof Settings]: Settings[P] extends boolean ? P : never }[keyof Settings];
export function BoolSetting({ k }: { k: BoolKey }) {
  const { settings, setSetting } = useStore();
  return <Toggle checked={settings[k] as boolean} onChange={(v) => setSetting(k, v as never)} />;
}

export function NumberSetting({ k, min, max, suffix }: { k: "reminderDays" | "pomodoroWork" | "pomodoroBreak"; min: number; max: number; suffix: string }) {
  const { settings, setSetting } = useStore();
  return (
    <label className="flex items-center gap-2 text-xs text-muted">
      <Input
        type="number"
        min={min}
        max={max}
        value={settings[k]}
        className="w-20"
        onChange={(e) => {
          const n = Math.round(Number(e.target.value));
          if (!Number.isNaN(n)) setSetting(k, Math.min(max, Math.max(min, n)));
        }}
      />
      {suffix}
    </label>
  );
}

/** Status dot with optional pulse. */
export function Dot({ tone, pulse }: { tone: "ok" | "warn" | "bad" | "idle"; pulse?: boolean }) {
  const c = { ok: "bg-emerald-500", warn: "bg-amber-500", bad: "bg-rose-500", idle: "bg-subtle" }[tone];
  return <span className={cn("inline-block h-2 w-2 shrink-0 rounded-full", c, pulse && "anim-pulse")} />;
}
