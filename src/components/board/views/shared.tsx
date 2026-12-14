import { Archive, CheckCircle2, Flag, Tag, Trash2, UserPlus, X, ArrowRight, CalendarDays } from "lucide-react";
import { useMemo } from "react";
import { api, type Action, type Card } from "../../../lib/api";
import { matchesFilters, useCanEdit, useStore } from "../../../lib/store";
import { cn, labelColor, PRIORITIES, swatch } from "../../../lib/utils";
import { AvatarStack, Button, MenuItem, MenuLabel, Popover } from "../../ui";
import { t as tr } from "../../../lib/i18n";

/** Cards on the open board after applying the board filters. */
export function useVisibleCards(): Card[] {
  const cards = useStore((s) => s.board?.cards);
  const filters = useStore((s) => s.filters);
  return useMemo(() => (cards ?? []).filter((c) => matchesFilters(c, filters)), [cards, filters]);
}

export function LabelChips({ ids, max = 3 }: { ids: number[]; max?: number }) {
  const labels = useStore((s) => s.board?.labels ?? []);
  const shown = labels.filter((l) => ids.includes(l.id));
  return (
    <span className="inline-flex flex-wrap gap-1">
      {shown.slice(0, max).map((l) => (
        <span key={l.id} className={cn("rounded px-1.5 py-px text-[11px] font-medium", labelColor(l.color).chip)}>
          {l.name || " "}
        </span>
      ))}
      {shown.length > max && <span className="text-[11px] text-subtle">+{shown.length - max}</span>}
    </span>
  );
}

export function Assignees({ ids, size = 20 }: { ids: number[]; size?: number }) {
  const members = useStore((s) => s.board?.members ?? []);
  const list = members.filter((m) => ids.includes(m.member.id)).map((m) => m.member);
  if (!list.length) return null;
  return <AvatarStack members={list} size={size} />;
}

export function ListPill({ listId }: { listId: number }) {
  const list = useStore((s) => s.board?.lists.find((l) => l.id === listId));
  if (!list) return null;
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] text-muted">
      <span className={cn("h-2 w-2 rounded-full", list.color ? swatch(list.color) : "bg-line-strong")} />
      {list.name}
    </span>
  );
}

/** Bulk-edit toolbar for the current selection. */
export function BulkBar() {
  const s = useStore();
  const canEdit = useCanEdit();
  const sel = s.selected;
  const board = s.board;
  if (!sel.length || !board || !canEdit) return null;
  const apply = async (action: Action, label: string) => {
    await s.run(() => api.bulkUpdateCards(sel, action));
    s.notify(`${label} · ${sel.length} card${sel.length === 1 ? "" : "s"}`);
    await s.reloadBoard();
  };
  return (
    <div className="flex flex-wrap items-center gap-1.5 border-b border-line bg-panel px-4 py-2">
      <span className="mr-2 text-[13px] font-medium">{sel.length} selected</span>
      <Button size="sm" icon={CheckCircle2} onClick={() => apply({ type: "set_complete", value: true }, "Completed")}>Complete</Button>
      <Popover width="w-48" trigger={({ toggle }) => <Button size="sm" icon={Flag} onClick={toggle}>{tr("Priority")}</Button>}>
        {(close) =>
          PRIORITIES.map((p, i) => (
            <MenuItem key={p} onClick={() => { close(); apply({ type: "set_priority", value: i }, `Priority ${p}`); }}>{p}</MenuItem>
          ))
        }
      </Popover>
      <Popover width="w-52" trigger={({ toggle }) => <Button size="sm" icon={ArrowRight} onClick={toggle}>{tr("Move")}</Button>}>
        {(close) =>
          board.lists.map((l) => (
            <MenuItem key={l.id} onClick={() => { close(); apply({ type: "move_to_list", listId: l.id }, `Moved to ${l.name}`); }}>{l.name}</MenuItem>
          ))
        }
      </Popover>
      <Popover width="w-52" trigger={({ toggle }) => <Button size="sm" icon={Tag} onClick={toggle}>{tr("Label")}</Button>}>
        {(close) => (
          <>
            <MenuLabel>Add label</MenuLabel>
            {board.labels.map((l) => (
              <MenuItem key={l.id} onClick={() => { close(); apply({ type: "add_label", labelId: l.id }, `Labeled ${l.name}`); }}>
                <span className={cn("mr-2 inline-block h-2 w-2 rounded-full", labelColor(l.color).dot)} />
                {l.name || l.color}
              </MenuItem>
            ))}
          </>
        )}
      </Popover>
      {board.members.length > 0 && (
        <Popover width="w-52" trigger={({ toggle }) => <Button size="sm" icon={UserPlus} onClick={toggle}>{tr("Assign")}</Button>}>
          {(close) =>
            board.members.map((m) => (
              <MenuItem key={m.member.id} onClick={() => { close(); apply({ type: "assign_member", memberId: m.member.id }, `Assigned ${m.member.name}`); }}>
                {m.member.name}
              </MenuItem>
            ))
          }
        </Popover>
      )}
      <Popover width="w-48" trigger={({ toggle }) => <Button size="sm" icon={CalendarDays} onClick={toggle}>{tr("Due")}</Button>}>
        {(close) => (
          <>
            {[[0, "Today"], [1, "Tomorrow"], [7, "In a week"]].map(([d, label]) => (
              <MenuItem key={label} onClick={() => { close(); apply({ type: "set_due_in_days", days: d as number }, `Due ${String(label).toLowerCase()}`); }}>{label}</MenuItem>
            ))}
            <MenuItem onClick={() => { close(); apply({ type: "clear_due" }, "Cleared due dates"); }}>Clear due date</MenuItem>
          </>
        )}
      </Popover>
      <Button size="sm" icon={Archive} onClick={() => apply({ type: "archive" }, "Archived")}>Archive</Button>
      <Button
        size="sm"
        variant="danger"
        icon={Trash2}
        onClick={() =>
          s.ask({
            title: "Delete cards",
            message: `${sel.length} card${sel.length === 1 ? "" : "s"} will be permanently deleted.`,
            action: "Delete",
            onConfirm: async () => {
              await s.run(() => api.bulkDeleteCards(sel));
              s.set({ selected: [] });
              await s.reloadBoard();
            },
          })
        }
      >
        Delete
      </Button>
      <div className="flex-1" />
      <Button size="sm" variant="ghost" icon={X} onClick={() => s.set({ selected: [] })}>Clear</Button>
    </div>
  );
}

export function SelectBox({ ids }: { ids: number[] }) {
  const selected = useStore((s) => s.selected);
  const set = useStore((s) => s.set);
  const all = ids.length > 0 && ids.every((id) => selected.includes(id));
  return (
    <input
      type="checkbox"
      aria-label="Select all"
      checked={all}
      onChange={() => set({ selected: all ? selected.filter((x) => !ids.includes(x)) : [...new Set([...selected, ...ids])] })}
    />
  );
}
