import { Check, Goal as GoalIcon, Link2, Minus, MoreHorizontal, Pencil, Plus, Target, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, type Goal, type KeyResult, type TaskRow } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, formatDue, swatch, SWATCH_NAMES } from "../lib/utils";
import { Button, EmptyState, Field, IconButton, Input, MenuItem, Modal, Popover, Select, Textarea } from "./ui";
import { DateInput } from "./ui/pickers";
import { t as tr, tf } from "../lib/i18n";

const RING: Record<string, string> = {
  slate: "#737373", red: "#ef4444", amber: "#f59e0b", emerald: "#10b981", sky: "#0ea5e9", violet: "#8b5cf6", rose: "#f43f5e", teal: "#14b8a6",
};

const pct = (p: number) => `${Math.round(p * 100)}%`;

function Ring({ value, color, size = 44 }: { value: number; color: string; size?: number }) {
  const r = size / 2 - 4;
  const c = 2 * Math.PI * r;
  return (
    <svg width={size} height={size} className="shrink-0 -rotate-90" aria-label={`${pct(value)} complete`}>
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" strokeWidth={4} className="stroke-line-strong" />
      <circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        strokeWidth={4}
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={c * (1 - value)}
        style={{ stroke: RING[color] ?? RING.sky }}
        className="transition-[stroke-dashoffset] duration-700"
      />
    </svg>
  );
}

function Bar({ value, color }: { value: number; color: string }) {
  return (
    <div className="h-1.5 w-full overflow-hidden rounded-full bg-line-strong">
      <div className={cn("h-full rounded-full transition-[width] duration-700", swatch(color))} style={{ width: pct(value) }} />
    </div>
  );
}

/** Goals & key results (OKRs) for the current workspace. */
export function GoalsView() {
  const s = useStore();
  const ws = s.workspaces.find((w) => w.id === s.workspaceId);
  const [goals, setGoals] = useState<Goal[] | null>(null);
  const [editGoal, setEditGoal] = useState<Goal | "new" | null>(null);
  const [editKr, setEditKr] = useState<{ goal: Goal; kr: KeyResult | null } | null>(null);
  const [linkKr, setLinkKr] = useState<KeyResult | null>(null);
  const load = () => ws && api.listGoals(ws.id).then(setGoals).catch((e) => s.notify(String(e)));
  useEffect(() => {
    load();
  }, [ws?.id]);
  const after = async (fn: () => Promise<unknown>) => {
    await s.run(fn);
    load();
  };
  if (!ws) return null;
  const overall = goals?.length ? goals.reduce((a, g) => a + g.progress, 0) / goals.length : 0;

  return (
    <div className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-4xl px-8 py-8">
        <div className="anim-rise mb-6 flex items-end justify-between gap-4">
          <div>
            <h1 className="text-xl font-semibold">Goals</h1>
            <p className="mt-1 text-[13px] text-muted">
              Objectives for {ws.name}, measured by key results.
              {goals && goals.length > 0 && <> Overall progress <span className="font-medium text-fg">{pct(overall)}</span>.</>}
            </p>
          </div>
          <Button variant="primary" icon={Plus} onClick={() => setEditGoal("new")}>New goal</Button>
        </div>
        {goals && goals.length === 0 && (
          <div className="rounded-xl border border-dashed border-line-strong">
            <EmptyState
              icon={Target}
              title="No goals yet"
              description="Set an objective, then add key results that track a number or a set of cards."
              action={<Button icon={Plus} onClick={() => setEditGoal("new")}>Create a goal</Button>}
            />
          </div>
        )}
        <div className="stagger space-y-4">
          {goals?.map((g) => (
            <section key={g.id} className="rounded-xl border border-line bg-panel p-5">
              <div className="flex items-start gap-4">
                <Ring value={g.progress} color={g.color} />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <h2 className="truncate text-[15px] font-semibold">{g.title}</h2>
                    <span className="text-[13px] tabular-nums text-muted">{pct(g.progress)}</span>
                  </div>
                  {g.description && <p className="mt-0.5 text-[13px] text-muted">{g.description}</p>}
                  {g.dueDate && <p className="mt-1 text-xs text-subtle">Target date {formatDue(g.dueDate)}</p>}
                </div>
                <Popover width="w-44" align="right" trigger={({ toggle }) => <IconButton icon={MoreHorizontal} label="Goal options" onClick={toggle} />}>
                  {(close) => (
                    <div className="p-1">
                      <MenuItem icon={Pencil} onClick={() => { close(); setEditGoal(g); }}>Edit goal</MenuItem>
                      <MenuItem icon={Plus} onClick={() => { close(); setEditKr({ goal: g, kr: null }); }}>Add key result</MenuItem>
                      <MenuItem
                        icon={Trash2}
                        danger
                        onClick={() => {
                          close();
                          s.ask({ title: "Delete goal", message: `"${g.title}" and its key results will be deleted. Linked cards stay.`, action: "Delete", onConfirm: () => after(() => api.deleteGoal(g.id)) });
                        }}
                      >
                        Delete
                      </MenuItem>
                    </div>
                  )}
                </Popover>
              </div>
              <div className="mt-4 space-y-2">
                {g.keyResults.map((kr) => (
                  <KeyResultRow
                    key={kr.id}
                    kr={kr}
                    color={g.color}
                    onEdit={() => setEditKr({ goal: g, kr })}
                    onLink={() => setLinkKr(kr)}
                    onValue={(v) => after(() => api.setKeyResultValue(kr.id, v))}
                    onDelete={() =>
                      s.ask({
                        title: tr("Delete key result"),
                        message: tf("\"{title}\" will be deleted. Linked cards stay.", { title: kr.title }),
                        action: tr("Delete"),
                        onConfirm: () => after(() => api.deleteKeyResult(kr.id)),
                      })
                    }
                  />
                ))}
                <button
                  onClick={() => setEditKr({ goal: g, kr: null })}
                  className="flex h-9 w-full items-center gap-2 rounded-lg border border-dashed border-line-strong px-3 text-[13px] text-muted transition-colors hover:border-subtle hover:text-fg"
                >
                  <Plus size={14} /> Add key result
                </button>
              </div>
            </section>
          ))}
        </div>
      </div>
      {editGoal && <GoalDialog workspaceId={ws.id} goal={editGoal === "new" ? null : editGoal} onClose={() => setEditGoal(null)} onSaved={load} />}
      {editKr && <KeyResultDialog goal={editKr.goal} kr={editKr.kr} onClose={() => setEditKr(null)} onSaved={load} />}
      {linkKr && <LinkCardsDialog kr={linkKr} onClose={() => { setLinkKr(null); load(); }} />}
    </div>
  );
}

function KeyResultRow({ kr, color, onEdit, onLink, onValue, onDelete }: {
  kr: KeyResult; color: string; onEdit: () => void; onLink: () => void; onValue: (v: number) => void; onDelete: () => void;
}) {
  const step = Math.max(1, Math.round(Math.abs(kr.target - kr.startValue) / 20));
  return (
    <div className="group rounded-lg border border-line px-3 py-2.5">
      <div className="flex items-center gap-3">
        <GoalIcon size={14} className="shrink-0 text-muted" />
        <button onClick={onEdit} className="min-w-0 flex-1 truncate text-left text-[13px] hover:underline">{kr.title}</button>
        {kr.kind === "cards" ? (
          <button onClick={onLink} className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-xs tabular-nums text-muted hover:bg-hover hover:text-fg" title="Choose linked cards">
            <Link2 size={12} /> {kr.cardsDone}/{kr.cardIds.length} cards
          </button>
        ) : (
          <span className="inline-flex items-center gap-1">
            <IconButton icon={Minus} label="Decrease" size={12} className="h-6 w-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" onClick={() => onValue(kr.current - step)} />
            <span className="min-w-20 text-center text-xs tabular-nums text-muted">
              {kr.current}
              {kr.unit} / {kr.target}
              {kr.unit}
            </span>
            <IconButton icon={Plus} label="Increase" size={12} className="h-6 w-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" onClick={() => onValue(kr.current + step)} />
          </span>
        )}
        <span className="w-10 text-right text-xs font-medium tabular-nums">{pct(kr.progress)}</span>
        <IconButton icon={Trash2} label="Delete key result" size={12} className="h-6 w-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" onClick={onDelete} />
      </div>
      <div className="mt-2 pl-[26px]">
        <Bar value={kr.progress} color={color} />
      </div>
    </div>
  );
}

function GoalDialog({ workspaceId, goal, onClose, onSaved }: { workspaceId: number; goal: Goal | null; onClose: () => void; onSaved: () => void }) {
  const s = useStore();
  const [title, setTitle] = useState(goal?.title ?? "");
  const [desc, setDesc] = useState(goal?.description ?? "");
  const [due, setDue] = useState(goal?.dueDate ?? "");
  const [color, setColor] = useState(goal?.color ?? "sky");
  const save = async () => {
    const id = await s.run(() => api.saveGoal(goal?.id ?? null, workspaceId, title, desc, due || null, color));
    if (id) {
      onSaved();
      onClose();
    }
  };
  return (
    <Modal
      open
      onClose={onClose}
      title={goal ? "Edit goal" : "New goal"}
      footer={<><Button variant="ghost" onClick={onClose}>{tr("Cancel")}</Button><Button variant="primary" onClick={save} disabled={!title.trim()}>{tr("Save")}</Button></>}
    >
      <div className="space-y-4 p-5">
        <Field label="Objective"><Input value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Launch the mobile beta" autoFocus /></Field>
        <Field label="Why it matters"><Textarea rows={2} value={desc} onChange={(e) => setDesc(e.target.value)} /></Field>
        <div className="grid grid-cols-2 gap-4">
          <Field label="Target date"><DateInput value={due} onChange={setDue} placeholder="No target date" className="w-full" /></Field>
          <Field label={tr("Color")}>
            <div className="flex flex-wrap gap-1.5 pt-1">
              {SWATCH_NAMES.map((c) => (
                <button key={c} onClick={() => setColor(c)} title={c} className={cn("flex h-6 w-6 items-center justify-center rounded-full", swatch(c))}>
                  {color === c && <Check size={13} className="text-white" />}
                </button>
              ))}
            </div>
          </Field>
        </div>
      </div>
    </Modal>
  );
}

function KeyResultDialog({ goal, kr, onClose, onSaved }: { goal: Goal; kr: KeyResult | null; onClose: () => void; onSaved: () => void }) {
  const s = useStore();
  const [title, setTitle] = useState(kr?.title ?? "");
  const [kind, setKind] = useState<"number" | "cards">(kr?.kind ?? "number");
  const [start, setStart] = useState(String(kr?.startValue ?? 0));
  const [target, setTarget] = useState(String(kr?.target ?? 100));
  const [current, setCurrent] = useState(String(kr?.current ?? 0));
  const [unit, setUnit] = useState(kr?.unit ?? "");
  const save = async () => {
    const id = await s.run(() => api.saveKeyResult(kr?.id ?? null, goal.id, title, kind, Number(start) || 0, Number(target) || 0, Number(current) || 0, unit));
    if (id) {
      onSaved();
      onClose();
    }
  };
  return (
    <Modal
      open
      onClose={onClose}
      title={kr ? "Edit key result" : `Key result for “${goal.title}”`}
      footer={<><Button variant="ghost" onClick={onClose}>{tr("Cancel")}</Button><Button variant="primary" onClick={save} disabled={!title.trim()}>{tr("Save")}</Button></>}
    >
      <div className="space-y-4 p-5">
        <Field label="Key result"><Input value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Reach 500 beta testers" autoFocus /></Field>
        <Field label="Measured by">
          <Select value={kind} onChange={(e) => setKind(e.target.value as "number" | "cards")} className="w-full">
            <option value="number">A number I update</option>
            <option value="cards">Cards completed</option>
          </Select>
        </Field>
        {kind === "number" ? (
          <div className="grid grid-cols-4 gap-3">
            <Field label={tr("Start")}><Input type="number" value={start} onChange={(e) => setStart(e.target.value)} /></Field>
            <Field label="Current"><Input type="number" value={current} onChange={(e) => setCurrent(e.target.value)} /></Field>
            <Field label="Target"><Input type="number" value={target} onChange={(e) => setTarget(e.target.value)} /></Field>
            <Field label="Unit"><Input value={unit} onChange={(e) => setUnit(e.target.value)} placeholder="%" /></Field>
          </div>
        ) : (
          <p className="text-xs text-muted">After saving, click the card count on the key result to choose which cards count toward it.</p>
        )}
      </div>
    </Modal>
  );
}

function LinkCardsDialog({ kr, onClose }: { kr: KeyResult; onClose: () => void }) {
  const s = useStore();
  const [rows, setRows] = useState<TaskRow[] | null>(null);
  const [linked, setLinked] = useState<Set<number>>(new Set(kr.cardIds));
  const [q, setQ] = useState("");
  useEffect(() => {
    api.advancedSearch({ workspaceId: s.workspaceId, status: "all" }).then(setRows).catch(() => setRows([]));
  }, []);
  const shown = useMemo(
    () => (rows ?? []).filter((r) => !r.card.isTemplate && (r.card.title.toLowerCase().includes(q.toLowerCase()) || r.boardName.toLowerCase().includes(q.toLowerCase()))).slice(0, 200),
    [rows, q],
  );
  const toggle = async (id: number) => {
    await s.run(() => api.toggleKeyResultCard(kr.id, id));
    setLinked((p) => {
      const n = new Set(p);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  };
  return (
    <Modal open onClose={onClose} title={`Cards for “${kr.title}”`} width="max-w-lg" footer={<Button variant="primary" onClick={onClose}>{tr("Done")}</Button>}>
      <div className="border-b border-line px-4 py-2.5">
        <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search cards…" autoFocus />
      </div>
      <div className="max-h-[55vh] overflow-y-auto p-2">
        {rows === null && <div className="shimmer m-2 h-24 rounded-lg" />}
        {shown.map((r) => (
          <button key={r.card.id} onClick={() => toggle(r.card.id)} className="flex w-full items-center gap-3 rounded-md px-3 py-2 text-left hover:bg-hover/60">
            <span className={cn("flex h-4 w-4 shrink-0 items-center justify-center rounded border", linked.has(r.card.id) ? "border-accent bg-accent text-white" : "border-line-strong")}>
              {linked.has(r.card.id) && <Check size={11} />}
            </span>
            <span className="min-w-0 flex-1">
              <span className={cn("block truncate text-[13px]", r.card.completed && "text-muted line-through")}>{r.card.title}</span>
              <span className="block truncate text-[11px] text-subtle">{r.boardName} · {r.listName}</span>
            </span>
          </button>
        ))}
      </div>
    </Modal>
  );
}
