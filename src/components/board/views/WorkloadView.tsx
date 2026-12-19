import { Users } from "lucide-react";
import { useState } from "react";
import { api, type Card } from "../../../lib/api";
import { useCanEdit, useStore } from "../../../lib/store";
import { cn, formatMinutes, todayStr } from "../../../lib/utils";
import { EmptyState, MemberAvatar, useContextMenu } from "../../ui";
import { CardBadges, cardMenuItems } from "../CardItem";
import { useVisibleCards } from "./shared";
import { t } from "../../../lib/i18n";

/** Open cards grouped by assignee. Drag a card to another person to reassign it. */
export function WorkloadView() {
  const s = useStore();
  const board = s.board!;
  const canEdit = useCanEdit();
  const cards = useVisibleCards().filter((c) => !c.completed);
  const ctx = useContextMenu((c) => c.open);
  const [over, setOver] = useState<number | null>(null);
  const columns = [
    ...board.members.map((m) => ({ id: m.member.id, name: m.member.name, color: m.member.color, role: m.role })),
    { id: 0, name: t("Unassigned"), color: "", role: "" },
  ];

  const drop = async (to: number, e: React.DragEvent) => {
    e.preventDefault();
    setOver(null);
    const [cardId, from] = e.dataTransfer.getData("text/assign").split(":").map(Number);
    if (!cardId || from === to) return;
    const card = board.cards.find((c) => c.id === cardId);
    await s.changeCards(t("Reassign card"), [cardId], async () => {
      if (from) await api.toggleCardMember(cardId, from);
      if (to && !card?.memberIds.includes(to)) await api.toggleCardMember(cardId, to);
    });
  };

  if (!board.members.length)
    return <EmptyState icon={Users} title="No workspace members" description="Add people in workspace settings to plan workload." />;

  return (
    <div className="flex min-h-0 flex-1 gap-3 overflow-x-auto p-4">
      {columns.map((col) => {
        const mine: Card[] = cards.filter((c) => (col.id ? c.memberIds.includes(col.id) : c.memberIds.length === 0));
        const est = mine.reduce((a, c) => a + c.estimate, 0);
        const overdue = mine.filter((c) => c.dueDate && c.dueDate < todayStr()).length;
        return (
          <div
            key={col.id}
            onDragOver={(e) => {
              if (!canEdit) return;
              e.preventDefault();
              setOver(col.id);
            }}
            onDragLeave={() => setOver((o) => (o === col.id ? null : o))}
            onDrop={(e) => drop(col.id, e)}
            className={cn("flex max-h-full w-72 shrink-0 flex-col rounded-xl border bg-panel", over === col.id ? "border-accent" : "border-line")}
          >
            <div className="flex items-center gap-2 border-b border-line px-3 py-2.5">
              {col.id ? <MemberAvatar memberId={col.id} name={col.name} color={col.color} size={24} /> : <span className="h-6 w-6 rounded-full border border-dashed border-line-strong" />}
              <div className="min-w-0 flex-1">
                <div className="truncate text-[13px] font-semibold">{col.name}</div>
                <div className="text-[11px] text-muted">
                  {mine.length} open{est > 0 && ` · ${formatMinutes(est)} est.`}
                  {overdue > 0 && <span className="text-rose-300 light:text-rose-700"> · {overdue} overdue</span>}
                </div>
              </div>
              {col.role && <span className="text-[11px] capitalize text-subtle">{col.role}</span>}
            </div>
            <div className="flex-1 space-y-2 overflow-y-auto p-2">
              {mine.map((c) => (
                <div
                  key={c.id}
                  draggable={canEdit}
                  onDragStart={(e) => e.dataTransfer.setData("text/assign", `${c.id}:${col.id}`)}
                  onClick={() => s.set({ openCardId: c.id })}
                  onContextMenu={(e) => ctx(e, cardMenuItems(c, board.lists))}
                  className="rounded-lg border border-line-strong/70 bg-card px-3 py-2 hover:border-line-strong"
                >
                  <div className="text-[13px] leading-5">{c.title}</div>
                  <div className="mt-0.5 text-[11px] text-subtle">{board.lists.find((l) => l.id === c.listId)?.name}</div>
                  <CardBadges card={c} compact />
                </div>
              ))}
              {!mine.length && <div className="rounded-lg border border-dashed border-line-strong/70 py-5 text-center text-xs text-subtle">Nothing assigned</div>}
            </div>
          </div>
        );
      })}
    </div>
  );
}
