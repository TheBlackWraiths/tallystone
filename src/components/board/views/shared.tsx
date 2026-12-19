import { Archive, CheckCircle2, Flag, Tag, Trash2, UserPlus, X, ArrowRight, CalendarDays } from "lucide-react";
import { useMemo } from "react";
import { api, type Action, type Card } from "../../../lib/api";
import { matchesFilters, useCanEdit, useStore } from "../../../lib/store";
import { cn, labelColor, PRIORITIES, swatch } from "../../../lib/utils";
import { AvatarStack, Button, MenuItem, MenuLabel, Popover } from "../../ui";
import { plural, t as tr, tf } from "../../../lib/i18n";

/** Cards on the open board after applying the board filters. Template cards are left out unless asked for: they aren't real work. */
export function useVisibleCards(includeTemplates = false): Card[] {
  const cards = useStore((s) => s.board?.cards);
  const filters = useStore((s) => s.filters);
  return useMemo(() => (cards ?? []).filter((c) => (includeTemplates || !c.isTemplate) && matchesFilters(c, filters)), [cards, filters, includeTemplates]);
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
    // Undoable as one step: the cards are put back the way they were.
    const ok = await s.changeCards(label, sel, () => api.bulkUpdateCards(sel, action));
    if (ok) s.notify(`${label} · ${plural(sel.length, "{n} card", "{n} cards")} · ${tr("Ctrl+Z to undo")}`);
  };
  return (
    <div role="toolbar" aria-label={tr("Bulk actions")} className="flex flex-wrap items-center gap-1.5 border-b border-line bg-panel px-4 py-2">
      <span className="mr-2 text-[13px] font-medium">{tf("{n} selected", { n: sel.length })}</span>
      <Button size="sm" icon={CheckCircle2} onClick={() => apply({ type: "set_complete", value: true }, tr("Completed"))}>{tr("Complete")}</Button>
      <Popover width="w-48" trigger={({ toggle }) => <Button size="sm" icon={Flag} onClick={toggle}>{tr("Priority")}</Button>}>
        {(close) =>
          PRIORITIES.map((p, i) => (
            <MenuItem key={p} onClick={() => { close(); apply({ type: "set_priority", value: i }, `${tr("Priority")}: ${tr(p)}`); }}>{tr(p)}</MenuItem>
          ))
        }
      </Popover>
      <Popover width="w-52" trigger={({ toggle }) => <Button size="sm" icon={ArrowRight} onClick={toggle}>{tr("Move")}</Button>}>
        {(close) =>
          board.lists.map((l) => (
            <MenuItem key={l.id} onClick={() => { close(); apply({ type: "move_to_list", listId: l.id }, tf("Moved to {list}", { list: l.name })); }}>{l.name}</MenuItem>
          ))
        }
      </Popover>
      <Popover width="w-52" trigger={({ toggle }) => <Button size="sm" icon={Tag} onClick={toggle}>{tr("Label")}</Button>}>
        {(close) => (
          <>
            <MenuLabel>{tr("Add label")}</MenuLabel>
            {board.labels.map((l) => (
              <MenuItem key={l.id} onClick={() => { close(); apply({ type: "add_label", labelId: l.id }, tf("Labeled {name}", { name: l.name || l.color })); }}>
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
              <MenuItem key={m.member.id} onClick={() => { close(); apply({ type: "assign_member", memberId: m.member.id }, tf("Assigned {name}", { name: m.member.name })); }}>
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
              <MenuItem key={label} onClick={() => { close(); apply({ type: "set_due_in_days", days: d as number }, `${tr("Due")}: ${tr(String(label))}`); }}>{tr(String(label))}</MenuItem>
            ))}
            <MenuItem onClick={() => { close(); apply({ type: "clear_due" }, tr("Cleared due dates")); }}>{tr("Clear due date")}</MenuItem>
          </>
        )}
      </Popover>
      <Button size="sm" icon={Archive} onClick={() => apply({ type: "archive" }, tr("Archived"))}>{tr("Archive")}</Button>
      <Button
        size="sm"
        variant="danger"
        icon={Trash2}
        onClick={() =>
          s.ask({
            title: tr("Delete cards"),
            message: plural(sel.length, "{n} card will be permanently deleted.", "{n} cards will be permanently deleted."),
            action: tr("Delete"),
            onConfirm: async () => {
              if (await s.runOk(() => api.bulkDeleteCards(sel))) s.set({ selected: [] });
              await s.reloadBoard();
            },
          })
        }
      >
        {tr("Delete")}
      </Button>
      <div className="flex-1" />
      <Button size="sm" variant="ghost" icon={X} onClick={() => s.set({ selected: [] })}>{tr("Clear")}</Button>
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
      aria-label={tr("Select all")}
      checked={all}
      onChange={() => set({ selected: all ? selected.filter((x) => !ids.includes(x)) : [...new Set([...selected, ...ids])] })}
    />
  );
}
