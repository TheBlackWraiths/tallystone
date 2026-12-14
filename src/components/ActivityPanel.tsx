import { Activity as ActivityIcon, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Activity } from "../lib/api";
import { useStore } from "../lib/store";
import { errMsg, timeAgo } from "../lib/utils";
import { Avatar, EmptyState, IconButton } from "./ui";
import { t as tr } from "../lib/i18n";

export function ActivityItem({ a, onClick }: { a: Activity; onClick?: () => void }) {
  const member = useStore((s) => (a.memberId ? s.members.find((m) => m.id === a.memberId) : undefined));
  return (
    <button
      onClick={onClick}
      disabled={!onClick}
      className="flex w-full gap-2.5 rounded-md px-2 py-2 text-left enabled:hover:bg-hover/60"
    >
      {member ? <Avatar name={member.name} color={member.color} src={member.avatar || undefined} size={20} className="mt-px" /> : <span className="mx-[7px] mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-subtle" />}
      <span className="min-w-0 flex-1">
        <span className="block break-words text-[13px] leading-5 text-fg">
          {member && <span className="font-semibold">{member.name} </span>}
          {a.action}
        </span>
        <span className="text-[11px] text-subtle">{timeAgo(a.createdAt)}</span>
      </span>
    </button>
  );
}

export function ActivityPanel({ boardId }: { boardId: number }) {
  const updatedAt = useStore((s) => s.board?.board.updatedAt);
  const set = useStore((s) => s.set);
  const notify = useStore((s) => s.notify);
  const [items, setItems] = useState<Activity[]>([]);

  useEffect(() => {
    api.listBoardActivity(boardId, 150).then(setItems).catch((e) => notify(errMsg(e)));
  }, [boardId, updatedAt]);

  return (
    <aside className="flex w-80 shrink-0 flex-col border-l border-line bg-panel">
      <div className="flex h-11 items-center justify-between border-b border-line pl-4 pr-2">
        <h3 className="text-[13px] font-semibold">Activity</h3>
        <IconButton icon={X} label={tr("Close")} className="h-7 w-7" onClick={() => set({ activityOpen: false })} />
      </div>
      <div className="flex-1 overflow-y-auto p-2">
        {items.length === 0 ? (
          <EmptyState icon={ActivityIcon} title="No activity yet" description="Changes to lists and cards will show up here." />
        ) : (
          items.map((a) => (
            <ActivityItem key={a.id} a={a} onClick={a.cardId ? () => set({ openCardId: a.cardId }) : undefined} />
          ))
        )}
      </div>
    </aside>
  );
}
