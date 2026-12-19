import {
  closestCorners,
  DndContext,
  DragOverlay,
  KeyboardSensor,
  PointerSensor,
  pointerWithin,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragOverEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import { arrayMove, horizontalListSortingStrategy, SortableContext, sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type Card, type List } from "../../lib/api";
import { matchesFilters, useCanEdit, useIsLight, useStore } from "../../lib/store";
import { BOARD_BACKGROUNDS, BOARD_BACKGROUNDS_LIGHT } from "../../lib/utils";
import { blobUrl, useImage } from "../../lib/images";
import { SwimlaneView } from "./Swimlanes";
import { useDragScroll } from "../../lib/dragScroll";
import { CalendarView } from "./views/CalendarView";
import { DashboardView } from "./views/DashboardView";
import { ListView } from "./views/ListView";
import { TableView } from "./views/TableView";
import { TimelineView } from "./views/TimelineView";
import { WorkloadView } from "./views/WorkloadView";
import { CardView } from "./CardItem";
import { AddListColumn, ListColumn } from "./ListColumn";
import { ActivityPanel } from "../ActivityPanel";
import { BoardToolbar } from "../TopBar";
import { BoardSettings } from "./BoardSettings";
import { t as tr } from "../../lib/i18n";

type Columns = Record<number, number[]>; // listId -> visible card ids

const parse = (id: string | number) => {
  const s = String(id);
  return { kind: s[0] === "l" ? "list" : "card", id: Number(s.slice(1)) } as const;
};

export function BoardView() {
  const data = useStore((s) => s.board)!;
  const view = useStore((s) => s.boardView);
  const activityOpen = useStore((s) => s.activityOpen);
  const boardSettings = useStore((s) => s.boardSettings);
  const light = useIsLight();
  const bg = (light ? BOARD_BACKGROUNDS_LIGHT : BOARD_BACKGROUNDS)[data.board.background] || undefined;
  const wp = data.board.wallpaper;
  const wallpaper = useImage(wp ? () => blobUrl(wp) : null, wp);
  const body =
    view === "table" ? <TableView /> :
    view === "calendar" ? <CalendarView /> :
    view === "timeline" ? <TimelineView /> :
    view === "list" ? <ListView /> :
    view === "dashboard" ? <DashboardView /> :
    view === "workload" ? <WorkloadView /> :
    data.board.swimlanes ? <SwimlaneView /> :
    <KanbanView />;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <BoardToolbar />
      <div
        className="relative flex min-h-0 flex-1"
        style={wallpaper ? { background: `center / cover no-repeat url(${wallpaper})` } : { background: bg }}
      >
        {wallpaper && <div className="anim-fade pointer-events-none absolute inset-0 bg-gradient-to-b from-black/25 to-black/5" />}
        <div className="relative flex min-w-0 flex-1 flex-col">{body}</div>
        {activityOpen && <ActivityPanel boardId={data.board.id} />}
      </div>
      {boardSettings && <BoardSettings />}
    </div>
  );
}

function KanbanView() {
  const data = useStore((s) => s.board)!;
  const canEdit = useCanEdit();
  const filters = useStore((s) => s.filters);
  const run = useStore((s) => s.run);
  const record = useStore((s) => s.record);
  const reloadBoard = useStore((s) => s.reloadBoard);

  const cardsById = useMemo(() => new Map(data.cards.map((c) => [c.id, c])), [data.cards]);
  const visible = useMemo(() => data.cards.filter((c) => matchesFilters(c, filters)), [data.cards, filters]);

  const build = (): { order: number[]; cols: Columns } => {
    const cols: Columns = {};
    for (const l of data.lists) cols[l.id] = [];
    for (const c of visible) cols[c.listId]?.push(c.id);
    return { order: data.lists.map((l) => l.id), cols };
  };

  const [order, setOrder] = useState<number[]>([]);
  const [cols, setCols] = useState<Columns>({});
  const [active, setActive] = useState<{ kind: "list" | "card"; id: number } | null>(null);
  const dragging = useRef(false);

  useEffect(() => {
    if (dragging.current) return;
    const b = build();
    setOrder(b.order);
    setCols(b.cols);
  }, [data, visible]);

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: canEdit ? { distance: 5 } : { distance: 100000 } }),
    // Space picks a focused card or list up, arrows move it, Space drops, Escape cancels.
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
      keyboardCodes: { start: canEdit ? ["Space"] : [], cancel: ["Escape"], end: ["Space", "Enter"] },
    }),
  );

  const findCol = (cardId: number) => {
    for (const k in cols) if (cols[k].includes(cardId)) return Number(k);
    return null;
  };

  const collision: CollisionDetection = (args) => {
    if (active?.kind === "list") {
      return closestCorners({
        ...args,
        droppableContainers: args.droppableContainers.filter((c) => String(c.id).startsWith("l")),
      });
    }
    const within = pointerWithin(args);
    const cardHits = within.filter((c) => String(c.id).startsWith("c"));
    if (cardHits.length) return cardHits;
    if (within.length) return within;
    return closestCorners(args);
  };

  const onStart = (e: DragStartEvent) => {
    dragging.current = true;
    setActive(parse(e.active.id));
  };

  const onOver = ({ active: a, over }: DragOverEvent) => {
    if (!over) return;
    const src = parse(a.id);
    if (src.kind !== "card") return;
    const tgt = parse(over.id);
    const from = findCol(src.id);
    const to = tgt.kind === "list" ? tgt.id : findCol(tgt.id);
    if (from === null || to === null || from === to) return;
    setCols((prev) => {
      const fromIds = prev[from].filter((id) => id !== src.id);
      const toIds = [...prev[to]];
      const overIndex = tgt.kind === "card" ? toIds.indexOf(tgt.id) : toIds.length;
      toIds.splice(overIndex < 0 ? toIds.length : overIndex, 0, src.id);
      return { ...prev, [from]: fromIds, [to]: toIds };
    });
  };

  const finish = async (fn: () => Promise<unknown>) => {
    await run(fn);
    dragging.current = false;
    await reloadBoard();
  };

  const onEnd = ({ active: a, over }: DragEndEvent) => {
    setActive(null);
    const src = parse(a.id);
    if (!over) {
      dragging.current = false;
      const b = build();
      setOrder(b.order);
      setCols(b.cols);
      return;
    }
    const tgt = parse(over.id);

    if (src.kind === "list") {
      const oldIndex = order.indexOf(src.id);
      const newIndex = tgt.kind === "list" ? order.indexOf(tgt.id) : oldIndex;
      if (oldIndex === newIndex || newIndex < 0) {
        dragging.current = false;
        return;
      }
      setOrder(arrayMove(order, oldIndex, newIndex));
      finish(async () => {
        await api.moveList(src.id, newIndex);
        record({ label: tr("Move list"), undo: () => api.moveList(src.id, oldIndex), redo: () => api.moveList(src.id, newIndex) });
      });
      return;
    }

    const col = findCol(src.id);
    if (col === null) {
      dragging.current = false;
      return;
    }
    let ids = cols[col];
    if (tgt.kind === "card" && ids.includes(tgt.id) && tgt.id !== src.id) {
      ids = arrayMove(ids, ids.indexOf(src.id), ids.indexOf(tgt.id));
      setCols((p) => ({ ...p, [col]: ids }));
    }
    // Map visible position to an index in the full (unfiltered) list.
    const full = data.cards.filter((c) => c.listId === col && c.id !== src.id).map((c) => c.id);
    const pos = ids.indexOf(src.id);
    const next = ids[pos + 1];
    const prev = ids[pos - 1];
    let index = full.length;
    if (next !== undefined && full.includes(next)) index = full.indexOf(next);
    else if (prev !== undefined && full.includes(prev)) index = full.indexOf(prev) + 1;

    const card = cardsById.get(src.id)!;
    const originalIndex = data.cards.filter((c) => c.listId === card.listId).findIndex((c) => c.id === card.id);
    if (card.listId === col && originalIndex === index) {
      dragging.current = false;
      return;
    }
    const fromList = card.listId;
    finish(async () => {
      await api.moveCard(src.id, col, index);
      record({
        label: tr("Move card"),
        undo: () => api.moveCard(src.id, fromList, Math.max(0, originalIndex)),
        redo: () => api.moveCard(src.id, col, index),
      });
    });
  };

  const listsById = useMemo(() => new Map(data.lists.map((l) => [l.id, l])), [data.lists]);
  const orderedLists = order.map((id) => listsById.get(id)).filter(Boolean) as List[];
  const totals = useMemo(() => {
    const t: Record<number, number> = {};
    for (const c of data.cards) t[c.listId] = (t[c.listId] ?? 0) + 1;
    return t;
  }, [data.cards]);

  const panRef = useDragScroll<HTMLDivElement>();
  const activeCard: Card | undefined = active?.kind === "card" ? cardsById.get(active.id) : undefined;
  const activeList = active?.kind === "list" ? listsById.get(active.id) : undefined;

  return (
    <div className="flex min-h-0 flex-1">
      <div ref={panRef} className="min-w-0 flex-1 overflow-x-auto overflow-y-hidden">
        <DndContext
          sensors={sensors}
          collisionDetection={collision}
          onDragStart={onStart}
          onDragOver={onOver}
          onDragEnd={onEnd}
          onDragCancel={() => {
            setActive(null);
            dragging.current = false;
            const b = build();
            setOrder(b.order);
            setCols(b.cols);
          }}
        >
          <div className="flex h-full items-start gap-3 p-4">
            <SortableContext items={order.map((id) => `l${id}`)} strategy={horizontalListSortingStrategy}>
              {orderedLists.map((l, i) => (
                <ListColumn
                  key={l.id}
                  list={l}
                  index={i}
                  lists={data.lists}
                  labels={data.labels}
                  totalInList={totals[l.id] ?? 0}
                  cards={(cols[l.id] ?? []).map((id) => cardsById.get(id)).filter(Boolean) as Card[]}
                />
              ))}
            </SortableContext>
            <AddListColumn boardId={data.board.id} />
          </div>
          <DragOverlay dropAnimation={null}>
            {activeCard && (
              <div style={{ width: data.board.listWidth - 16 }}>
                <CardView card={activeCard} labels={data.labels} overlay />
              </div>
            )}
            {activeList && (
              <div className="flex h-11 w-72 items-center rounded-xl border border-subtle bg-panel px-3 text-[13px] font-semibold shadow-xl shadow-black/30">
                {activeList.name}
              </div>
            )}
          </DragOverlay>
        </DndContext>
      </div>
    </div>
  );
}
