import { CalendarPlus, Diamond, GanttChart } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import type { Card } from "../../../lib/api";
import { useCanEdit, useStore } from "../../../lib/store";
import { addDays, cn, daysBetween, labelColor, parseDate, swatch, todayStr } from "../../../lib/utils";
import { EmptyState, Tabs, useContextMenu } from "../../ui";
import { cardMenuItems } from "../CardItem";
import { useVisibleCards } from "./shared";
import { t as tr, locale } from "../../../lib/i18n";

type Drag = { id: number; mode: "move" | "start" | "end"; x0: number; start: string; end: string; dx: number };

export function TimelineView() {
  const s = useStore();
  const board = s.board!;
  const cards = useVisibleCards();
  const canEdit = useCanEdit();
  const ctx = useContextMenu((c) => c.open);
  const [zoom, setZoom] = useState<"day" | "week">("day");
  const dayW = zoom === "day" ? 36 : 14;
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const today = todayStr();

  const span = (c: Card) => {
    const end = c.dueDate ?? c.startDate!;
    const start = c.startDate && c.startDate <= end ? c.startDate : end;
    return { start, end };
  };
  const dated = cards.filter((c) => c.dueDate || c.startDate);
  const undated = cards.filter((c) => !c.dueDate && !c.startDate && !c.completed);

  const range = useMemo(() => {
    let min = addDays(today, -7);
    let max = addDays(today, 42);
    for (const c of dated) {
      const { start, end } = span(c);
      if (start < min) min = addDays(start, -3);
      if (end > max) max = addDays(end, 7);
    }
    for (const m of board.milestones) if (m.dueDate && m.dueDate > max) max = addDays(m.dueDate, 7);
    return { min, days: daysBetween(min, max) + 1 };
  }, [dated, board.milestones, today]);

  const x = (d: string) => daysBetween(range.min, d) * dayW;
  const groups = board.lists.map((l) => ({ list: l, cards: dated.filter((c) => c.listId === l.id) })).filter((g) => g.cards.length);

  const onDown = (e: React.PointerEvent, c: Card, mode: Drag["mode"]) => {
    if (!canEdit || e.button !== 0) return;
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    const { start, end } = span(c);
    const d = { id: c.id, mode, x0: e.clientX, start, end, dx: 0 };
    dragRef.current = d;
    setDrag(d);
  };
  const onMove = (e: React.PointerEvent) => {
    const d = dragRef.current;
    if (!d) return;
    const next = { ...d, dx: Math.round((e.clientX - d.x0) / dayW) };
    dragRef.current = next;
    setDrag(next);
  };
  const preview = (c: Card) => {
    const base = span(c);
    if (!drag || drag.id !== c.id || !drag.dx) return base;
    if (drag.mode === "move") return { start: addDays(base.start, drag.dx), end: addDays(base.end, drag.dx) };
    if (drag.mode === "start") {
      const st = addDays(base.start, drag.dx);
      return { start: st > base.end ? base.end : st, end: base.end };
    }
    const en = addDays(base.end, drag.dx);
    return { start: base.start, end: en < base.start ? base.start : en };
  };
  const onUp = async (c: Card) => {
    const d = dragRef.current;
    dragRef.current = null;
    setDrag(null);
    if (!d) return;
    if (!d.dx) {
      s.set({ openCardId: c.id });
      return;
    }
    const p = (() => {
      const base = { start: d.start, end: d.end };
      if (d.mode === "move") return { start: addDays(base.start, d.dx), end: addDays(base.end, d.dx) };
      if (d.mode === "start") { const st = addDays(base.start, d.dx); return { start: st > base.end ? base.end : st, end: base.end }; }
      const en = addDays(base.end, d.dx);
      return { start: base.start, end: en < base.start ? base.start : en };
    })();
    // Only change the dates the card has (or the edge you dragged): a start-only card stays start-only.
    const patch: { startDate?: string; dueDate?: string } = {};
    if (c.startDate || d.mode === "start") patch.startDate = p.start;
    if (c.dueDate || d.mode === "end") patch.dueDate = p.end;
    await s.editCard(c, patch, tr("Reschedule card"));
  };

  if (!board.cards.length) return <EmptyState icon={GanttChart} title="No cards yet" description="Cards with start and due dates appear on the timeline." />;

  const header = Array.from({ length: range.days }, (_, i) => addDays(range.min, i));

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-3 border-b border-line px-4 py-2">
        <Tabs value={zoom} onChange={setZoom} items={[{ id: "day", label: tr("Days") }, { id: "week", label: tr("Weeks") }]} />
        <span className="text-xs text-muted">Drag bars to reschedule; drag the edges to change start or due dates.</span>
      </div>
      <div className="flex min-h-0 flex-1 overflow-auto" onPointerMove={onMove}>
        <div className="sticky left-0 z-20 w-64 shrink-0 border-r border-line bg-panel">
          <div className="sticky top-0 z-10 h-12 border-b border-line bg-panel" />
          {groups.map((g) => (
            <div key={g.list.id}>
              <div className="flex h-8 items-center gap-2 border-b border-line bg-app/60 px-3 text-xs font-semibold text-muted">
                <span className={cn("h-2 w-2 rounded-full", g.list.color ? swatch(g.list.color) : "bg-line-strong")} />
                {g.list.name}
              </div>
              {g.cards.map((c) => (
                <button
                  key={c.id}
                  onClick={() => s.set({ openCardId: c.id })}
                  className={cn("flex h-9 w-full items-center border-b border-line px-3 text-left text-[13px] hover:bg-hover", c.completed && "text-muted line-through")}
                >
                  <span className="truncate">{c.title}</span>
                </button>
              ))}
            </div>
          ))}
          {undated.length > 0 && (
            <div>
              <div className="flex h-8 items-center border-b border-line bg-app/60 px-3 text-xs font-semibold text-muted">Unscheduled</div>
              {undated.map((c) => (
                <div key={c.id} className="flex h-9 items-center gap-1 border-b border-line px-3 text-[13px]">
                  <span className="min-w-0 flex-1 truncate">{c.title}</span>
                  {canEdit && (
                    <button
                      title="Schedule from today"
                      onClick={() => s.editCard(c, { startDate: today, dueDate: addDays(today, 2) }, tr("Schedule card"))}
                      className="flex h-6 w-6 items-center justify-center rounded text-subtle hover:bg-hover hover:text-fg"
                    >
                      <CalendarPlus size={14} />
                    </button>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
        <div className="relative" style={{ width: range.days * dayW }}>
          <div className="sticky top-0 z-10 flex h-12 border-b border-line bg-panel">
            {header.map((d) => {
              const dt = parseDate(d);
              const first = dt.getDate() === 1 || d === range.min;
              const showDay = zoom === "day" || dt.getDay() === 1;
              return (
                <div key={d} style={{ width: dayW }} className={cn("relative shrink-0 border-r border-line/60 text-center", d === today && "bg-accent/10")}>
                  {first && (
                    <div className="absolute left-1 top-1 whitespace-nowrap text-[11px] font-semibold text-muted">
                      {dt.toLocaleDateString(locale(), { month: "short", year: "numeric" })}
                    </div>
                  )}
                  {showDay && <div className={cn("absolute bottom-1 w-full text-[10px] text-subtle", d === today && "font-semibold text-accent")}>{dt.getDate()}</div>}
                </div>
              );
            })}
          </div>
          {/* grid + markers */}
          <div className="pointer-events-none absolute inset-x-0 bottom-0 top-12">
            {header.map((d) =>
              parseDate(d).getDay() === 0 || parseDate(d).getDay() === 6 ? (
                <div key={d} className="absolute inset-y-0 bg-hover/40" style={{ left: x(d), width: dayW }} />
              ) : null,
            )}
            <div className="absolute inset-y-0 w-px bg-accent" style={{ left: x(today) + dayW / 2 }} />
            {board.milestones.filter((m) => m.dueDate).map((m) => (
              <div key={m.id} className="absolute inset-y-0" style={{ left: x(m.dueDate!) + dayW / 2 }}>
                <div className="absolute inset-y-0 w-px border-l border-dashed border-muted/60" />
                <div className="absolute -left-1.5 top-1 flex items-center gap-1 whitespace-nowrap text-[11px] font-medium text-muted">
                  <Diamond size={11} className={m.completed ? "fill-current" : ""} />
                  {m.name}
                </div>
              </div>
            ))}
          </div>
          {groups.map((g) => (
            <div key={g.list.id}>
              <div className="h-8 border-b border-line" />
              {g.cards.map((c) => {
                const p = preview(c);
                const lbl = board.labels.find((l) => c.labelIds.includes(l.id));
                const width = (daysBetween(p.start, p.end) + 1) * dayW - 4;
                const narrow = width < 90;
                return (
                  <div key={c.id} className="relative h-9 border-b border-line">
                    <div
                      onPointerDown={(e) => onDown(e, c, "move")}
                      onPointerUp={() => onUp(c)}
                      onContextMenu={(e) => ctx(e, cardMenuItems(c, board.lists))}
                      title={`${c.title} · ${p.start} → ${p.end}`}
                      style={{ left: x(p.start) + 2, width }}
                      className={cn(
                        "absolute top-1.5 flex h-6 items-center overflow-hidden rounded-md border px-2 text-[11.5px] font-medium",
                        c.completed ? "border-line-strong bg-hover text-muted" : "border-line-strong bg-card",
                        c.dueDate && c.dueDate < today && !c.completed && "border-rose-400/50",
                        canEdit ? "cursor-grab active:cursor-grabbing" : "cursor-default",
                        drag?.id === c.id && "ring-1 ring-accent",
                      )}
                    >
                      {lbl && <span className={cn("absolute inset-y-0 left-0 w-1", labelColor(lbl.color).dot)} />}
                      {canEdit && <span onPointerDown={(e) => onDown(e, c, "start")} onPointerUp={() => onUp(c)} className="absolute inset-y-0 left-0 w-1.5 cursor-ew-resize" />}
                      {!narrow && <span className="truncate pl-1">{c.title}</span>}
                      {canEdit && <span onPointerDown={(e) => onDown(e, c, "end")} onPointerUp={() => onUp(c)} className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize" />}
                    </div>
                    {narrow && (
                      <span className="pointer-events-none absolute top-2 truncate whitespace-nowrap text-[11.5px] text-muted" style={{ left: x(p.start) + width + 8, maxWidth: 260 }}>
                        {c.title}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          ))}
          {undated.length > 0 && (
            <div>
              <div className="h-8 border-b border-line" />
              {undated.map((c) => <div key={c.id} className="h-9 border-b border-line" />)}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
