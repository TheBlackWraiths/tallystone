import { Diamond, History, ImagePlus, Play, Plus, Settings2, SlidersHorizontal, Trash2, Workflow, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { blobUrl, shrinkImage, useImage } from "../../lib/images";
import {
  api, type Action, type Automation, type AutomationRun, type BoardData, type Condition, type CustomField, type FieldKind,
  type Milestone, type Rule, type Trigger,
} from "../../lib/api";
import { useStore } from "../../lib/store";
import { BOARD_BACKGROUNDS, cn, errMsg, PRIORITIES, SWATCH_NAMES, timeAgo } from "../../lib/utils";
import { Button, EmptyState, Field, IconButton, Input, Modal, Select, Tabs, Textarea, Toggle } from "../ui";
import { DateInput } from "../ui/pickers";
import { t as tr, tf } from "../../lib/i18n";

type Tab = "general" | "fields" | "milestones" | "automations" | "history";

export function BoardSettings() {
  const s = useStore();
  const data = s.board!;
  const tab = (s.boardSettings ?? "general") as Tab;
  const close = () => s.set({ boardSettings: null });
  return (
    <Modal open onClose={close} title={`${data.board.name} · settings`} width="max-w-3xl">
      <div className="border-b border-line px-5 py-2.5">
        <Tabs
          value={tab}
          onChange={(t) => s.set({ boardSettings: t })}
          items={[
            { id: "general", label: tr("General"), icon: Settings2 },
            { id: "fields", label: tr("Custom fields"), icon: SlidersHorizontal },
            { id: "milestones", label: tr("Milestones"), icon: Diamond },
            { id: "automations", label: tr("Automations"), icon: Workflow },
            { id: "history", label: "Run history", icon: History },
          ]}
        />
      </div>
      <div className="max-h-[68vh] overflow-y-auto px-5 py-4" onKeyDown={(e) => e.stopPropagation()}>
        {tab === "general" && <General data={data} />}
        {tab === "fields" && <Fields data={data} />}
        {tab === "milestones" && <Milestones data={data} />}
        {tab === "automations" && <Automations data={data} />}
        {tab === "history" && <RunHistory boardId={data.board.id} />}
      </div>
    </Modal>
  );
}

// ---------- General ----------

function General({ data }: { data: BoardData }) {
  const s = useStore();
  const b = data.board;
  const [name, setName] = useState(b.name);
  const [desc, setDesc] = useState(b.description);
  const saveText = async () => {
    await s.run(() => api.updateBoard(b.id, name, desc));
    await Promise.all([s.reloadBoard(), s.refreshNav()]);
  };
  const layout = async (p: Partial<{ background: string; defaultView: string; listWidth: number }>) => {
    await s.run(() => api.updateBoardLayout(b.id, p.background ?? b.background, p.defaultView ?? b.defaultView, p.listWidth ?? b.listWidth));
    await Promise.all([s.reloadBoard(), s.refreshNav()]);
  };
  const display = async (p: Partial<{ labelStyle: string; cardAging: boolean; swimlanes: string }>) => {
    await s.run(() => api.updateBoardDisplay(b.id, p.labelStyle ?? b.labelStyle, p.cardAging ?? b.cardAging, p.swimlanes ?? b.swimlanes));
    await s.reloadBoard();
  };
  return (
    <div className="space-y-5">
      <Field label={tr("Name")}>
        <Input value={name} onChange={(e) => setName(e.target.value)} onBlur={() => name.trim() && name !== b.name && saveText()} />
      </Field>
      <Field label={tr("Description")}>
        <Textarea rows={3} value={desc} onChange={(e) => setDesc(e.target.value)} onBlur={() => desc !== b.description && saveText()} placeholder="What is this board for?" />
      </Field>
      <Field label={tr("Background")}>
        <div className="flex flex-wrap gap-2">
          {Object.entries(BOARD_BACKGROUNDS).map(([k, color]) => (
            <button
              key={k || "none"}
              title={k || "Default"}
              onClick={() => layout({ background: k })}
              style={{ background: color || "var(--c-app)" }}
              className={cn("h-9 w-14 rounded-lg border-2", b.background === k ? "border-fg" : "border-line-strong")}
            />
          ))}
        </div>
      </Field>
      <Wallpaper data={data} />
      <div className="grid grid-cols-2 gap-4">
        <Field label={tr("Label style")} hint="Solid labels use the full color.">
          <Select value={b.labelStyle} onChange={(e) => display({ labelStyle: e.target.value })} className="w-full">
            <option value="subtle">Subtle</option>
            <option value="solid">Full color</option>
          </Select>
        </Field>
        <Field label={tr("Swimlanes")} hint="Split the board into rows.">
          <Select value={b.swimlanes} onChange={(e) => display({ swimlanes: e.target.value })} className="w-full">
            <option value="">Off</option>
            <option value="member">By assignee</option>
            <option value="priority">By priority</option>
            <option value="label">By label</option>
          </Select>
        </Field>
      </div>
      <label className="flex items-start gap-3 rounded-lg border border-line px-3 py-2.5">
        <Toggle checked={b.cardAging} onChange={(v) => display({ cardAging: v })} />
        <span>
          <span className="block text-[13px] font-medium">Card aging</span>
          <span className="block text-xs text-muted">Cards fade when nobody has touched them for a week or more.</span>
        </span>
      </label>
      <div className="grid grid-cols-2 gap-4">
        <Field label={tr("Default view")} hint="Opened when you visit this board.">
          <Select value={b.defaultView} onChange={(e) => layout({ defaultView: e.target.value })} className="w-full">
            {["kanban", "table", "list", "calendar", "timeline", "dashboard", "workload"].map((v) => (
              <option key={v} value={v}>{v === "kanban" ? "Board" : v[0].toUpperCase() + v.slice(1)}</option>
            ))}
          </Select>
        </Field>
        <Field label={tr("List width")}>
          <Select value={b.listWidth} onChange={(e) => layout({ listWidth: Number(e.target.value) })} className="w-full">
            <option value={240}>Narrow</option>
            <option value={272}>Normal</option>
            <option value={320}>Wide</option>
            <option value={380}>Extra wide</option>
          </Select>
        </Field>
      </div>
    </div>
  );
}

function Wallpaper({ data }: { data: BoardData }) {
  const s = useStore();
  const b = data.board;
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const src = useImage(b.wallpaper ? () => blobUrl(b.wallpaper) : null, b.wallpaper);
  const pick = async (file?: File) => {
    if (!file) return;
    setBusy(true);
    try {
      const url = await shrinkImage(file);
      await api.setBoardWallpaper(b.id, url);
      await s.reloadBoard();
      s.notify("Wallpaper updated");
    } catch (e) {
      s.notify(errMsg(e));
    } finally {
      setBusy(false);
    }
  };
  const clear = async () => {
    await s.run(() => api.setBoardWallpaper(b.id, ""));
    await s.reloadBoard();
  };
  return (
    <Field label={tr("Wallpaper")} hint="A picture behind your lists. Shared boards show it to everyone.">
      <div
        className="flex items-center gap-3"
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          pick(e.dataTransfer.files[0]);
        }}
      >
        <button
          onClick={() => input.current?.click()}
          disabled={busy}
          className={cn(
            "group relative flex h-20 w-36 shrink-0 items-center justify-center overflow-hidden rounded-lg border-2 border-dashed border-line-strong text-muted transition-colors hover:border-accent hover:text-fg",
            src && "border-solid",
            busy && "shimmer",
          )}
          title="Choose an image"
        >
          {src ? <img src={src} alt="" className="anim-fade absolute inset-0 h-full w-full object-cover" /> : <ImagePlus size={20} />}
          {src && <span className="absolute inset-0 flex items-center justify-center bg-black/40 text-xs font-medium text-white opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">Change</span>}
        </button>
        <div className="space-y-1.5 text-xs text-muted">
          <div>JPEG, PNG, WebP or GIF. Drop an image here or click to choose one.</div>
          <div className="flex gap-2">
            <Button size="sm" icon={ImagePlus} onClick={() => input.current?.click()} disabled={busy}>{src ? "Change" : "Choose image"}</Button>
            {b.wallpaper && <Button size="sm" variant="ghost" onClick={clear}>{tr("Remove")}</Button>}
          </div>
        </div>
        <input ref={input} type="file" accept="image/*" hidden onChange={(e) => { pick(e.target.files?.[0]); e.target.value = ""; }} />
      </div>
    </Field>
  );
}

// ---------- Custom fields ----------

const KINDS: [FieldKind, string][] = [["text", "Text"], ["number", "Number"], ["date", "Date"], ["select", "Dropdown"], ["checkbox", "Checkbox"]];

function Fields({ data }: { data: BoardData }) {
  const s = useStore();
  const [edit, setEdit] = useState<CustomField | "new" | null>(null);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<FieldKind>("text");
  const [options, setOptions] = useState("");
  const start = (f: CustomField | "new") => {
    setEdit(f);
    setName(f === "new" ? "" : f.name);
    setKind(f === "new" ? "text" : f.kind);
    setOptions(f === "new" ? "" : f.options.join("\n"));
  };
  const save = async () => {
    const id = await s.run(() => api.saveCustomField(data.board.id, edit === "new" ? null : edit!.id, name, kind, options.split("\n")));
    if (id) {
      setEdit(null);
      s.reloadBoard();
    }
  };
  return (
    <div className="space-y-3">
      <p className="text-xs text-muted">Custom fields appear on every card in this board and as columns in the table view.</p>
      {data.fields.map((f) => (
        <div key={f.id} className="flex items-center gap-3 rounded-lg border border-line px-3 py-2">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-medium">{f.name}</div>
            <div className="text-xs text-muted">{KINDS.find((k) => k[0] === f.kind)?.[1]}{f.kind === "select" && ` · ${f.options.join(", ")}`}</div>
          </div>
          <Button size="sm" variant="ghost" onClick={() => start(f)}>Edit</Button>
          <IconButton
            icon={Trash2}
            label="Delete field"
            size={14}
            className="h-7 w-7"
            onClick={() =>
              s.ask({
                title: "Delete field",
                message: `"${f.name}" and its values on every card will be deleted.`,
                action: "Delete",
                onConfirm: async () => {
                  await s.run(() => api.deleteCustomField(f.id));
                  s.reloadBoard();
                },
              })
            }
          />
        </div>
      ))}
      {edit ? (
        <div className="space-y-3 rounded-lg border border-line-strong p-3">
          <div className="grid grid-cols-2 gap-3">
            <Field label={tr("Name")}><Input autoFocus value={name} onChange={(e) => setName(e.target.value)} /></Field>
            <Field label="Type">
              <Select value={kind} onChange={(e) => setKind(e.target.value as FieldKind)} className="w-full">
                {KINDS.map(([k, l]) => <option key={k} value={k}>{l}</option>)}
              </Select>
            </Field>
          </div>
          {kind === "select" && (
            <Field label={tr("Options")} hint="One per line.">
              <Textarea rows={4} value={options} onChange={(e) => setOptions(e.target.value)} />
            </Field>
          )}
          <div className="flex gap-2">
            <Button variant="primary" size="sm" onClick={save} disabled={!name.trim()}>Save field</Button>
            <Button variant="ghost" size="sm" onClick={() => setEdit(null)}>Cancel</Button>
          </div>
        </div>
      ) : (
        <Button icon={Plus} onClick={() => start("new")}>Add field</Button>
      )}
    </div>
  );
}

// ---------- Milestones ----------

function Milestones({ data }: { data: BoardData }) {
  const s = useStore();
  const [name, setName] = useState("");
  const [due, setDue] = useState("");
  const save = async (m: Milestone | null, patch: Partial<Milestone>) => {
    const next = { name: m?.name ?? "", dueDate: m?.dueDate ?? null, completed: m?.completed ?? false, ...patch };
    await s.run(() => api.saveMilestone(data.board.id, m?.id ?? null, next.name, next.dueDate, next.completed));
    s.reloadBoard();
  };
  const counts = (id: number) => {
    const cs = data.cards.filter((c) => c.milestoneId === id);
    return { total: cs.length, done: cs.filter((c) => c.completed).length };
  };
  return (
    <div className="space-y-3">
      <p className="text-xs text-muted">Milestones group cards toward a target date. They appear on the calendar and timeline.</p>
      {data.milestones.map((m) => {
        const c = counts(m.id);
        return (
          <div key={m.id} className="flex items-center gap-3 rounded-lg border border-line px-3 py-2">
            <input type="checkbox" checked={m.completed} onChange={(e) => save(m, { completed: e.target.checked })} aria-label="Completed" />
            <Input defaultValue={m.name} className="h-7 flex-1" onBlur={(e) => e.target.value.trim() && e.target.value !== m.name && save(m, { name: e.target.value })} />
            <DateInput value={m.dueDate} className="h-7 w-40" placeholder="No date" onChange={(v) => save(m, { dueDate: v || null })} />
            <span className="w-16 text-right text-xs text-muted">{c.done}/{c.total} cards</span>
            <IconButton
              icon={Trash2}
              label={tr("Delete milestone")}
              size={14}
              className="h-7 w-7"
              onClick={() =>
                s.ask({
                  title: tr("Delete milestone"),
                  message: tf("\"{name}\" will be deleted. Its cards stay, without a milestone.", { name: m.name }),
                  action: tr("Delete"),
                  onConfirm: async () => { await s.run(() => api.deleteMilestone(m.id)); s.reloadBoard(); },
                })
              }
            />
          </div>
        );
      })}
      <div className="flex gap-2">
        <Input value={name} placeholder="Milestone name" onChange={(e) => setName(e.target.value)} />
        <DateInput value={due} className="w-44 shrink-0" placeholder="Target date" onChange={setDue} />
        <Button
          icon={Plus}
          disabled={!name.trim()}
          onClick={async () => {
            await save(null, { name, dueDate: due || null });
            setName("");
            setDue("");
          }}
        >
          Add
        </Button>
      </div>
    </div>
  );
}

// ---------- Automations ----------

const TRIGGERS: [Trigger["type"], string][] = [
  ["card_created", "When a card is created"],
  ["card_moved", "When a card is moved to a list"],
  ["card_completed", "When a card is marked complete"],
  ["label_added", "When a label is added"],
  ["member_assigned", "When someone is assigned"],
  ["comment_added", "When a comment is added"],
  ["due_changed", "When the due date changes"],
  ["manual", "Only when run manually"],
];
const CONDITIONS: [Condition["type"], string][] = [
  ["in_list", "Card is in list"],
  ["has_label", "Card has label"],
  ["lacks_label", "Card does not have label"],
  ["priority_at_least", "Priority is at least"],
  ["title_contains", "Title contains"],
  ["has_member", "Assigned to"],
  ["unassigned", "Card is unassigned"],
  ["has_due_date", "Card has a due date"],
  ["no_due_date", "Card has no due date"],
  ["overdue", "Card is overdue"],
  ["is_complete", "Card completion is"],
  ["due_within_days", "Due within N days"],
  ["checklist_done", "Checklist is finished"],
  ["description_contains", "Description contains"],
];
const ACTIONS: [Action["type"], string][] = [
  ["move_to_list", "Move to list"],
  ["set_priority", "Set priority"],
  ["add_label", "Add label"],
  ["remove_label", "Remove label"],
  ["set_complete", "Mark complete / incomplete"],
  ["assign_member", "Assign member"],
  ["unassign_member", "Unassign member"],
  ["set_due_in_days", "Set due date in N days"],
  ["clear_due", "Clear due date"],
  ["set_milestone", "Set milestone"],
  ["archive", "Archive card"],
  ["add_comment", "Add comment"],
  ["add_checklist_item", "Add checklist item"],
  ["notify", "Send notification"],
  ["set_cover", "Set cover color"],
  ["move_to_top", "Move to top of list"],
  ["move_to_bottom", "Move to bottom of list"],
  ["copy_to_list", "Copy card to list"],
  ["set_start_in_days", "Set start date in N days"],
  ["remind_in_hours", "Remind assignees in N hours"],
  ["clear_assignees", "Remove all assignees"],
  ["clear_labels", "Remove all labels"],
  ["create_card", "Create another card"],
  ["post_webhook", "Post to Discord / Slack / webhook"],
];

/** Default params for a rule part of a given type, using the first list/label/member as a starting value. */
function defaults(type: string, data: BoardData): Record<string, unknown> {
  const list = data.lists[0]?.id ?? 0;
  const label = data.labels[0]?.id ?? 0;
  const member = data.members[0]?.member.id ?? 0;
  const milestone = data.milestones[0]?.id ?? 0;
  switch (type) {
    case "in_list": case "move_to_list": case "copy_to_list": return { listId: list };
    case "create_card": return { listId: list, title: "Follow up on {card}" };
    case "post_webhook": return { url: "", text: "**{card}** moved to {list} on {board}" };
    case "set_cover": return { cover: "violet" };
    case "due_within_days": case "set_start_in_days": return { days: 2 };
    case "remind_in_hours": return { hours: 24 };
    case "description_contains": return { value: "" };
    case "has_label": case "lacks_label": case "add_label": case "remove_label": return { labelId: label };
    case "has_member": case "assign_member": case "unassign_member": return { memberId: member };
    case "priority_at_least": case "set_priority": return { value: 3 };
    case "title_contains": return { value: "" };
    case "is_complete": case "set_complete": return { value: true };
    case "set_due_in_days": return { days: 1 };
    case "set_milestone": return { milestoneId: milestone };
    case "add_comment": case "add_checklist_item": case "notify": return { text: "" };
    default: return {};
  }
}

function Params({ part, data, onChange, optional }: { part: Record<string, unknown>; data: BoardData; onChange: (p: Record<string, unknown>) => void; optional?: boolean }) {
  const set = (k: string, v: unknown) => onChange({ ...part, [k]: v });
  const sel = (k: string, items: { id: number; name: string }[], anyLabel?: string) => (
    <Select value={(part[k] as number | null) ?? 0} onChange={(e) => set(k, Number(e.target.value) || (optional ? null : 0))} className="min-w-40">
      {optional && <option value={0}>{anyLabel ?? "Any"}</option>}
      {items.map((i) => <option key={i.id} value={i.id}>{i.name || "Unnamed"}</option>)}
    </Select>
  );
  const els: React.ReactNode[] = [];
  if ("listId" in part || (optional && ["card_created", "card_moved"].includes(part.type as string)))
    els.push(<span key="l">{sel("listId", data.lists, "Any list")}</span>);
  if ("labelId" in part || (optional && part.type === "label_added")) els.push(<span key="lb">{sel("labelId", data.labels.map((l) => ({ id: l.id, name: l.name || l.color })), "Any label")}</span>);
  if ("memberId" in part || (optional && part.type === "member_assigned")) els.push(<span key="m">{sel("memberId", data.members.map((m) => m.member), "Anyone")}</span>);
  if ("milestoneId" in part) els.push(<span key="ms">{sel("milestoneId", [{ id: 0, name: "No milestone" }, ...data.milestones])}</span>);
  if (part.type === "priority_at_least" || part.type === "set_priority")
    els.push(
      <Select key="p" value={part.value as number} onChange={(e) => set("value", Number(e.target.value))}>
        {PRIORITIES.map((p, i) => <option key={p} value={i}>{p}</option>)}
      </Select>,
    );
  if (part.type === "is_complete" || part.type === "set_complete")
    els.push(
      <Select key="c" value={String(part.value)} onChange={(e) => set("value", e.target.value === "true")}>
        <option value="true">Complete</option>
        <option value="false">Incomplete</option>
      </Select>,
    );
  if (part.type === "set_cover")
    els.push(
      <Select key="cv" value={part.cover as string} onChange={(e) => set("cover", e.target.value)}>
        <option value="">No cover</option>
        {SWATCH_NAMES.map((c) => <option key={c} value={c}>{c[0].toUpperCase() + c.slice(1)}</option>)}
      </Select>,
    );
  if (part.type === "due_within_days" || part.type === "set_start_in_days")
    els.push(<Input key="dd" type="number" className="w-24" value={part.days as number} onChange={(e) => set("days", Number(e.target.value))} />);
  if (part.type === "remind_in_hours") els.push(<Input key="h" type="number" className="w-24" value={part.hours as number} onChange={(e) => set("hours", Number(e.target.value))} />);
  if (part.type === "description_contains") els.push(<Input key="dc" className="w-48" value={part.value as string} onChange={(e) => set("value", e.target.value)} placeholder="text" />);
  if (part.type === "create_card") els.push(<Input key="ct" className="min-w-56 flex-1" value={part.title as string} onChange={(e) => set("title", e.target.value)} placeholder="Card title ({card}, {list}, {board})" />);
  if (part.type === "post_webhook")
    els.push(
      <Input key="u" className="min-w-56 flex-1" value={part.url as string} onChange={(e) => set("url", e.target.value)} placeholder="https://discord.com/api/webhooks/…" />,
    );
  if (part.type === "title_contains") els.push(<Input key="t" className="w-48" value={part.value as string} onChange={(e) => set("value", e.target.value)} placeholder="text" />);
  if (part.type === "set_due_in_days") els.push(<Input key="d" type="number" className="w-24" value={part.days as number} onChange={(e) => set("days", Number(e.target.value))} />);
  if ("text" in part) els.push(<Input key="x" className="min-w-56 flex-1" value={part.text as string} onChange={(e) => set("text", e.target.value)} placeholder={part.type === "notify" ? "Notification text ({card}, {list}, {board})" : part.type === "post_webhook" ? "Message ({card}, {list}, {board}, {due})" : "Text"} />);
  return <>{els}</>;
}

function RuleEditor({ data, initial, onDone }: { data: BoardData; initial: Automation | null; onDone: () => void }) {
  const s = useStore();
  const [name, setName] = useState(initial?.name ?? "");
  const [rule, setRule] = useState<Rule>(initial?.rule ?? { trigger: { type: "card_moved", listId: data.lists[0]?.id ?? null }, conditions: [], actions: [] });
  const save = async () => {
    const id = await s.run(() => api.saveAutomation(data.board.id, initial?.id ?? null, name, rule));
    if (id) onDone();
  };
  const row = "flex flex-wrap items-center gap-2 rounded-lg border border-line bg-app px-3 py-2";
  return (
    <div className="space-y-4">
      <Field label={tr("Name")}><Input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. Finish cards moved to Done" /></Field>
      <div>
        <div className="mb-1.5 text-xs font-semibold uppercase tracking-wide text-subtle">When</div>
        <div className={row}>
          <Select
            value={rule.trigger.type}
            onChange={(e) => setRule({ ...rule, trigger: { type: e.target.value } as Trigger })}
          >
            {TRIGGERS.map(([t, l]) => <option key={t} value={t}>{l}</option>)}
          </Select>
          <Params optional part={rule.trigger as unknown as Record<string, unknown>} data={data} onChange={(p) => setRule({ ...rule, trigger: p as unknown as Trigger })} />
        </div>
      </div>
      <div>
        <div className="mb-1.5 text-xs font-semibold uppercase tracking-wide text-subtle">If (all must match)</div>
        <div className="space-y-1.5">
          {rule.conditions.map((c, i) => (
            <div key={i} className={row}>
              <Select
                value={c.type}
                onChange={(e) => {
                  const next = [...rule.conditions];
                  next[i] = { type: e.target.value, ...defaults(e.target.value, data) } as Condition;
                  setRule({ ...rule, conditions: next });
                }}
              >
                {CONDITIONS.map(([t, l]) => <option key={t} value={t}>{l}</option>)}
              </Select>
              <Params part={c as unknown as Record<string, unknown>} data={data} onChange={(p) => { const n = [...rule.conditions]; n[i] = p as unknown as Condition; setRule({ ...rule, conditions: n }); }} />
              <div className="flex-1" />
              <IconButton icon={X} label="Remove condition" size={14} className="h-7 w-7" onClick={() => setRule({ ...rule, conditions: rule.conditions.filter((_, j) => j !== i) })} />
            </div>
          ))}
          <Button size="sm" variant="ghost" icon={Plus} onClick={() => setRule({ ...rule, conditions: [...rule.conditions, { type: "has_label", ...defaults("has_label", data) } as Condition] })}>
            Add condition
          </Button>
        </div>
      </div>
      <div>
        <div className="mb-1.5 text-xs font-semibold uppercase tracking-wide text-subtle">Then</div>
        <div className="space-y-1.5">
          {rule.actions.map((a, i) => (
            <div key={i} className={row}>
              <span className="w-5 text-center text-xs text-subtle">{i + 1}</span>
              <Select
                value={a.type}
                onChange={(e) => {
                  const next = [...rule.actions];
                  next[i] = { type: e.target.value, ...defaults(e.target.value, data) } as Action;
                  setRule({ ...rule, actions: next });
                }}
              >
                {ACTIONS.map(([t, l]) => <option key={t} value={t}>{l}</option>)}
              </Select>
              <Params part={a as unknown as Record<string, unknown>} data={data} onChange={(p) => { const n = [...rule.actions]; n[i] = p as unknown as Action; setRule({ ...rule, actions: n }); }} />
              <div className="flex-1" />
              <IconButton icon={X} label="Remove action" size={14} className="h-7 w-7" onClick={() => setRule({ ...rule, actions: rule.actions.filter((_, j) => j !== i) })} />
            </div>
          ))}
          <Button size="sm" variant="ghost" icon={Plus} onClick={() => setRule({ ...rule, actions: [...rule.actions, { type: "set_complete", ...defaults("set_complete", data) } as Action] })}>
            Add action
          </Button>
        </div>
      </div>
      <div className="flex gap-2 border-t border-line pt-3">
        <Button variant="primary" onClick={save} disabled={!name.trim() || !rule.actions.length}>Save automation</Button>
        <Button variant="ghost" onClick={onDone}>{tr("Cancel")}</Button>
      </div>
    </div>
  );
}

function describe(a: Automation, data: BoardData) {
  const t = TRIGGERS.find((x) => x[0] === a.rule?.trigger?.type)?.[1] ?? "Unknown trigger";
  const acts = (a.rule?.actions ?? []).map((x) => ACTIONS.find((y) => y[0] === x.type)?.[1]?.toLowerCase()).join(", then ");
  const cond = a.rule?.conditions?.length ? ` · ${a.rule.conditions.length} condition${a.rule.conditions.length > 1 ? "s" : ""}` : "";
  const list = "listId" in (a.rule?.trigger ?? {}) ? data.lists.find((l) => l.id === (a.rule.trigger as { listId?: number }).listId)?.name : undefined;
  return `${t}${list ? ` "${list}"` : ""}${cond} → ${acts}`;
}

function Automations({ data }: { data: BoardData }) {
  const s = useStore();
  const [items, setItems] = useState<Automation[] | null>(null);
  const [editing, setEditing] = useState<Automation | "new" | null>(null);
  const load = () => s.run(() => api.listAutomations(data.board.id)).then((r) => r && setItems(r));
  useEffect(() => {
    load();
  }, [data.board.id]);
  if (editing) return <RuleEditor data={data} initial={editing === "new" ? null : editing} onDone={() => { setEditing(null); load(); s.reloadBoard(); }} />;
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <p className="text-xs text-muted">Rules run automatically when their trigger fires on this board.</p>
        <Button variant="primary" size="sm" icon={Plus} onClick={() => setEditing("new")}>New automation</Button>
      </div>
      {items && !items.length && (
        <EmptyState icon={Workflow} title="No automations yet" description="For example: when a card moves to Done, mark it complete and notify its assignees." />
      )}
      {items?.map((a) => (
        <div key={a.id} className="flex items-center gap-3 rounded-lg border border-line px-3 py-2.5">
          <Toggle checked={a.enabled} label={tr("Enabled")} onChange={async (v) => { await s.run(() => api.toggleAutomation(a.id, v)); load(); }} />
          <button className="min-w-0 flex-1 text-left" onClick={() => setEditing(a)}>
            <div className="text-[13px] font-medium">{a.name}</div>
            <div className="truncate text-xs text-muted">{describe(a, data)}</div>
            <div className="text-[11px] text-subtle">Ran {a.runCount} time{a.runCount === 1 ? "" : "s"}{a.lastRunAt && ` · last ${timeAgo(a.lastRunAt)}`}</div>
          </button>
          <Button
            size="sm"
            icon={Play}
            title="Apply to all matching cards now"
            onClick={async () => {
              const n = await s.run(() => api.runAutomation(a.id));
              if (n !== undefined) s.notify(`Applied to ${n} card${n === 1 ? "" : "s"}`);
              load();
              s.reloadBoard();
            }}
          >
            Run now
          </Button>
          <IconButton
            icon={Trash2}
            label="Delete automation"
            size={14}
            className="h-7 w-7"
            onClick={() => s.ask({ title: "Delete automation", message: `"${a.name}" will be deleted.`, action: "Delete", onConfirm: async () => { await s.run(() => api.deleteAutomation(a.id)); load(); } })}
          />
        </div>
      ))}
    </div>
  );
}

function RunHistory({ boardId }: { boardId: number }) {
  const s = useStore();
  const [runs, setRuns] = useState<AutomationRun[] | null>(null);
  useEffect(() => {
    s.run(() => api.listAutomationRuns(boardId, 200)).then((r) => r && setRuns(r));
  }, [boardId]);
  if (runs && !runs.length) return <EmptyState icon={History} title="No runs yet" description="Every time an automation fires, it is recorded here." />;
  return (
    <div className="divide-y divide-line">
      {runs?.map((r) => (
        <div key={r.id} className="flex items-start gap-3 py-2 text-[13px]">
          <span className={cn("mt-1.5 h-2 w-2 shrink-0 rounded-full", r.status === "ok" ? "bg-emerald-400/80" : "bg-rose-400/80")} />
          <div className="min-w-0 flex-1">
            <div>
              <span className="font-medium">{r.automationName}</span>
              {r.cardTitle && (
                <>
                  {" on "}
                  <button className="hover:underline" onClick={() => r.cardId && s.set({ openCardId: r.cardId, boardSettings: null })}>{r.cardTitle}</button>
                </>
              )}
            </div>
            <div className="text-xs text-muted">{r.message || "no actions"}</div>
          </div>
          <span className="shrink-0 text-[11px] text-subtle">{timeAgo(r.createdAt)}</span>
        </div>
      ))}
    </div>
  );
}
