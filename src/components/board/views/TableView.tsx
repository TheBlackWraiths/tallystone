import { ArrowDown, ArrowUp, CheckCircle2, Table2 } from "lucide-react";
import { useMemo, useState } from "react";
import { api, type Card } from "../../../lib/api";
import { useCanEdit, useStore } from "../../../lib/store";
import { cn, DUE_STYLES, dueState, formatMinutes, PRIORITIES } from "../../../lib/utils";
import { EmptyState, useContextMenu } from "../../ui";
import { cardMenuItems } from "../CardItem";
import { Assignees, BulkBar, LabelChips, SelectBox, useVisibleCards } from "./shared";

type SortKey = "title" | "list" | "priority" | "due" | "start" | "estimate" | "spent" | "updated" | `f${number}`;

export function TableView() {
  const s = useStore();
  const board = s.board!;
  const cards = useVisibleCards();
  const canEdit = useCanEdit();
  const ctx = useContextMenu((c) => c.open);
  const [sort, setSort] = useState<{ key: SortKey; dir: 1 | -1 }>({ key: "list", dir: 1 });
  const listPos = useMemo(() => new Map(board.lists.map((l) => [l.id, l.position])), [board.lists]);
  const values = useMemo(() => {
    const m = new Map<string, string>();
    for (const v of board.fieldValues) m.set(`${v.cardId}:${v.fieldId}`, v.value);
    return m;
  }, [board.fieldValues]);

  const sorted = useMemo(() => {
    const key = (c: Card): string | number => {
      switch (sort.key) {
        case "title": return c.title.toLowerCase();
        case "list": return (listPos.get(c.listId) ?? 0) * 100000 + c.position;
        case "priority": return c.priority;
        case "due": return c.dueDate ?? "9999";
        case "start": return c.startDate ?? "9999";
        case "estimate": return c.estimate;
        case "spent": return c.timeSpent;
        case "updated": return c.updatedAt;
        default: {
          const v = values.get(`${c.id}:${sort.key.slice(1)}`) ?? "";
          const n = Number(v);
          return v !== "" && !Number.isNaN(n) ? n : v.toLowerCase();
        }
      }
    };
    return [...cards].sort((a, b) => {
      const x = key(a), y = key(b);
      return (x < y ? -1 : x > y ? 1 : 0) * sort.dir;
    });
  }, [cards, sort, listPos, values]);

  const edit = (c: Card, patch: Parameters<typeof s.editCard>[1]) => s.editCard(c, patch);

  const Th = ({ k, children, className }: { k: SortKey; children: React.ReactNode; className?: string }) => (
    <th className={cn("whitespace-nowrap px-3 py-2 text-left font-medium", className)}>
      <button className="inline-flex items-center gap-1 hover:text-fg" onClick={() => setSort({ key: k, dir: sort.key === k ? (-sort.dir as 1 | -1) : 1 })}>
        {children}
        {sort.key === k && (sort.dir === 1 ? <ArrowUp size={12} /> : <ArrowDown size={12} />)}
      </button>
    </th>
  );

  if (!board.cards.length)
    return <EmptyState icon={Table2} title="No cards yet" description="Add cards in the board view and they will appear here as rows." />;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <BulkBar />
      <div className="min-h-0 flex-1 overflow-auto">
        <table className="w-full border-separate border-spacing-0 text-[13px]">
          <thead className="sticky top-0 z-10 bg-panel text-xs text-muted">
            <tr className="[&>th]:border-b [&>th]:border-line">
              <th className="w-9 px-3 py-2">{canEdit && <SelectBox ids={sorted.map((c) => c.id)} />}</th>
              <Th k="title" className="min-w-64">Title</Th>
              <Th k="list">Status</Th>
              <Th k="priority">Priority</Th>
              <th className="px-3 py-2 text-left font-medium">Labels</th>
              <th className="px-3 py-2 text-left font-medium">Assignees</th>
              <Th k="start">Start</Th>
              <Th k="due">Due</Th>
              <Th k="estimate">Estimate</Th>
              <Th k="spent">Logged</Th>
              {board.fields.map((f) => (
                <Th key={f.id} k={`f${f.id}`}>{f.name}</Th>
              ))}
            </tr>
          </thead>
          <tbody>
            {sorted.map((c) => {
              const due = dueState(c);
              const sel = s.selected.includes(c.id);
              return (
                <tr
                  key={c.id}
                  className={cn("group [&>td]:border-b [&>td]:border-line hover:bg-hover/60", sel && "bg-hover/80")}
                  onContextMenu={(e) => ctx(e, cardMenuItems(c, board.lists))}
                >
                  <td className="px-3 py-1.5">
                    {canEdit && <input type="checkbox" checked={sel} onChange={() => s.toggleSelected(c.id)} aria-label="Select card" />}
                  </td>
                  <td className="max-w-96 px-3 py-1.5">
                    <button className="flex w-full items-center gap-1.5 text-left" onClick={() => s.set({ openCardId: c.id })}>
                      {c.completed && <CheckCircle2 size={13} className="shrink-0 text-emerald-300/80 light:text-emerald-700" />}
                      <span className={cn("truncate hover:underline", c.completed && "text-muted line-through")}>{c.title}</span>
                    </button>
                  </td>
                  <td className="px-3 py-1.5">
                    <select
                      disabled={!canEdit}
                      value={c.listId}
                      onChange={(e) => s.moveCardTo(c, Number(e.target.value), 1_000_000)}
                      className="max-w-40 rounded bg-transparent py-0.5 text-[12.5px] text-muted outline-none hover:bg-hover"
                    >
                      {board.lists.map((l) => (
                        <option key={l.id} value={l.id}>{l.name}</option>
                      ))}
                    </select>
                  </td>
                  <td className="px-3 py-1.5">
                    <select
                      disabled={!canEdit}
                      value={c.priority}
                      onChange={(e) => edit(c, { priority: Number(e.target.value) })}
                      className={cn("rounded bg-transparent py-0.5 text-[12.5px] outline-none hover:bg-hover", c.priority === 4 ? "text-rose-300 light:text-rose-700" : "text-muted")}
                    >
                      {PRIORITIES.map((p, i) => (
                        <option key={p} value={i}>{p}</option>
                      ))}
                    </select>
                  </td>
                  <td className="px-3 py-1.5"><LabelChips ids={c.labelIds} max={2} /></td>
                  <td className="px-3 py-1.5"><Assignees ids={c.memberIds} /></td>
                  <td className="px-3 py-1.5">
                    <DateCell value={c.startDate} disabled={!canEdit} onChange={(v) => edit(c, { startDate: v })} />
                  </td>
                  <td className="px-3 py-1.5">
                    <DateCell value={c.dueDate} disabled={!canEdit} onChange={(v) => edit(c, { dueDate: v })} className={due ? DUE_STYLES[due] : ""} />
                  </td>
                  <td className="whitespace-nowrap px-3 py-1.5 text-muted">{c.estimate ? formatMinutes(c.estimate) : ""}</td>
                  <td className="whitespace-nowrap px-3 py-1.5 text-muted">{c.timeSpent ? formatMinutes(c.timeSpent) : ""}</td>
                  {board.fields.map((f) => {
                    const v = values.get(`${c.id}:${f.id}`) ?? "";
                    return (
                      <td key={f.id} className="whitespace-nowrap px-3 py-1.5 text-muted">
                        {f.kind === "checkbox" ? (
                          <input
                            type="checkbox"
                            disabled={!canEdit}
                            checked={v === "true"}
                            onChange={async (e) => {
                              await s.run(() => api.setFieldValue(c.id, f.id, e.target.checked ? "true" : ""));
                              s.reloadBoard();
                            }}
                          />
                        ) : (
                          v
                        )}
                      </td>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
        {!sorted.length && <div className="py-10 text-center text-[13px] text-muted">No cards match the filters</div>}
      </div>
    </div>
  );
}

function DateCell({ value, onChange, disabled, className }: { value: string | null; onChange: (v: string) => void; disabled?: boolean; className?: string }) {
  return (
    <input
      type="date"
      disabled={disabled}
      value={value ?? ""}
      onChange={(e) => onChange(e.target.value)}
      className={cn("w-[8.6rem] rounded bg-transparent px-1 py-0.5 text-[12.5px] text-muted outline-none hover:bg-hover", !value && "opacity-40 hover:opacity-100", className)}
    />
  );
}
