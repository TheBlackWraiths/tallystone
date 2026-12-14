import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { useStore, type Settings } from "../../lib/store";
import { cn } from "../../lib/utils";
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
          <h1 className="text-[22px] font-semibold tracking-tight">{title}</h1>
          <p className="mt-0.5 text-[13px] text-muted">{description}</p>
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
            {title && <h2 className="text-[13.5px] font-semibold">{title}</h2>}
            {description && <p className="mt-0.5 text-xs leading-5 text-muted">{description}</p>}
          </div>
          {actions}
        </div>
      )}
      <div className={cn(padded ? "p-5 pt-3" : "px-5 pb-1")}>{children}</div>
    </section>
  );
}

export function Row({ title, desc, children, stack }: { title: string; desc?: ReactNode; children: ReactNode; stack?: boolean }) {
  return (
    <div className={cn("flex gap-6 border-b border-line py-3.5 last:border-0", stack ? "flex-col gap-3" : "items-center")}>
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium">{title}</div>
        {desc && <div className="mt-0.5 text-xs leading-5 text-muted">{desc}</div>}
      </div>
      {children}
    </div>
  );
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
