import { CheckCircle2, ChevronDown, ChevronRight, Circle, Plus } from "lucide-react";
import { useState } from "react";
import { api } from "../../../lib/api";
import { useCanEdit, useStore } from "../../../lib/store";
import { cn, DUE_STYLES, dueState, formatDue, swatch } from "../../../lib/utils";
import { useContextMenu } from "../../ui";
import { CardBadges, cardMenuItems, PriorityBars } from "../CardItem";
import { Assignees, BulkBar, LabelChips, SelectBox, useVisibleCards } from "./shared";

export function ListView() {
  const s = useStore();
  const board = s.board!;
  const cards = useVisibleCards(true);
  const canEdit = useCanEdit();
  const ctx = useContextMenu((c) => c.open);
  const [collapsed, setCollapsed] = useState<Set<number>>(new Set());
  const [adding, setAdding] = useState<number | null>(null);
  const [draft, setDraft] = useState("");

  const add = async (listId: number) => {
    const t = draft.trim();
    setDraft("");
    if (!t) return setAdding(null);
    await s.run(() => api.createCard(listId, t));
    s.reloadBoard();
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <BulkBar />
      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
        <div className="mx-auto max-w-5xl space-y-4">
          {board.lists.map((l) => {
            const rows = cards.filter((c) => c.listId === l.id);
            const open = !collapsed.has(l.id);
            return (
              <section key={l.id} className="rounded-xl border border-line bg-panel">
                <header className="flex h-10 items-center gap-2 px-3">
                  {canEdit && <SelectBox ids={rows.map((r) => r.id)} />}
                  <button
                    className="flex flex-1 items-center gap-2 text-left text-[13px] font-semibold"
                    onClick={() => setCollapsed((p) => {
                      const n = new Set(p);
                      if (n.has(l.id)) n.delete(l.id); else n.add(l.id);
                      return n;
                    })}
                  >
                    {open ? <ChevronDown size={14} className="text-muted" /> : <ChevronRight size={14} className="text-muted" />}
                    <span className={cn("h-2 w-2 rounded-full", l.color ? swatch(l.color) : "bg-line-strong")} />
                    {l.name}
                    <span className="text-xs font-normal text-subtle">{rows.length}</span>
                  </button>
                  {canEdit && (
                    <button onClick={() => setAdding(l.id)} className="flex h-7 items-center gap-1 rounded-md px-2 text-xs text-muted hover:bg-hover hover:text-fg">
                      <Plus size={13} /> Add
                    </button>
                  )}
                </header>
                {open && (
                  <div className="border-t border-line">
                    {rows.map((c) => {
                      const due = dueState(c);
                      return (
                        <div
                          key={c.id}
                          onContextMenu={(e) => ctx(e, cardMenuItems(c, board.lists))}
                          className={cn("group flex min-h-10 items-center gap-3 border-b border-line px-3 last:border-b-0 hover:bg-hover/60", s.selected.includes(c.id) && "bg-hover/80")}
                        >
                          {canEdit && <input type="checkbox" aria-label="Select" checked={s.selected.includes(c.id)} onChange={() => s.toggleSelected(c.id)} />}
                          <button
                            disabled={!canEdit}
                            title={c.completed ? "Mark incomplete" : "Mark complete"}
                            onClick={() => s.editCard(c, { completed: !c.completed }, "Toggle complete")}
                            className="text-subtle hover:text-fg"
                          >
                            {c.completed ? <CheckCircle2 size={16} className="text-emerald-300/80 light:text-emerald-700" /> : <Circle size={16} />}
                          </button>
                          <button onClick={() => s.set({ openCardId: c.id })} className="min-w-0 flex-1 py-2 text-left">
                            <div className={cn("truncate text-[13px]", c.completed && "text-muted line-through")}>{c.title}</div>
                            {s.settings.density === "comfortable" && (c.checklistTotal > 0 || c.commentCount > 0 || c.blockedBy > 0) && (
                              <div className="-mt-1"><CardBadges card={{ ...c, dueDate: null, priority: 0 }} compact /></div>
                            )}
                          </button>
                          <LabelChips ids={c.labelIds} max={2} />
                          <PriorityBars level={c.priority} />
                          {c.dueDate && (
                            <span className={cn("whitespace-nowrap rounded px-1.5 py-px text-[11.5px]", due ? DUE_STYLES[due] : "text-muted")}>{formatDue(c.dueDate)}</span>
                          )}
                          <span className="w-16 text-right"><Assignees ids={c.memberIds} /></span>
                        </div>
                      );
                    })}
                    {adding === l.id && (
                      <div className="flex items-center gap-3 px-3 py-2">
                        <Circle size={16} className="text-subtle" />
                        <input
                          autoFocus
                          value={draft}
                          placeholder="Card title… (Enter to add, Esc to close)"
                          onChange={(e) => setDraft(e.target.value)}
                          onBlur={() => !draft.trim() && setAdding(null)}
                          onKeyDown={(e) => {
                            e.stopPropagation();
                            if (e.key === "Enter") add(l.id);
                            if (e.key === "Escape") setAdding(null);
                          }}
                          className="h-7 flex-1 bg-transparent text-[13px] outline-none placeholder:text-subtle"
                        />
                      </div>
                    )}
                    {!rows.length && adding !== l.id && <div className="px-3 py-3 text-xs text-subtle">No cards</div>}
                  </div>
                )}
              </section>
            );
          })}
        </div>
      </div>
    </div>
  );
}
