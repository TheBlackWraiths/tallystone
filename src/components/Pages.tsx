import {
  ArrowDown, ArrowUp, Bell, BookmarkPlus, CalendarCheck, CheckCheck, CheckCircle2, ChevronLeft, ChevronRight, Circle,
  AlarmClock, Inbox as InboxIcon, Play, Plus, Search as SearchIcon, Trash2, X, Users, Bookmark,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  api, type Notification, type Role, type SavedSearch, type SearchQuery, type TaskRow, type WorkspaceMember,
} from "../lib/api";
import { useStore } from "../lib/store";
import { communityTabRequest } from "./Community";
import { openSettingsPage } from "./SettingsView";
import {
  addDays, cn, DUE_STYLES, dueState, formatDue, formatMinutes, formatWhen, parseDate, snoozeTimes, PRIORITIES, swatch, SWATCH_NAMES, timeAgo, todayStr,
} from "../lib/utils";
import { AnalyticsPanel } from "./Analytics";
import { PriorityBars } from "./board/CardItem";
import { Avatar, Button, EmptyState, Field, IconButton, Input, MenuItem, Popover, Select, Tabs, Textarea } from "./ui";
import { t as tr, locale } from "../lib/i18n";

const Page = ({ children, wide }: { children: React.ReactNode; wide?: boolean }) => (
  <div className="min-h-0 flex-1 overflow-y-auto">
    <div className={cn("mx-auto px-8 py-7", wide ? "max-w-6xl" : "max-w-4xl")}>{children}</div>
  </div>
);
const Heading = ({ title, desc, actions }: { title: string; desc?: string; actions?: React.ReactNode }) => (
  <div className="mb-6 flex items-end justify-between gap-4">
    <div>
      <h1 className="text-xl font-semibold">{tr(title)}</h1>
      {desc && <p className="mt-1 text-[13px] text-muted">{tr(desc)}</p>}
    </div>
    {actions && <div className="flex items-center gap-2">{actions}</div>}
  </div>
);

/** A card row usable outside its board. */
export function TaskItem({ t, onChanged, extra }: { t: TaskRow; onChanged: () => void; extra?: React.ReactNode }) {
  const s = useStore.getState();
  const c = t.card;
  const due = dueState(c);
  return (
    <div className="group flex min-h-11 items-center gap-3 border-b border-line px-3 last:border-b-0 hover:bg-hover/50">
      <button
        title={tr(c.completed ? "Mark incomplete" : "Mark complete")}
        aria-label={tr(c.completed ? "Mark incomplete" : "Mark complete")}
        onClick={async () => {
          const done = !c.completed;
          const ok = await s.runOk(() => api.updateCard(c.id, { completed: done }));
          if (ok)
            s.record({
              label: tr(done ? "Mark complete" : "Mark incomplete"),
              // Undoing a completion also removes the next occurrence of a recurring card.
              undo: () => (done ? api.uncompleteCard(c.id) : api.updateCard(c.id, { completed: true })),
              redo: () => api.updateCard(c.id, { completed: done }),
            });
          onChanged();
          s.reloadBoard();
        }}
        className="text-subtle hover:text-fg"
      >
        {c.completed ? <CheckCircle2 size={17} className="text-emerald-300/80 light:text-emerald-700" /> : <Circle size={17} />}
      </button>
      <button className="min-w-0 flex-1 py-2 text-left" onClick={() => s.openCard(c.id, c.boardId)}>
        <div className={cn("truncate text-[13px]", c.completed && "text-muted line-through")}>{c.title}</div>
        <div className="truncate text-[11.5px] text-subtle">
          {t.boardName} / {t.listName}
          {c.estimate > 0 && ` · ${formatMinutes(c.estimate)} est.`}
        </div>
      </button>
      <PriorityBars level={c.priority} />
      {c.dueDate && <span className={cn("whitespace-nowrap rounded px-1.5 py-px text-[11.5px]", due ? DUE_STYLES[due] : "text-muted")}>{formatDue(c.dueDate)}</span>}
      {extra}
    </div>
  );
}

// ---------- My tasks ----------

export function MyTasksView() {
  const s = useStore();
  const [rows, setRows] = useState<TaskRow[] | null>(null);
  const [scope, setScope] = useState<"mine" | "upcoming">("mine");
  const [showDone, setShowDone] = useState(false);
  const load = () =>
    s.run(() => (scope === "mine" ? api.myTasks(showDone) : api.upcomingTasks(14))).then((r) => r && setRows(r));
  useEffect(() => {
    load();
  }, [scope, showDone, s.currentMemberId, s.board, s.historyVersion]);
  const today = todayStr();
  const groups = useMemo(() => {
    const g: [string, TaskRow[]][] = [["Overdue", []], ["Today", []], ["Next 7 days", []], ["Later", []], ["No date", []], ["Completed this week", []]];
    for (const r of rows ?? []) {
      const d = r.card.dueDate;
      const i = r.card.completed ? 5 : !d ? 4 : d < today ? 0 : d === today ? 1 : d <= addDays(today, 7) ? 2 : 3;
      g[i][1].push(r);
    }
    return g.filter(([, v]) => v.length);
  }, [rows]);
  return (
    <Page>
      <Heading
        title="My tasks"
        desc={scope === "mine" ? "Open cards assigned to you across every board." : "Everything due in the next two weeks, assigned or not."}
        actions={
          <>
            {scope === "mine" && (
              <label className="flex items-center gap-2 text-xs text-muted">
                <input type="checkbox" checked={showDone} onChange={(e) => setShowDone(e.target.checked)} /> Show recently completed
              </label>
            )}
            <Tabs value={scope} onChange={setScope} items={[{ id: "mine", label: tr("Assigned to me") }, { id: "upcoming", label: tr("Due soon") }]} />
          </>
        }
      />
      {rows && !rows.length && (
        <EmptyState
          icon={CheckCheck}
          title={scope === "mine" ? "Nothing assigned to you" : "Nothing due soon"}
          description={scope === "mine" ? "Assign yourself to cards from the card menu or the card details." : "Cards with upcoming due dates appear here."}
        />
      )}
      <div className="space-y-5">
        {groups.map(([name, list]) => (
          <section key={name}>
            <h2 className={cn("mb-1.5 text-xs font-semibold", name === "Overdue" ? "text-rose-300 light:text-rose-700" : "text-muted")}>
              {name} · {list.length}
            </h2>
            <div className="rounded-xl border border-line bg-panel">
              {list.map((t) => (
                <TaskItem
                  key={t.card.id}
                  t={t}
                  onChanged={load}
                  extra={
                    <IconButton
                      icon={CalendarCheck}
                      label={tr("Plan for today")}
                      size={14}
                      className="h-7 w-7 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
                      onClick={async () => {
                        if (await s.runOk(() => api.planAdd(today, t.card.id))) s.notify(tr("Added to today's plan"));
                      }}
                    />
                  }
                />
              ))}
            </div>
          </section>
        ))}
      </div>
    </Page>
  );
}

// ---------- Planner (daily planning) ----------

export function PlannerView() {
  const s = useStore();
  const [date, setDate] = useState(todayStr());
  const [plan, setPlan] = useState<TaskRow[]>([]);
  const [suggest, setSuggest] = useState<TaskRow[]>([]);
  const [hours, setHours] = useState(() => Number(localStorage.getItem("plannerHours") || 6));
  const load = async () => {
    const [p, mine, soon] = await Promise.all([api.listPlan(date), api.myTasks(false), api.upcomingTasks(3)]);
    setPlan(p);
    const inPlan = new Set(p.map((x) => x.card.id));
    const seen = new Set<number>();
    setSuggest([...soon, ...mine].filter((x) => !inPlan.has(x.card.id) && !seen.has(x.card.id) && seen.add(x.card.id)));
  };
  useEffect(() => {
    s.run(load);
  }, [date, s.board]);
  const reorder = async (i: number, dir: -1 | 1) => {
    const next = [...plan];
    const j = i + dir;
    if (j < 0 || j >= next.length) return;
    [next[i], next[j]] = [next[j], next[i]];
    setPlan(next);
    await s.run(() => api.planReorder(date, next.map((x) => x.card.id)));
  };
  const planned = plan.reduce((a, t) => a + (t.card.completed ? 0 : Math.max(0, t.card.estimate - t.card.timeSpent)), 0);
  const done = plan.filter((t) => t.card.completed).length;
  const isToday = date === todayStr();
  const label = isToday ? "Today" : parseDate(date).toLocaleDateString(locale(), { weekday: "long", month: "long", day: "numeric" });
  return (
    <Page wide>
      <Heading
        title="Planner"
        desc="Pick what you will work on each day. Unfinished items can be carried over."
        actions={
          <>
            <IconButton icon={ChevronLeft} label={tr("Previous day")} onClick={() => setDate(addDays(date, -1))} />
            <Button size="sm" onClick={() => setDate(todayStr())} disabled={isToday}>Today</Button>
            <IconButton icon={ChevronRight} label={tr("Next day")} onClick={() => setDate(addDays(date, 1))} />
          </>
        }
      />
      <div className="grid gap-6 lg:grid-cols-[1fr_20rem]">
        <section>
          <div className="mb-2 flex items-center justify-between">
            <h2 className="text-[15px] font-semibold">{label}</h2>
            <div className="flex items-center gap-3 text-xs text-muted">
              <span>{done}/{plan.length} done</span>
              <span className={cn(planned > hours * 60 && "text-rose-300 light:text-rose-700")}>
                {formatMinutes(planned)} remaining of
              </span>
              <input
                type="number"
                min={1}
                max={16}
                value={hours}
                onChange={(e) => {
                  const h = Math.min(16, Math.max(1, Number(e.target.value) || 1));
                  setHours(h);
                  localStorage.setItem("plannerHours", String(h));
                }}
                className="h-6 w-12 rounded border border-line-strong bg-app px-1 text-center text-xs"
                title="Available hours"
              />
              <span>h</span>
            </div>
          </div>
          <div className="mb-3 h-1.5 overflow-hidden rounded-full bg-hover">
            <div className={cn("h-full", planned > hours * 60 ? "bg-rose-400/70" : "bg-accent")} style={{ width: `${Math.min(100, (planned / (hours * 60)) * 100)}%` }} />
          </div>
          {plan.length === 0 ? (
            <div className="rounded-xl border border-dashed border-line-strong">
              <EmptyState
                icon={CalendarCheck}
                title="Nothing planned"
                description="Add suggestions from the right, or use “Plan for today” on any card."
                action={
                  <Button
                    size="sm"
                    onClick={async () => {
                      const n = await s.run(() => api.planCarryOver(addDays(date, -1), date));
                      if (n !== undefined) s.notify(n ? `Carried over ${n} item${n === 1 ? "" : "s"}` : "Nothing to carry over");
                      load();
                    }}
                  >
                    Carry over unfinished from previous day
                  </Button>
                }
              />
            </div>
          ) : (
            <div className="rounded-xl border border-line bg-panel">
              {plan.map((t, i) => (
                <TaskItem
                  key={t.card.id}
                  t={t}
                  onChanged={load}
                  extra={
                    <span className="flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
                      <IconButton icon={ArrowUp} label={tr("Move up")} size={13} className="h-7 w-7" onClick={() => reorder(i, -1)} />
                      <IconButton icon={ArrowDown} label={tr("Move down")} size={13} className="h-7 w-7" onClick={() => reorder(i, 1)} />
                      <IconButton icon={Play} label={tr("Focus")} size={13} className="h-7 w-7" onClick={() => s.set({ focusOpen: true, pomodoro: { ...s.pomodoro, cardId: t.card.id } })} />
                      <IconButton icon={X} label="Remove from plan" size={13} className="h-7 w-7" onClick={async () => { await s.run(() => api.planRemove(date, t.card.id)); load(); }} />
                    </span>
                  }
                />
              ))}
            </div>
          )}
        </section>
        <aside>
          <h2 className="mb-2 text-xs font-semibold text-muted">Suggestions · assigned to you or due soon</h2>
          <div className="rounded-xl border border-line bg-panel">
            {suggest.slice(0, 25).map((t) => (
              <div key={t.card.id} className="flex items-center gap-2 border-b border-line px-3 py-2 last:border-b-0">
                <button className="min-w-0 flex-1 text-left" onClick={() => s.openCard(t.card.id, t.card.boardId)}>
                  <div className="truncate text-[13px]">{t.card.title}</div>
                  <div className="truncate text-[11px] text-subtle">
                    {t.boardName}
                    {t.card.dueDate && ` · due ${formatDue(t.card.dueDate)}`}
                  </div>
                </button>
                <IconButton icon={Plus} label={tr("Add to plan")} size={14} className="h-7 w-7" onClick={async () => { await s.run(() => api.planAdd(date, t.card.id)); load(); }} />
              </div>
            ))}
            {!suggest.length && <p className="px-3 py-6 text-center text-xs text-subtle">No suggestions</p>}
          </div>
        </aside>
      </div>
    </Page>
  );
}

// ---------- Inbox (notifications) ----------

const KIND_LABEL: Record<string, string> = { reminder: "Reminder", due: "Due", overdue: "Overdue", mention: "Mention", assigned: "Assigned", automation: "Automation", unblocked: "Unblocked", join_request: "Join request" };

function SnoozeMenu({ n, onDone }: { n: Notification; onDone: () => void }) {
  const s = useStore();
  return (
    <span onClick={(e) => e.stopPropagation()}>
      <Popover
        width="w-48"
        align="right"
        trigger={({ toggle }) => (
          <span role="button" tabIndex={0} onClick={toggle} className="inline-flex h-6 items-center gap-1 rounded px-1.5 text-[11px] text-muted hover:bg-hover hover:text-fg" title="Snooze">
            <AlarmClock size={13} /> Snooze
          </span>
        )}
      >
        {(close) => (
          <div className="p-1">
            {snoozeTimes().map(([label, t]) => (
              <MenuItem
                key={label}
                onClick={async () => {
                  close();
                  await s.run(() => api.snoozeCard(n.cardId!, t, n.id));
                  s.notify(`Snoozed until ${formatWhen(t)}`);
                  onDone();
                }}
              >
                {label}
              </MenuItem>
            ))}
          </div>
        )}
      </Popover>
    </span>
  );
}

export function InboxView() {
  const s = useStore();
  const [items, setItems] = useState<Notification[] | null>(null);
  const [filter, setFilter] = useState<"all" | "unread">("unread");
  const load = () => s.run(() => api.listNotifications(200)).then((r) => r && setItems(r));
  useEffect(() => {
    load();
  }, [s.currentMemberId, s.unread]);
  const shown = (items ?? []).filter((n) => filter === "all" || !n.read);
  const open = async (n: Notification) => {
    if (!n.read) await s.run(() => api.markNotificationsRead([n.id]));
    s.refreshUnread();
    load();
    if (n.cardId && n.boardId) s.openCard(n.cardId, n.boardId);
    else if (n.boardId) s.openBoard(n.boardId);
    else if (n.kind === "join_request") {
      communityTabRequest("members");
      openSettingsPage("community");
    }
  };
  return (
    <Page>
      <Heading
        title="Inbox"
        desc="Mentions, assignments, due reminders and automation messages for your profile."
        actions={
          <>
            <Tabs value={filter} onChange={setFilter} items={[{ id: "unread", label: tr("Unread") }, { id: "all", label: tr("All") }]} />
            <Button size="sm" icon={CheckCheck} onClick={async () => { await s.run(() => api.markNotificationsRead()); s.refreshUnread(); load(); }}>Mark all read</Button>
            <Button size="sm" variant="ghost" icon={Trash2} onClick={async () => { await s.run(() => api.clearNotifications()); load(); }}>Clear read</Button>
          </>
        }
      />
      {items && !shown.length && (
        <EmptyState icon={InboxIcon} title={filter === "unread" ? "You're all caught up" : "No notifications"} description="Notifications preferences live in Settings → Notifications." />
      )}
      {shown.length > 0 && (
        <div className="rounded-xl border border-line bg-panel">
          {shown.map((n) => (
            <div
              key={n.id}
              role="button"
              tabIndex={0}
              onClick={() => open(n)}
              onKeyDown={(e) => e.key === "Enter" && open(n)}
              className="flex w-full cursor-pointer items-start gap-3 border-b border-line px-4 py-3 text-left last:border-b-0 hover:bg-hover/50"
            >
              <span className={cn("mt-1.5 h-2 w-2 shrink-0 rounded-full", n.read ? "bg-transparent" : "bg-accent")} />
              <Bell size={15} className="mt-0.5 shrink-0 text-muted" />
              <span className="min-w-0 flex-1">
                <span className="block text-[13px] font-medium">{n.title}</span>
                {n.body && <span className="block truncate text-xs text-muted">{n.body}</span>}
              </span>
              {n.cardId && ["due", "overdue", "reminder"].includes(n.kind) && <SnoozeMenu n={n} onDone={() => { s.refreshUnread(); load(); }} />}
              <span className="shrink-0 rounded bg-hover px-1.5 py-0.5 text-[11px] text-muted">{KIND_LABEL[n.kind] ?? n.kind}</span>
              <span className="w-16 shrink-0 text-right text-[11px] text-subtle">{timeAgo(n.createdAt)}</span>
            </div>
          ))}
        </div>
      )}
    </Page>
  );
}

// ---------- Analytics ----------

export function AnalyticsView() {
  const s = useStore();
  const [scope, setScope] = useState<string>(s.workspaceId ? `w${s.workspaceId}` : "all");
  const wsId = scope.startsWith("w") ? Number(scope.slice(1)) : null;
  const boardId = scope.startsWith("b") ? Number(scope.slice(1)) : null;
  return (
    <Page wide>
      <Heading
        title="Analytics"
        desc="Progress, completion, overdue work and workload."
        actions={
          <Select value={scope} onChange={(e) => setScope(e.target.value)} className="min-w-56">
            <option value="all">All workspaces</option>
            {s.workspaces.map((w) => (
              <optgroup key={w.id} label={w.name}>
                <option value={`w${w.id}`}>{w.name} (whole workspace)</option>
                {s.boards.filter((b) => b.workspaceId === w.id && !b.archived).map((b) => (
                  <option key={b.id} value={`b${b.id}`}>{b.name}</option>
                ))}
              </optgroup>
            ))}
          </Select>
        }
      />
      <AnalyticsPanel workspaceId={wsId} boardId={boardId} />
    </Page>
  );
}

// ---------- Advanced search ----------

const EMPTY_Q: SearchQuery = { text: "", priorities: [], memberIds: [], labelNames: [], due: "any", status: "all", includeArchived: false, sort: "updated" };

export function SearchView() {
  const s = useStore();
  const [q, setQ] = useState<SearchQuery>(() => (s.pendingSearch ? { ...EMPTY_Q, text: s.pendingSearch } : EMPTY_Q));
  const [rows, setRows] = useState<TaskRow[] | null>(null);
  const [saved, setSaved] = useState<SavedSearch[]>([]);
  const [labelDraft, setLabelDraft] = useState("");
  useEffect(() => {
    if (s.pendingSearch) s.set({ pendingSearch: null });
    api.listSavedSearches().then(setSaved).catch(() => {});
  }, []);
  useEffect(() => {
    const t = window.setTimeout(() => s.run(() => api.advancedSearch(q)).then((r) => r && setRows(r)), 150);
    return () => window.clearTimeout(t);
  }, [q, s.board]);
  const set = (p: Partial<SearchQuery>) => setQ({ ...q, ...p });
  const toggle = <T,>(arr: T[] | undefined, v: T) => ((arr ?? []).includes(v) ? (arr ?? []).filter((x) => x !== v) : [...(arr ?? []), v]);
  const [saveName, setSaveName] = useState<string | null>(null);
  const saveCurrent = async () => {
    const name = (saveName ?? "").trim();
    if (!name) return;
    await s.run(() => api.saveSearch(name, JSON.stringify(q)));
    setSaveName(null);
    setSaved(await api.listSavedSearches());
  };
  const Chip = ({ on, onClick, children }: { on: boolean; onClick: () => void; children: React.ReactNode }) => (
    <button onClick={onClick} className={cn("h-7 rounded-md border px-2 text-xs", on ? "border-subtle bg-hover text-fg" : "border-line-strong text-muted hover:text-fg")}>{children}</button>
  );
  return (
    <Page wide>
      <Heading title="Search" desc="Search titles, descriptions, comments and checklists across every board." />
      <div className="grid gap-6 lg:grid-cols-[16rem_1fr]">
        <aside className="space-y-4">
          <Input autoFocus value={q.text} placeholder="Keywords…" onChange={(e) => set({ text: e.target.value })} />
          <Field label="Scope">
            <Select
              className="w-full"
              value={q.boardId ? `b${q.boardId}` : q.workspaceId ? `w${q.workspaceId}` : ""}
              onChange={(e) => {
                const v = e.target.value;
                set({ boardId: v.startsWith("b") ? Number(v.slice(1)) : null, workspaceId: v.startsWith("w") ? Number(v.slice(1)) : null });
              }}
            >
              <option value="">Everywhere</option>
              {s.workspaces.map((w) => (
                <optgroup key={w.id} label={w.name}>
                  <option value={`w${w.id}`}>All of {w.name}</option>
                  {s.boards.filter((b) => b.workspaceId === w.id && !b.archived).map((b) => <option key={b.id} value={`b${b.id}`}>{b.name}</option>)}
                </optgroup>
              ))}
            </Select>
          </Field>
          <Field label={tr("Priority")}>
            <div className="flex flex-wrap gap-1">
              {PRIORITIES.map((p, i) => <Chip key={p} on={!!q.priorities?.includes(i)} onClick={() => set({ priorities: toggle(q.priorities, i) })}>{p}</Chip>)}
            </div>
          </Field>
          <Field label={tr("Assignee")}>
            <div className="flex flex-wrap gap-1">
              {s.members.map((m) => <Chip key={m.id} on={!!q.memberIds?.includes(m.id)} onClick={() => set({ memberIds: toggle(q.memberIds, m.id) })}>{m.name}</Chip>)}
            </div>
          </Field>
          <Field label="Labels (by name)">
            <div className="mb-1 flex flex-wrap gap-1">
              {q.labelNames?.map((l) => (
                <span key={l} className="inline-flex h-6 items-center gap-1 rounded bg-hover px-1.5 text-xs">
                  {l}
                  <button onClick={() => set({ labelNames: q.labelNames!.filter((x) => x !== l) })}><X size={11} /></button>
                </span>
              ))}
            </div>
            <Input
              value={labelDraft}
              placeholder="Type a label and press Enter"
              onChange={(e) => setLabelDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && labelDraft.trim()) {
                  set({ labelNames: [...(q.labelNames ?? []), labelDraft.trim()] });
                  setLabelDraft("");
                }
              }}
            />
          </Field>
          <Field label={tr("Due")}>
            <Select className="w-full" value={q.due} onChange={(e) => set({ due: e.target.value })}>
              <option value="any">Any time</option>
              <option value="overdue">Overdue</option>
              <option value="today">Today</option>
              <option value="week">Within 7 days</option>
              <option value="none">No due date</option>
            </Select>
          </Field>
          <Field label={tr("Status")}>
            <Select className="w-full" value={q.status} onChange={(e) => set({ status: e.target.value })}>
              <option value="all">All</option>
              <option value="open">Open</option>
              <option value="done">Completed</option>
            </Select>
          </Field>
          <label className="flex items-center gap-2 text-xs text-muted">
            <input type="checkbox" checked={!!q.includeArchived} onChange={(e) => set({ includeArchived: e.target.checked })} /> Include archived cards
          </label>
          {saveName !== null ? (
            <div className="flex gap-1.5">
              <Input autoFocus value={saveName} placeholder="Search name" className="h-7" onChange={(e) => setSaveName(e.target.value)}
                onKeyDown={(e) => { if (e.key === "Enter") saveCurrent(); if (e.key === "Escape") setSaveName(null); }} />
              <Button size="sm" variant="primary" onClick={saveCurrent} disabled={!saveName.trim()}>{tr("Save")}</Button>
            </div>
          ) : (
            <div className="flex gap-2">
              <Button size="sm" icon={BookmarkPlus} onClick={() => setSaveName("")}>Save search</Button>
              <Button size="sm" variant="ghost" onClick={() => setQ(EMPTY_Q)}>Reset</Button>
            </div>
          )}
          {saved.length > 0 && (
            <div>
              <div className="mb-1 text-xs font-medium text-muted">Saved searches</div>
              {saved.map((x) => (
                <div key={x.id} className="group flex h-8 items-center gap-2 rounded-md px-2 hover:bg-hover">
                  <Bookmark size={13} className="text-muted" />
                  <button className="min-w-0 flex-1 truncate text-left text-[13px]" onClick={() => { try { setQ({ ...EMPTY_Q, ...JSON.parse(x.query) }); } catch { s.notify("This saved search is invalid"); } }}>
                    {x.name}
                  </button>
                  <IconButton icon={Trash2} label="Delete saved search" size={12} className="h-6 w-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
                    onClick={async () => { await s.run(() => api.deleteSavedSearch(x.id)); setSaved(await api.listSavedSearches()); }} />
                </div>
              ))}
            </div>
          )}
        </aside>
        <section>
          <div className="mb-2 flex items-center justify-between text-xs text-muted">
            <span>{rows ? `${rows.length}${rows.length === 300 ? "+" : ""} result${rows.length === 1 ? "" : "s"}` : "Searching…"}</span>
            <label className="flex items-center gap-2">
              Sort
              <Select value={q.sort} onChange={(e) => set({ sort: e.target.value })} className="h-7">
                <option value="updated">Recently updated</option>
                <option value="due">Due date</option>
                <option value="priority">Priority</option>
                <option value="created">Newest</option>
              </Select>
            </label>
          </div>
          {rows && !rows.length ? (
            <EmptyState icon={SearchIcon} title="No matching cards" description="Try fewer filters or different keywords." />
          ) : (
            <div className="rounded-xl border border-line bg-panel">
              {rows?.map((t) => <TaskItem key={t.card.id} t={t} onChanged={() => setQ({ ...q })} />)}
            </div>
          )}
        </section>
      </div>
    </Page>
  );
}

// ---------- Workspace settings & members ----------

const ROLE_HELP: Record<Role, string> = {
  owner: "Full control, including members and deletion",
  admin: "Manage boards, automations and members",
  member: "Create and edit boards and cards",
  viewer: "Read-only access",
};

export function WorkspaceView() {
  const s = useStore();
  const ws = s.workspaces.find((w) => w.id === s.workspaceId);
  const [members, setMembers] = useState<WorkspaceMember[]>([]);
  const [name, setName] = useState(ws?.name ?? "");
  const [desc, setDesc] = useState(ws?.description ?? "");
  const load = () => ws && s.run(() => api.listWorkspaceMembers(ws.id)).then((r) => r && setMembers(r));
  useEffect(() => {
    setName(ws?.name ?? "");
    setDesc(ws?.description ?? "");
    load();
  }, [ws?.id]);
  if (!ws) return <EmptyState icon={Users} title="No workspace selected" />;
  const myRole = members.find((m) => m.member.id === s.currentMemberId)?.role;
  const canManage = myRole === "owner" || myRole === "admin" || !myRole;
  const save = async (color = ws.color) => {
    await s.run(() => api.updateWorkspace(ws.id, name, desc, color));
    s.refreshNav();
  };
  const setRole = async (memberId: number, role: Role | "none") => {
    await s.run(() => api.setWorkspaceRole(ws.id, memberId, role));
    load();
    s.reloadBoard();
  };
  const outside = s.members.filter((m) => !members.some((x) => x.member.id === m.id));
  return (
    <Page>
      <Heading title="Workspace settings" desc={`Details, members and roles for ${ws.name}.`} />
      <div className="space-y-6">
        <section className="space-y-4 rounded-xl border border-line bg-panel p-5">
          <fieldset disabled={!canManage} className="contents">
            <Field label={tr("Name")}><Input value={name} onChange={(e) => setName(e.target.value)} onBlur={() => name.trim() && save()} /></Field>
            <Field label={tr("Description")}><Textarea rows={2} value={desc} onChange={(e) => setDesc(e.target.value)} onBlur={() => save()} placeholder="What does this workspace hold?" /></Field>
            <Field label={tr("Color")}>
              <div className="flex gap-1.5">
                {SWATCH_NAMES.map((c) => (
                  <button key={c} title={c} onClick={() => save(c)} className={cn("h-6 w-6 rounded-md border-2", swatch(c), ws.color === c ? "border-fg" : "border-transparent")} />
                ))}
              </div>
            </Field>
          </fieldset>
        </section>
        <section className="rounded-xl border border-line bg-panel">
          <div className="flex items-center justify-between border-b border-line px-5 py-3">
            <div>
              <h2 className="text-sm font-semibold">Members</h2>
              <p className="text-xs text-muted">Roles control what each profile can change in this workspace.</p>
            </div>
            {canManage && outside.length > 0 && (
              <Select value="" onChange={(e) => e.target.value && setRole(Number(e.target.value), "member")} className="h-8">
                <option value="">Add member…</option>
                {outside.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
              </Select>
            )}
          </div>
          {members.map((m) => (
            <div key={m.member.id} className="flex items-center gap-3 border-b border-line px-5 py-2.5 last:border-b-0">
              <Avatar name={m.member.name} color={m.member.color} src={m.member.avatar || undefined} size={28} />
              <div className="min-w-0 flex-1">
                <div className="text-[13px] font-medium">
                  {m.member.name} {m.member.id === s.currentMemberId && <span className="text-xs font-normal text-subtle">(you)</span>}
                </div>
                <div className="text-xs text-muted">{m.member.email || ROLE_HELP[m.role]}</div>
              </div>
              <Select value={m.role} disabled={!canManage} onChange={(e) => setRole(m.member.id, e.target.value as Role)}>
                {(Object.keys(ROLE_HELP) as Role[]).map((r) => <option key={r} value={r}>{r[0].toUpperCase() + r.slice(1)}</option>)}
              </Select>
              {canManage && <IconButton icon={X} label="Remove from workspace" size={14} className="h-7 w-7" onClick={() => setRole(m.member.id, "none")} />}
            </div>
          ))}
          <p className="border-t border-line px-5 py-3 text-xs text-subtle">
            Create new people under Settings → Profiles. Profiles, roles, comments and mentions are stored on this device; real-time multi-user sync needs a sync server and is not part of this offline build.
          </p>
        </section>
      </div>
    </Page>
  );
}
