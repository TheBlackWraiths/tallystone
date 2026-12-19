import { useSortable, SortableContext, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Archive, ArrowDownUp, ArrowLeft, ArrowRight, CheckCheck, LayoutTemplate, MoreHorizontal, Pencil, Plus, Settings2, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type Card, type Label, type List } from "../../lib/api";
import { useCanEdit, useStore } from "../../lib/store";
import { cn, swatch, SWATCH_NAMES } from "../../lib/utils";
import { Button, Field, IconButton, InlineEdit, Input, MenuItem, Modal, Popover, Toggle, useContextMenu, type CtxItem } from "../ui";
import { SortableCard } from "./CardItem";
import { t as tr, tf } from "../../lib/i18n";

interface Props {
  list: List;
  cards: Card[];
  labels: Label[];
  lists: List[];
  index: number;
  totalInList: number;
}

export function ListColumn({ list, cards, labels, lists, index, totalInList }: Props) {
  const s = useStore.getState();
  const width = useStore((x) => x.board?.board.listWidth ?? 272);
  const composing = useStore((x) => x.composeListId === list.id);
  const newCardPosition = useStore((x) => x.settings.newCardPosition);
  const ctx = useContextMenu((c) => c.open);
  const [renaming, setRenaming] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const canEdit = useCanEdit();
  const { setNodeRef, attributes, listeners, transform, transition, isDragging } = useSortable({
    id: `l${list.id}`,
    data: { type: "list", list },
    disabled: !canEdit,
  });
  const overLimit = list.wipLimit > 0 && totalInList > list.wipLimit;
  const after = async (fn: () => Promise<unknown>) => {
    await s.run(fn);
    s.reloadBoard();
  };

  const move = async (dir: -1 | 1) => {
    await s.run(() => api.moveList(list.id, index + dir));
    s.reloadBoard();
  };
  const remove = () =>
    s.ask({
      title: tr("Delete list"),
      message: tf(totalInList === 1 ? "\"{name}\" and its {n} card will be permanently deleted." : "\"{name}\" and its {n} cards will be permanently deleted.", { name: list.name, n: totalInList }),
      action: tr("Delete list"),
      onConfirm: async () => {
        await s.run(() => api.deleteList(list.id));
        s.reloadBoard();
      },
    });

  const sorts: [string, string][] = [["priority", "Priority"], ["due", "Due date"], ["title", "Title"], ["created", "Newest first"], ["oldest", "Oldest first"]];
  const others = lists.filter((l) => l.id !== list.id);
  /** Every card in this list (including filtered-out ones), so sorting and moving can be undone. */
  const listCardIds = () => (useStore.getState().board?.cards ?? []).filter((c) => c.listId === list.id).map((c) => c.id);
  const menu: CtxItem[] = !canEdit
    ? []
    : [
        { label: tr("Add card"), icon: Plus, onClick: () => s.set({ composeListId: list.id }) },
        { label: tr("Rename"), icon: Pencil, onClick: () => setRenaming(true) },
        { label: tr("List settings…"), icon: Settings2, onClick: () => setSettingsOpen(true), hint: list.wipLimit ? `WIP ${list.wipLimit}` : undefined },
        ...(index > 0 ? [{ label: tr("Move left"), icon: ArrowLeft, onClick: () => move(-1) }] : []),
        ...(index < lists.length - 1 ? [{ label: tr("Move right"), icon: ArrowRight, onClick: () => move(1) }] : []),
        { heading: tr("Sort cards by") },
        ...sorts.map(([by, label]) => ({ label: tr(label), icon: ArrowDownUp, onClick: () => void s.changeCards(tr("Sort list"), listCardIds(), () => api.sortList(list.id, by)) })),
        ...(others.length && totalInList
          ? ([{ heading: tr("Move all cards to") }] as CtxItem[]).concat(
              others.map((o) => ({ label: o.name, icon: ArrowRight, onClick: () => void s.changeCards(tr("Move all cards"), listCardIds(), () => api.moveAllCards(list.id, o.id)) })),
            )
          : []),
        { separator: true },
        { label: tr("Archive list"), icon: Archive, onClick: () => after(() => api.archiveList(list.id, true)) },
        { label: tr("Delete list"), icon: Trash2, danger: true, onClick: remove },
      ];

  return (
    <div
      ref={setNodeRef}
      style={{ transform: CSS.Translate.toString(transform), transition, width }}
      className={cn("flex max-h-full shrink-0 flex-col rounded-xl border bg-panel", overLimit ? "border-rose-400/50" : "border-line", isDragging && "opacity-40")}
    >
      <div
        className="flex h-11 shrink-0 items-center gap-1 pl-3 pr-1.5"
        {...attributes}
        {...listeners}
        onContextMenu={(e) => menu.length && ctx(e, menu)}
        onDoubleClick={() => canEdit && setRenaming(true)}
      >
        {list.color && <span className={cn("h-2 w-2 shrink-0 rounded-full", swatch(list.color))} />}
        {list.isDone && <CheckCheck size={14} className="shrink-0 text-emerald-300/80 light:text-emerald-700" aria-label={tr("Done list")} />}
        <div className="min-w-0 flex-1">
          {renaming ? (
            <InlineEdit
              autoEdit
              value={list.name}
              inputClassName="h-7 text-[13px] font-semibold"
              onSave={async (v) => {
                setRenaming(false);
                await s.run(() => api.renameList(list.id, v));
                s.reloadBoard();
              }}
              onCancel={() => setRenaming(false)}
            />
          ) : (
            <h3 className="truncate text-[13px] font-semibold">{list.name}</h3>
          )}
        </div>
        <span
          className={cn("px-1 text-xs tabular-nums", overLimit ? "font-semibold text-rose-300 light:text-rose-700" : "text-subtle")}
          title={list.wipLimit ? tf("WIP limit {n}", { n: list.wipLimit }) : undefined}
        >
          {cards.length !== totalInList ? `${cards.length}/${totalInList}` : totalInList}
          {list.wipLimit > 0 && ` / ${list.wipLimit}`}
        </span>
        {canEdit && <IconButton
          icon={MoreHorizontal}
          label={tr("List actions")}
          className="h-7 w-7"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
            ctx({ clientX: r.left, clientY: r.bottom + 4, preventDefault: () => {} }, menu);
          }}
        />}
      </div>

      <div className="flex min-h-2 flex-1 flex-col gap-2 overflow-y-auto px-2 pb-2">
        {composing && newCardPosition === "top" && <Composer listId={list.id} top />}
        <SortableContext items={cards.map((c) => `c${c.id}`)} strategy={verticalListSortingStrategy}>
          {cards.map((c) => (
            <SortableCard key={c.id} card={c} labels={labels} lists={lists} disabled={!canEdit} />
          ))}
        </SortableContext>
        {cards.length === 0 && !composing && (
          <div className="rounded-lg border border-dashed border-line-strong/70 py-5 text-center text-xs text-subtle">
            {totalInList > 0 ? tr("No cards match the filters") : tr("Drop cards here")}
          </div>
        )}
        {composing && newCardPosition === "bottom" && <Composer listId={list.id} />}
      </div>

      {settingsOpen && <ListSettings list={list} onClose={() => setSettingsOpen(false)} />}
      {!composing && canEdit && (
        <div className="shrink-0 px-2 pb-2">
          <button
            onClick={() => s.set({ composeListId: list.id })}
            className="flex h-8 w-full items-center gap-2 rounded-md px-2 text-[13px] text-muted transition-colors hover:bg-hover hover:text-fg"
          >
            <Plus size={15} />
            {tr("Add card")}
          </button>
        </div>
      )}
    </div>
  );
}

function Composer({ listId, top }: { listId: number; top?: boolean }) {
  const s = useStore();
  const [title, setTitle] = useState("");
  const ref = useRef<HTMLTextAreaElement>(null);
  useEffect(() => ref.current?.focus(), []);
  const close = () => s.set({ composeListId: null });
  const submit = async () => {
    const t = title.trim();
    if (!t) return close();
    const card = await s.run(() => api.createCard(listId, t, !!top));
    if (card) {
      setTitle("");
      await s.reloadBoard();
      ref.current?.focus();
    }
  };
  return (
    <div className="space-y-2">
      <textarea
        ref={ref}
        value={title}
        rows={2}
        placeholder={tr("Card title…")}
        aria-label={tr("Card title…")}
        onChange={(e) => setTitle(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            submit();
          }
          if (e.key === "Escape") close();
        }}
        onBlur={() => !title.trim() && close()}
        className="w-full resize-none rounded-lg border border-line-strong bg-card px-3 py-2 text-[13px] text-fg placeholder:text-subtle outline-none focus:border-subtle"
      />
      <div className="flex items-center gap-1">
        <Button variant="primary" size="sm" onMouseDown={(e) => e.preventDefault()} onClick={submit}>
          {tr("Add card")}
        </Button>
        <IconButton icon={X} label={tr("Cancel")} className="h-7 w-7" onClick={close} />
        <span className="flex-1" />
        <TemplateMenu listId={listId} top={top} />
      </div>
    </div>
  );
}

/** Create a card from one of this board's template cards. */
function TemplateMenu({ listId, top }: { listId: number; top?: boolean }) {
  const s = useStore();
  const templates = (s.board?.cards ?? []).filter((c) => c.isTemplate);
  return (
    <Popover
      width="w-60"
      align="right"
      trigger={({ toggle }) => (
        <IconButton icon={LayoutTemplate} label={tr("From template")} className="h-7 w-7" onMouseDown={(e) => e.preventDefault()} onClick={toggle} />
      )}
    >
      {(closeP) => (
        <div className="p-1" onMouseDown={(e) => e.preventDefault()}>
          <div className="px-2 pb-1 pt-1.5 text-[11px] font-semibold uppercase tracking-wide text-subtle">{tr("Templates")}</div>
          {templates.length === 0 && (
            <p className="px-2 pb-2 text-xs text-muted">{tr("No templates yet. Open a card and choose “Make template”.")}</p>
          )}
          {templates.map((t) => (
            <MenuItem
              key={t.id}
              icon={LayoutTemplate}
              onClick={async () => {
                closeP();
                const id = await s.run(() => api.createFromTemplate(t.id, listId, !!top));
                if (id) {
                  s.set({ composeListId: null });
                  await s.reloadBoard();
                  s.set({ openCardId: id });
                }
              }}
            >
              <span className="truncate">{t.title}</span>
            </MenuItem>
          ))}
        </div>
      )}
    </Popover>
  );
}

export function AddListColumn({ boardId }: { boardId: number }) {
  const s = useStore();
  const canEdit = useCanEdit();
  const open = s.addListOpen && canEdit;
  const setOpen = (o: boolean) => s.set({ addListOpen: o });
  const [name, setName] = useState("");
  const submit = async () => {
    const n = name.trim();
    if (!n) return setOpen(false);
    const id = await s.run(() => api.createList(boardId, n));
    if (id) {
      setName("");
      s.reloadBoard();
    }
  };
  if (!canEdit) return null;
  if (!open)
    return (
      <button
        onClick={() => setOpen(true)}
        style={{ width: s.board?.board.listWidth ?? 272 }} className="flex h-11 shrink-0 items-center gap-2 rounded-xl border border-dashed border-line-strong px-3 text-[13px] text-muted transition-colors hover:border-subtle hover:text-fg"
      >
        <Plus size={15} />
        {tr("Add list")}
      </button>
    );
  return (
    <div style={{ width: s.board?.board.listWidth ?? 272 }} className="shrink-0 space-y-2 rounded-xl border border-line bg-panel p-2">
      <input
        autoFocus
        value={name}
        placeholder={tr("List name…")}
        aria-label={tr("List name…")}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") submit();
          if (e.key === "Escape") setOpen(false);
        }}
        onBlur={() => !name.trim() && setOpen(false)}
        className="h-8 w-full rounded-md border border-line-strong bg-app px-2.5 text-[13px] outline-none focus:border-subtle"
      />
      <div className="flex items-center gap-1">
        <Button variant="primary" size="sm" onMouseDown={(e) => e.preventDefault()} onClick={submit}>
          {tr("Add list")}
        </Button>
        <IconButton icon={X} label={tr("Cancel")} className="h-7 w-7" onClick={() => setOpen(false)} />
      </div>
    </div>
  );
}

function ListSettings({ list, onClose }: { list: List; onClose: () => void }) {
  const s = useStore();
  const [wip, setWip] = useState(String(list.wipLimit || ""));
  const [color, setColor] = useState(list.color);
  const [isDone, setIsDone] = useState(list.isDone);
  const save = async () => {
    const n = wip.trim() ? Number(wip) : 0;
    if (!Number.isInteger(n) || n < 0) return s.notify(tr("WIP limit must be a whole number"));
    await s.run(() => api.updateList(list.id, n, color, isDone));
    await s.reloadBoard();
    onClose();
  };
  return (
    <Modal
      open
      onClose={onClose}
      title={`${tr("List settings")} · ${list.name}`}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>{tr("Cancel")}</Button>
          <Button variant="primary" onClick={save}>{tr("Save")}</Button>
        </>
      }
    >
      <div className="space-y-4 px-5 py-4" onKeyDown={(e) => e.stopPropagation()} onPointerDown={(e) => e.stopPropagation()}>
        <Field label="Work-in-progress limit" hint="The list is highlighted when it holds more cards than this. Leave empty for no limit.">
          <Input value={wip} inputMode="numeric" placeholder="No limit" onChange={(e) => setWip(e.target.value.replace(/[^0-9]/g, ""))} />
        </Field>
        <Field label="Status color">
          <div className="flex flex-wrap gap-1.5">
            <button onClick={() => setColor("")} className={cn("h-6 rounded-md border px-2 text-[11px]", !color ? "border-fg" : "border-line-strong text-muted")}>None</button>
            {SWATCH_NAMES.map((c) => (
              <button key={c} title={c} onClick={() => setColor(c)} className={cn("h-6 w-6 rounded-md border-2", swatch(c), color === c ? "border-fg" : "border-transparent")} />
            ))}
          </div>
        </Field>
        <div className="flex items-center justify-between gap-4">
          <div>
            <div className="text-[13px] font-medium">Done list</div>
            <div className="text-xs text-muted">Cards moved here are marked complete automatically.</div>
          </div>
          <Toggle checked={isDone} onChange={setIsDone} label="Done list" />
        </div>
      </div>
    </Modal>
  );
}
