import {
  closestCenter, DndContext, DragOverlay, KeyboardSensor, PointerSensor, pointerWithin, useDraggable, useDroppable, useSensor, useSensors,
  type CollisionDetection, type DragEndEvent,
} from "@dnd-kit/core";
import { sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import { t as tr, tf } from "../../lib/i18n";
import { useDragScroll } from "../../lib/dragScroll";
import { ChevronRight } from "lucide-react";
import { useMemo, useState } from "react";
import { api, type Card } from "../../lib/api";
import { matchesFilters, useCanEdit, useStore } from "../../lib/store";
import { cn, labelColor, PRIORITIES } from "../../lib/utils";
import { Avatar } from "../ui";
import { cardMenuItems, CardView } from "./CardItem";
import { useContextMenu } from "../ui";

interface Lane {
  key: string;
  title: string;
  icon?: React.ReactNode;
  has: (c: Card) => boolean;
}

/** Kanban grouped into horizontal lanes by assignee, priority or label. */
export function SwimlaneView() {
  const data = useStore((s) => s.board)!;
  const filters = useStore((s) => s.filters);
  const canEdit = useCanEdit();
  const changeCards = useStore((s) => s.changeCards);
  const [closed, setClosed] = useState<Set<string>>(new Set());
  const [dragging, setDragging] = useState<Card | null>(null);
  const mode = data.board.swimlanes;
  const cards = useMemo(() => data.cards.filter((c) => matchesFilters(c, filters)), [data.cards, filters]);
  const lists = data.lists;

  const lanes: Lane[] = useMemo(() => {
    if (mode === "priority") {
      return [4, 3, 2, 1, 0].map((p) => ({ key: `p${p}`, title: p ? tf("{level} priority", { level: tr(PRIORITIES[p]) }) : tr("No priority"), has: (c: Card) => c.priority === p }));
    }
    if (mode === "label") {
      return [
        ...data.labels.map((l) => ({
          key: `l${l.id}`,
          title: l.name || tr("Unnamed label"),
          icon: <span className={cn("h-2.5 w-2.5 rounded-full", labelColor(l.color).dot)} />,
          has: (c: Card) => c.labelIds.includes(l.id),
        })),
        { key: "l0", title: tr("No label"), has: (c: Card) => c.labelIds.length === 0 },
      ];
    }
    const people = data.members.map((m) => m.member);
    return [
      ...people.map((m) => ({
        key: `m${m.id}`,
        title: m.name,
        icon: <Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={20} />,
        has: (c: Card) => c.memberIds.includes(m.id),
      })),
      { key: "m0", title: tr("Unassigned"), has: (c: Card) => c.memberIds.length === 0 },
    ];
  }, [mode, data.labels, data.members]);

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: canEdit ? { distance: 5 } : { distance: 100000 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates, keyboardCodes: { start: canEdit ? ["Space"] : [], cancel: ["Escape"], end: ["Space", "Enter"] } }),
  );
  // Keyboard drags have no pointer position, so fall back to the nearest cell.
  const collision: CollisionDetection = (args) => {
    const hits = pointerWithin(args);
    return hits.length ? hits : closestCenter(args);
  };

  const onEnd = async ({ active, over }: DragEndEvent) => {
    setDragging(null);
    if (!over) return;
    const [fromLane, cardId] = String(active.id).slice(1).split("|");
    const [toLane, listId] = String(over.id).slice(1).split("|");
    const card = data.cards.find((c) => c.id === Number(cardId));
    if (!card) return;
    const targetList = Number(listId);
    if (targetList === card.listId && toLane === fromLane) return;
    // One undoable step for the move and the lane change together.
    await changeCards(tr("Move card"), [card.id], async () => {
      if (targetList !== card.listId) await api.moveCard(card.id, targetList, 1_000_000);
      if (toLane === fromLane) return;
      const kind = toLane[0];
      const to = Number(toLane.slice(1));
      const from = Number(fromLane.slice(1));
      if (kind === "p") await api.updateCard(card.id, { priority: to });
      else if (kind === "m") {
        if (from) await api.toggleCardMember(card.id, from);
        if (to && !card.memberIds.includes(to)) await api.toggleCardMember(card.id, to);
      } else if (kind === "l") {
        if (from) await api.toggleCardLabel(card.id, from);
        if (to && !card.labelIds.includes(to)) await api.toggleCardLabel(card.id, to);
      }
    });
  };

  const panRef = useDragScroll<HTMLDivElement>();
  const width = data.board.listWidth;
  return (
    <div ref={panRef} className="min-h-0 flex-1 overflow-auto">
      <DndContext
        sensors={sensors}
        collisionDetection={collision}
        onDragStart={(e) => setDragging(data.cards.find((c) => c.id === Number(String(e.active.id).split("|")[1])) ?? null)}
        onDragEnd={onEnd}
        onDragCancel={() => setDragging(null)}
      >
        <div className="inline-block min-w-full p-4">
          <div className="sticky top-0 z-10 mb-2 flex gap-3 pl-0">
            {lists.map((l) => (
              <div key={l.id} style={{ width }} className="shrink-0 rounded-lg border border-line bg-panel/90 px-3 py-2 text-[13px] font-semibold backdrop-blur">
                {l.name}
                <span className="ml-2 text-xs font-normal text-subtle">{cards.filter((c) => c.listId === l.id).length}</span>
              </div>
            ))}
          </div>
          <div className="stagger space-y-3">
            {lanes.map((lane) => {
              const laneCards = cards.filter(lane.has);
              const open = !closed.has(lane.key);
              return (
                <section key={lane.key} className="rounded-xl border border-line bg-panel/70 backdrop-blur">
                  <button
                    aria-expanded={open}
                    onClick={() => setClosed((s) => {
                      const n = new Set(s);
                      if (n.has(lane.key)) n.delete(lane.key);
                      else n.add(lane.key);
                      return n;
                    })}
                    className="flex w-full items-center gap-2 px-3 py-2 text-left text-[13px] font-medium hover:bg-hover/40"
                  >
                    <ChevronRight size={14} className={cn("text-subtle transition-transform", open && "rotate-90")} />
                    {lane.icon}
                    <span>{lane.title}</span>
                    <span className="text-xs text-subtle">{laneCards.length}</span>
                  </button>
                  {open && (
                    <div className="anim-drop flex gap-3 px-0 pb-3 pl-0">
                      {lists.map((l) => (
                        <Cell key={l.id} id={`z${lane.key}|${l.id}`} width={width}>
                          {laneCards.filter((c) => c.listId === l.id).map((c) => (
                            <DraggableCard key={c.id} id={`d${lane.key}|${c.id}`} card={c} />
                          ))}
                        </Cell>
                      ))}
                    </div>
                  )}
                </section>
              );
            })}
          </div>
        </div>
        <DragOverlay dropAnimation={null}>
          {dragging && (
            <div style={{ width: width - 16 }}>
              <CardView card={dragging} labels={data.labels} overlay />
            </div>
          )}
        </DragOverlay>
      </DndContext>
    </div>
  );
}

function Cell({ id, width, children }: { id: string; width: number; children: React.ReactNode }) {
  const { setNodeRef, isOver } = useDroppable({ id });
  return (
    <div ref={setNodeRef} style={{ width }} className={cn("min-h-12 shrink-0 space-y-2 rounded-lg px-2 py-1 transition-colors first:ml-2", isOver && "bg-accent/10 ring-1 ring-accent/40")}>
      {children}
    </div>
  );
}

function DraggableCard({ id, card }: { id: string; card: Card }) {
  const data = useStore((s) => s.board)!;
  const set = useStore((s) => s.set);
  const ctx = useContextMenu((c) => c.open);
  const { setNodeRef, attributes, listeners, isDragging } = useDraggable({ id });
  return (
    <div
      ref={setNodeRef}
      {...attributes}
      {...listeners}
      className={cn("rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-accent", isDragging && "opacity-30")}
      aria-label={card.title}
      onClick={() => set({ openCardId: card.id })}
      onKeyDown={(e) => {
        if (e.key === "Enter") set({ openCardId: card.id });
        else listeners?.onKeyDown?.(e);
      }}
      onContextMenu={(e) => ctx(e, cardMenuItems(card, data.lists))}
    >
      <CardView card={card} labels={data.labels} />
    </div>
  );
}
