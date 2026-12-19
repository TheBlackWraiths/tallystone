import { AlertTriangle, CalendarClock, CheckCircle2, Clock, Layers, ListTodo, Lock, Timer } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Analytics, type Bucket } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, formatMinutes, labelColor, parseDate, PRIORITIES, swatch } from "../lib/utils";
import { MemberAvatar, Tabs } from "./ui";
import { t as tr, locale } from "../lib/i18n";

/** Analytics panel scoped to a board, a workspace, or everything (both null). */
export function AnalyticsPanel({ workspaceId, boardId }: { workspaceId: number | null; boardId: number | null }) {
  const run = useStore((s) => s.run);
  const version = useStore((s) => s.board);
  const [days, setDays] = useState<"14" | "30" | "90">("14");
  const [data, setData] = useState<Analytics | null>(null);
  useEffect(() => {
    run(() => api.getAnalytics(workspaceId, boardId, Number(days))).then((d) => d && setData(d));
  }, [workspaceId, boardId, days, version]);
  if (!data) return <div className="p-8 text-[13px] text-muted">Loading…</div>;
  const t = data.totals;
  const open = t.total - t.completed;
  const pct = t.total ? Math.round((t.completed / t.total) * 100) : 0;
  const tiles = [
    { icon: Layers, label: "Total cards", value: t.total },
    { icon: CheckCircle2, label: "Completed", value: `${t.completed} · ${pct}%` },
    { icon: AlertTriangle, label: "Overdue", value: t.overdue, warn: t.overdue > 0 },
    { icon: CalendarClock, label: "Due in 7 days", value: t.dueWeek },
    { icon: ListTodo, label: "Open, unscheduled", value: t.unscheduled },
    { icon: Lock, label: "Blocked", value: t.blocked },
    { icon: Clock, label: "Open estimate", value: formatMinutes(t.estimateMinutes) },
    { icon: Timer, label: "Time logged", value: formatMinutes(t.loggedMinutes) },
  ];
  const maxDaily = Math.max(1, ...data.daily.map((d) => Math.max(d.created, d.completed)));
  return (
    <div className="space-y-4">
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        {tiles.map((x) => (
          <div key={x.label} className="rounded-xl border border-line bg-panel px-4 py-3">
            <div className="flex items-center gap-1.5 text-xs text-muted">
              <x.icon size={13} />
              {x.label}
            </div>
            <div className={cn("mt-1 text-xl font-semibold tabular-nums", x.warn && "text-rose-300 light:text-rose-700")}>{x.value}</div>
          </div>
        ))}
      </div>

      <div className="rounded-xl border border-line bg-panel p-4">
        <div className="mb-1 flex items-center justify-between">
          <h3 className="text-[13px] font-semibold">Progress</h3>
          <span className="text-xs text-muted">
            {t.completed} of {t.total} done · avg. cycle {t.avgCycleHours >= 48 ? `${(t.avgCycleHours / 24).toFixed(1)} days` : `${t.avgCycleHours.toFixed(1)} h`}
          </span>
        </div>
        <div className="flex h-2.5 overflow-hidden rounded-full bg-hover">
          <div className="bg-accent" style={{ width: `${pct}%` }} />
          {t.overdue > 0 && <div className="bg-rose-400/70" style={{ width: `${(t.overdue / Math.max(1, t.total)) * 100}%` }} />}
        </div>
        <div className="mt-2 flex gap-4 text-[11px] text-muted">
          <Legend className="bg-accent" label={`Done ${t.completed}`} />
          <Legend className="bg-rose-400/70" label={`Overdue ${t.overdue}`} />
          <Legend className="bg-hover" label={`Other open ${Math.max(0, open - t.overdue)}`} />
        </div>
      </div>

      <div className="rounded-xl border border-line bg-panel p-4">
        <div className="mb-3 flex items-center justify-between">
          <h3 className="text-[13px] font-semibold">Created vs. completed</h3>
          <Tabs value={days} onChange={setDays} items={[{ id: "14", label: "14d" }, { id: "30", label: "30d" }, { id: "90", label: "90d" }]} />
        </div>
        <div className="flex h-36 items-end gap-[3px]">
          {data.daily.map((d) => (
            <div key={d.date} className="group relative flex h-full min-w-0 flex-1 items-end gap-px" title={`${d.date}: ${d.created} created, ${d.completed} completed`}>
              <div className="flex-1 rounded-t-sm bg-line-strong" style={{ height: `${(d.created / maxDaily) * 100}%` }} />
              <div className="flex-1 rounded-t-sm bg-accent" style={{ height: `${(d.completed / maxDaily) * 100}%` }} />
            </div>
          ))}
        </div>
        <div className="mt-1.5 flex justify-between text-[10.5px] text-subtle">
          <span>{parseDate(data.daily[0]?.date ?? "2000-01-01").toLocaleDateString(locale(), { month: "short", day: "numeric" })}</span>
          <span className="flex gap-3">
            <Legend className="bg-line-strong" label={tr("Created")} />
            <Legend className="bg-accent" label={tr("Completed")} />
          </span>
          <span>Today</span>
        </div>
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        {data.byList.length > 0 && <Bars title="By list" rows={data.byList} dot={(b) => (b.color ? swatch(b.color) : "bg-line-strong")} />}
        {data.byBoard.length > 0 && <Bars title="By board" rows={data.byBoard} />}
        <Workload rows={data.byMember} />
        <Bars title="By priority (open)" rows={data.byPriority.map((b) => ({ ...b, name: PRIORITIES[b.id] ?? "None" }))} openOnly />
        {data.byLabel.length > 0 && <Bars title="By label" rows={data.byLabel} dot={(b) => labelColor(b.color).dot} />}
      </div>
    </div>
  );
}

function Legend({ className, label }: { className: string; label: string }) {
  return (
    <span className="inline-flex items-center gap-1.5">
      <span className={cn("h-2 w-2 rounded-sm", className)} />
      {label}
    </span>
  );
}

function Bars({ title, rows, dot, openOnly }: { title: string; rows: Bucket[]; dot?: (b: Bucket) => string; openOnly?: boolean }) {
  const max = Math.max(1, ...rows.map((r) => (openOnly ? r.open : r.open + r.done)));
  return (
    <div className="rounded-xl border border-line bg-panel p-4">
      <h3 className="mb-3 text-[13px] font-semibold">{title}</h3>
      <div className="space-y-2">
        {rows.map((r) => (
          <div key={`${r.id}-${r.name}`} className="grid grid-cols-[8rem_1fr_3.5rem] items-center gap-3 text-xs">
            <span className="flex min-w-0 items-center gap-1.5 truncate text-muted">
              {dot && <span className={cn("h-2 w-2 shrink-0 rounded-full", dot(r))} />}
              <span className="truncate">{r.name || "—"}</span>
            </span>
            <div className="flex h-2 overflow-hidden rounded-full bg-hover">
              {!openOnly && <div className="bg-accent" style={{ width: `${(r.done / max) * 100}%` }} />}
              <div className="bg-line-strong" style={{ width: `${(r.open / max) * 100}%` }} />
              {r.overdue > 0 && <div className="bg-rose-400/70" style={{ width: 0 }} />}
            </div>
            <span className="text-right tabular-nums text-muted">
              {openOnly ? r.open : `${r.done}/${r.open + r.done}`}
              {r.overdue > 0 && <span className="text-rose-300 light:text-rose-700"> ·{r.overdue}</span>}
            </span>
          </div>
        ))}
        {!rows.length && <p className="text-xs text-subtle">No data</p>}
      </div>
    </div>
  );
}

function Workload({ rows }: { rows: Bucket[] }) {
  const max = Math.max(1, ...rows.map((r) => r.open));
  return (
    <div className="rounded-xl border border-line bg-panel p-4">
      <h3 className="mb-3 text-[13px] font-semibold">Workload (open cards)</h3>
      <div className="space-y-2.5">
        {rows.map((r) => (
          <div key={r.id} className="grid grid-cols-[8rem_1fr_6rem] items-center gap-3 text-xs">
            <span className="flex min-w-0 items-center gap-2">
              {r.id ? <MemberAvatar memberId={r.id} name={r.name} color={r.color} size={18} /> : <span className="h-[18px] w-[18px] rounded-full border border-dashed border-line-strong" />}
              <span className="truncate text-muted">{r.name}</span>
            </span>
            <div className="h-2 overflow-hidden rounded-full bg-hover">
              <div className={cn("h-full rounded-full", r.overdue ? "bg-rose-400/70" : "bg-accent")} style={{ width: `${(r.open / max) * 100}%` }} />
            </div>
            <span className="text-right tabular-nums text-muted">
              {r.open} open{r.estimate > 0 && ` · ${formatMinutes(r.estimate)}`}
            </span>
          </div>
        ))}
        {!rows.length && <p className="text-xs text-subtle">No data</p>}
      </div>
    </div>
  );
}
