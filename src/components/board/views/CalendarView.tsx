import { ChevronLeft, ChevronRight, Diamond, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { api, type Card } from "../../../lib/api";
import { useCanEdit, useStore } from "../../../lib/store";
import { addDays, cn, dateStr, labelColor, parseDate, todayStr } from "../../../lib/utils";
import { Button, IconButton, Popover, useContextMenu } from "../../ui";
import { cardMenuItems } from "../CardItem";
import { useVisibleCards } from "./shared";
import { t as tr, tf, locale } from "../../../lib/i18n";

/** Short weekday name in the chosen language (0 = Sunday). 2023-01-01 was a Sunday. */
const dayName = (i: number) => new Date(2023, 0, 1 + i).toLocaleDateString(locale(), { weekday: "short" });
const daysBetween = (a: string, b: string) => Math.round((parseDate(b).getTime() - parseDate(a).getTime()) / 86_400_000);

export function CalendarView() {
  const s = useStore.getState();
  const board = useStore((x) => x.board)!;
  const cards = useVisibleCards();
  const canEdit = useCanEdit();
  const ctx = useContextMenu((c) => c.open);
  const weekStart = useStore((x) => x.settings.weekStart);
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
    if (!card || card.dueDate === day) return;
    // Keep the start date before the due date: move it along by the same amount (or onto the day).
    let startDate: string | undefined;
    if (card.startDate) {
      const moved = card.dueDate ? addDays(card.startDate, daysBetween(card.dueDate, day)) : card.startDate;
      const next = moved > day ? day : moved;
      if (next !== card.startDate) startDate = next;
    }
    await s.editCard(card, { dueDate: day, ...(startDate ? { startDate } : {}) }, tr("Reschedule card"));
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
        role="button"
        tabIndex={0}
        draggable={canEdit}
        onDragStart={(e) => e.dataTransfer.setData("text/card", String(c.id))}
        onClick={() => s.set({ openCardId: c.id })}
        onKeyDown={(e) => e.key === "Enter" && s.set({ openCardId: c.id })}
        onContextMenu={(e) => ctx(e, cardMenuItems(c, board.lists))}
        title={c.title}
        className={cn(
          "flex cursor-default items-center gap-1.5 truncate rounded-md border border-line-strong/70 bg-card px-1.5 py-0.5 text-[12px] outline-none hover:border-subtle focus-visible:ring-2 focus-visible:ring-accent",
          c.completed && "text-muted line-through",
          c.dueDate && c.dueDate < today && !c.completed && "border-rose-400/40",
        )}
      >
        {lbl && <span role="img" aria-label={tf("Label: {name}", { name: lbl.name || lbl.color })} className={cn("h-1.5 w-1.5 shrink-0 rounded-full", labelColor(lbl.color).dot)} />}
        <span className="truncate">{c.title}</span>
      </div>
    );
  };

  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col p-4">
        <div className="mb-3 flex items-center gap-2">
          <h2 className="min-w-40 text-[15px] font-semibold">
            {month.toLocaleDateString(locale(), { month: "long", year: "numeric" })}
          </h2>
          <IconButton icon={ChevronLeft} label={tr("Previous month")} onClick={() => setMonth(new Date(month.getFullYear(), month.getMonth() - 1, 1))} />
          <IconButton icon={ChevronRight} label={tr("Next month")} onClick={() => setMonth(new Date(month.getFullYear(), month.getMonth() + 1, 1))} />
          <Button size="sm" onClick={() => setMonth(new Date(new Date().getFullYear(), new Date().getMonth(), 1))}>{tr("Today")}</Button>
        </div>
        <div className="grid grid-cols-7 border-l border-t border-line text-xs text-muted">
          {Array.from({ length: 7 }, (_, i) => (
            <div key={i} className="border-b border-r border-line bg-panel px-2 py-1.5 font-medium">{dayName((i + weekStart) % 7)}</div>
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
                      title={tr("Add card")}
                      aria-label={tr("Add card")}
                      onClick={() => setAdding(d)}
                      className="flex h-5 w-5 items-center justify-center rounded text-subtle opacity-0 hover:bg-hover hover:text-fg focus-visible:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100"
                    >
                      <Plus size={13} />
                    </button>
                  )}
                </div>
                {ms.map((m) => (
                  <div key={m.id} className="flex items-center gap-1 truncate text-[11px] font-medium text-muted" title={tr("Milestone")}>
                    <Diamond size={10} className={m.completed ? "fill-current" : ""} />
                    {m.name}
                  </div>
                ))}
                {list.slice(0, 4).map(chip)}
                {list.length > 4 && (
                  <Popover
                    width="w-64"
                    trigger={({ toggle }) => (
                      <button onClick={toggle} className="rounded px-1 text-left text-[11px] text-subtle hover:bg-hover hover:text-fg">
                        {tf("+{n} more", { n: list.length - 4 })}
                      </button>
                    )}
                  >
                    {(close) => (
                      <div className="space-y-1 p-1" onClick={close}>
                        <div className="px-1 pb-1 text-[11px] font-semibold uppercase tracking-wide text-subtle">
                          {parseDate(d).toLocaleDateString(locale(), { weekday: "long", month: "long", day: "numeric" })}
                        </div>
                        {list.map(chip)}
                      </div>
                    )}
                  </Popover>
                )}
                {adding === d && (
                  <input
                    autoFocus
                    value={draft}
                    placeholder={tr("Card title…")}
                    aria-label={tr("Card title…")}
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
        <div className="border-b border-line px-3 py-2.5 text-xs font-medium text-muted">{tr("Unscheduled")} · {unscheduled.length}</div>
        <div className="flex-1 space-y-1 overflow-y-auto p-2">
          {unscheduled.map(chip)}
          {!unscheduled.length && <p className="px-1 py-4 text-center text-xs text-subtle">{tr("Every open card has a due date.")}</p>}
        </div>
        {canEdit && <p className="border-t border-line px-3 py-2 text-[11px] text-subtle">{tr("Drag cards onto a day to schedule them.")}</p>}
      </aside>
    </div>
  );
}
