import { ChevronLeft, ChevronRight, Diamond, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { api, type Card } from "../../../lib/api";
import { useCanEdit, useStore } from "../../../lib/store";
import { addDays, cn, dateStr, labelColor, parseDate, todayStr } from "../../../lib/utils";
import { Button, IconButton, useContextMenu } from "../../ui";
import { cardMenuItems } from "../CardItem";
import { useVisibleCards } from "./shared";
import { t as tr } from "../../../lib/i18n";

const DAY_NAMES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

export function CalendarView() {
  const s = useStore();
  const board = s.board!;
  const cards = useVisibleCards();
  const canEdit = useCanEdit();
  const ctx = useContextMenu((c) => c.open);
  const weekStart = s.settings.weekStart;
  const [month, setMonth] = useState(() => {
    const d = new Date();
    return new Date(d.getFullYear(), d.getMonth(), 1);
  });
  const [adding, setAdding] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [dragOver, setDragOver] = useState<string | null>(null);

  const days = useMemo(() => {
    const first = new Date(month);
    const offset = (first.getDay() - weekStart + 7) % 7;
    const start = dateStr(new Date(first.getFullYear(), first.getMonth(), 1 - offset));
    return Array.from({ length: 42 }, (_, i) => addDays(start, i));
  }, [month, weekStart]);

  const byDay = useMemo(() => {
    const m = new Map<string, Card[]>();
    for (const c of cards) if (c.dueDate) m.set(c.dueDate, [...(m.get(c.dueDate) ?? []), c]);
    return m;
  }, [cards]);
  const unscheduled = cards.filter((c) => !c.dueDate && !c.completed);
  const today = todayStr();
  const labels = board.labels;

  const drop = async (day: string, e: React.DragEvent) => {
    e.preventDefault();
    setDragOver(null);
    const id = Number(e.dataTransfer.getData("text/card"));
    const card = board.cards.find((c) => c.id === id);
    if (card && card.dueDate !== day) await s.editCard(card, { dueDate: day }, "Reschedule card");
  };

  const add = async (day: string) => {
    const t = draft.trim();
    setAdding(null);
    setDraft("");
    const list = board.lists.find((l) => !l.isDone) ?? board.lists[0];
    if (!t || !list) return;
    await s.run(() => api.createCard(list.id, t, false, { dueDate: day }));
    s.reloadBoard();
  };

  const chip = (c: Card) => {
    const lbl = labels.find((l) => c.labelIds.includes(l.id));
    return (
      <div
        key={c.id}
        draggable={canEdit}
        onDragStart={(e) => e.dataTransfer.setData("text/card", String(c.id))}
        onClick={() => s.set({ openCardId: c.id })}
        onContextMenu={(e) => ctx(e, cardMenuItems(c, board.lists))}
        title={c.title}
        className={cn(
          "flex cursor-default items-center gap-1.5 truncate rounded-md border border-line-strong/70 bg-card px-1.5 py-0.5 text-[12px] hover:border-subtle",
          c.completed && "text-muted line-through",
          c.dueDate && c.dueDate < today && !c.completed && "border-rose-400/40",
        )}
      >
        {lbl && <span className={cn("h-1.5 w-1.5 shrink-0 rounded-full", labelColor(lbl.color).dot)} />}
        <span className="truncate">{c.title}</span>
      </div>
    );
  };

  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col p-4">
        <div className="mb-3 flex items-center gap-2">
          <h2 className="min-w-40 text-[15px] font-semibold">
            {month.toLocaleDateString(undefined, { month: "long", year: "numeric" })}
          </h2>
          <IconButton icon={ChevronLeft} label={tr("Previous month")} onClick={() => setMonth(new Date(month.getFullYear(), month.getMonth() - 1, 1))} />
          <IconButton icon={ChevronRight} label={tr("Next month")} onClick={() => setMonth(new Date(month.getFullYear(), month.getMonth() + 1, 1))} />
          <Button size="sm" onClick={() => setMonth(new Date(new Date().getFullYear(), new Date().getMonth(), 1))}>Today</Button>
        </div>
        <div className="grid grid-cols-7 border-l border-t border-line text-xs text-muted">
          {Array.from({ length: 7 }, (_, i) => (
            <div key={i} className="border-b border-r border-line bg-panel px-2 py-1.5 font-medium">{DAY_NAMES[(i + weekStart) % 7]}</div>
          ))}
        </div>
        <div className="grid min-h-0 flex-1 auto-rows-fr grid-cols-7 overflow-y-auto border-l border-line">
          {days.map((d) => {
            const inMonth = parseDate(d).getMonth() === month.getMonth();
            const list = byDay.get(d) ?? [];
            const ms = board.milestones.filter((m) => m.dueDate === d);
            return (
              <div
                key={d}
                onDragOver={(e) => {
                  if (!canEdit) return;
                  e.preventDefault();
                  setDragOver(d);
                }}
                onDragLeave={() => setDragOver((x) => (x === d ? null : x))}
                onDrop={(e) => drop(d, e)}
                className={cn(
                  "group flex min-h-24 flex-col gap-1 border-b border-r border-line p-1.5",
                  !inMonth && "bg-panel/40 text-subtle",
                  dragOver === d && "bg-hover",
                )}
              >
                <div className="flex items-center justify-between">
                  <span className={cn("inline-flex h-5 min-w-5 items-center justify-center rounded-full px-1 text-[11px]", d === today && "bg-accent font-semibold text-app")}>
                    {parseDate(d).getDate()}
                  </span>
                  {canEdit && (
                    <button
                      title="Add card"
                      onClick={() => setAdding(d)}
                      className="hidden h-5 w-5 items-center justify-center rounded text-subtle hover:bg-hover hover:text-fg group-hover:flex"
                    >
                      <Plus size={13} />
                    </button>
                  )}
                </div>
                {ms.map((m) => (
                  <div key={m.id} className="flex items-center gap-1 truncate text-[11px] font-medium text-muted" title="Milestone">
                    <Diamond size={10} className={m.completed ? "fill-current" : ""} />
                    {m.name}
                  </div>
                ))}
                {list.slice(0, 4).map(chip)}
                {list.length > 4 && <div className="px-1 text-[11px] text-subtle">+{list.length - 4} more</div>}
                {adding === d && (
                  <input
                    autoFocus
                    value={draft}
                    placeholder="Card title…"
                    onChange={(e) => setDraft(e.target.value)}
                    onBlur={() => add(d)}
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      if (e.key === "Enter") add(d);
                      if (e.key === "Escape") {
                        setDraft("");
                        setAdding(null);
                      }
                    }}
                    className="h-6 w-full rounded border border-line-strong bg-app px-1.5 text-[12px] outline-none"
                  />
                )}
              </div>
            );
          })}
        </div>
      </div>
      <aside className="flex w-60 shrink-0 flex-col border-l border-line bg-panel">
        <div className="border-b border-line px-3 py-2.5 text-xs font-medium text-muted">Unscheduled · {unscheduled.length}</div>
        <div className="flex-1 space-y-1 overflow-y-auto p-2">
          {unscheduled.map(chip)}
          {!unscheduled.length && <p className="px-1 py-4 text-center text-xs text-subtle">Every open card has a due date.</p>}
        </div>
        {canEdit && <p className="border-t border-line px-3 py-2 text-[11px] text-subtle">Drag cards onto a day to schedule them.</p>}
      </aside>
    </div>
  );
}
