import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity as ActivityIcon, AlignLeft, Archive, ArrowRight, Ban, Bold, CalendarDays, CalendarPlus, Check, CheckCircle2,
  Circle, Clock, Code, Copy, CornerDownRight, Diamond, File, Italic, Link2, List as ListIcon, ListChecks, MessageSquare,
  Paperclip, Pencil, Play, Plus, Repeat, Square, SquareStack, Tag, Timer, Trash2, Users, X, Heading, ListTodo, SlidersHorizontal,
  PanelTop, LayoutTemplate, BellRing, SmilePlus,
  ImageIcon,
  ExternalLink,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { api, type CardDetail, type CardPatch, type CardRef, type ChecklistItem, type CustomField, type Label } from "../lib/api";
import { Markdown, toggleTaskLine } from "../lib/markdown";
import { reportTyping, useCanEdit, usePresence, useStore } from "../lib/store";
import {
  cn, DUE_STYLES, dueState, errMsg, formatClock, formatMinutes, formatSize, LABEL_COLORS, labelColor, parseDuration,
  PRIORITIES, RECURRENCES, SWATCH_NAMES, swatch, timeAgo, todayStr, snoozeTimes, formatWhen,
} from "../lib/utils";
import { attachmentUrl, useImage } from "../lib/images";
import { ActivityItem } from "./ActivityPanel";
import { PriorityBars, TypingDots } from "./board/CardItem";
import { Avatar, Button, MemberAvatar, IconButton, Input, MenuItem, MenuSeparator, Popover, Select, Tabs, Textarea, useEscapeLayer, useFocusTrap } from "./ui";
import { AttachmentThumb, ImageViewer } from "./ui/ImageViewer";
import { DateInput } from "./ui/pickers";
import { t as tr, tf, locale } from "../lib/i18n";

export function CardModal() {
  // Actions only: data the modal shows is subscribed to below, so unrelated updates don't re-render it.
  const s = useStore.getState();
  const id = useStore((x) => x.openCardId);
  const board = useStore((x) => x.board);
  const currentMemberId = useStore((x) => x.currentMemberId);
  const canEdit = useCanEdit();
  const [d, setD] = useState<CardDetail | null>(null);
  const box = useRef<HTMLDivElement>(null);
  /** Unsaved description text, so closing or leaving the card can ask first. */
  const dirty = useRef(false);
  /** Index into the card's pictures shown in the full-window viewer. */
  const [viewing, setViewing] = useState<number | null>(null);

  const load = useCallback(async () => {
    if (id === null) return;
    try {
      setD(await api.getCardDetail(id));
    } catch (e) {
      s.notify(errMsg(e));
      s.set({ openCardId: null });
    }
  }, [id]);

  useEffect(() => {
    setD(null);
    load();
  }, [load]);

  // Reload when undo/redo changes data underneath us.
  const hv = useStore((x) => x.historyVersion);
  useEffect(() => {
    if (d) load();
  }, [hv]);

  /** Run `fn` now, or after confirming that an unsaved description can be thrown away. */
  const guard = useCallback((fn: () => void) => {
    if (!dirty.current) return fn();
    useStore.getState().ask({
      title: tr("Discard description changes?"),
      message: tr("You have unsaved changes to this card's description. They will be lost."),
      action: tr("Discard"),
      always: true,
      onConfirm: () => {
        dirty.current = false;
        fn();
      },
    });
  }, []);
  const close = useCallback(() => guard(() => useStore.getState().set({ openCardId: null })), [guard]);
  const goTo = useCallback((cardId: number, boardId?: number) => guard(() => {
    dirty.current = false;
    if (boardId === undefined) useStore.getState().set({ openCardId: cardId });
    else useStore.getState().openCard(cardId, boardId);
  }), [guard]);
  // Escape closes the card unless you're typing in one of its fields.
  useEscapeLayer(id !== null, close, "dialog", true);
  // Focus the card window itself (not the title), so Escape closes it straight away.
  useFocusTrap(box, id !== null && !!d, true);

  if (id === null) return null;

  /** Run a change, then refresh. Resolves to whether it worked. */
  const act = async (fn: () => Promise<unknown>) => {
    const ok = await s.runOk(fn);
    await Promise.all([load(), s.reloadBoard(), s.refreshTimer()]);
    return ok;
  };
  const patch = async (p: CardPatch, label?: string) => {
    if (!d) return;
    await s.editCard(d.card, p, label);
    await load();
  };

  const card = d?.card;
  const labels = board?.labels ?? [];
  const lists = board?.lists ?? [];
  const members = board?.members ?? [];
  const due = card ? dueState(card) : null;
  const milestone = card?.milestoneId ? board?.milestones.find((m) => m.id === card.milestoneId) : undefined;

  return (
    <div
      className="fixed inset-0 z-40 flex items-start justify-center overflow-y-auto bg-overlay px-4 py-[5vh]"
      onMouseDown={(e) => e.target === e.currentTarget && close()}
    >
      <div ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label={card ? tf("Card: {title}", { title: card.title }) : tr("Card")} className="outline-none w-full max-w-4xl rounded-xl border border-line-strong bg-panel shadow-xl shadow-black/25">
        {!card || !d || !board ? (
          <div className="h-64" />
        ) : (
          <>
            <CoverBanner
              cover={card.cover}
              onClick={() => {
                const i = d.attachments.filter((a) => IMAGE_EXT.test(a.name)).findIndex((a) => card.cover === `image:${a.id}`);
                if (i >= 0) setViewing(i);
              }}
            />
            {viewing !== null && (
              <ImageViewer
                images={d.attachments.filter((a) => IMAGE_EXT.test(a.name))}
                start={viewing}
                coverId={card.cover.startsWith("image:") ? Number(card.cover.slice(6)) : null}
                onClose={() => setViewing(null)}
                onOpenFile={(id) => s.run(() => api.openAttachment(id))}
                onMakeCover={canEdit ? (id) => act(() => api.setCardCover(card.id, `image:${id}`)) : undefined}
              />
            )}
            <PresenceBanner boardId={board.board.id} cardId={card.id} />
            <div className="flex items-start gap-3 border-b border-line px-6 pb-4 pt-5">
              <button
                disabled={!canEdit}
                title={tr(card.completed ? "Mark incomplete" : "Mark complete")}
                aria-label={tr(card.completed ? "Mark incomplete" : "Mark complete")}
                onClick={() => patch({ completed: !card.completed }, tr(card.completed ? "Mark incomplete" : "Mark complete"))}
                className="mt-1 text-muted hover:text-fg"
              >
                {card.completed ? <CheckCircle2 size={20} className="text-emerald-300/90 light:text-emerald-700" /> : <Circle size={20} />}
              </button>
              <div className="min-w-0 flex-1">
                <TitleEditor value={card.title} disabled={!canEdit} onSave={(title) => patch({ title }, tr("Rename card"))} />
                <p className="mt-1 text-xs text-muted">
                  {tr("in")} <span className="font-medium text-fg">{board.board.name}</span> / <span className="font-medium text-fg">{d.listName}</span>
                  {card.archived && <span className="ml-2 rounded bg-hover px-1.5 py-0.5">{tr("Archived")}</span>}
                  {!canEdit && <span className="ml-2 rounded bg-hover px-1.5 py-0.5">{tr("View only")}</span>}
                  <CardCode boardId={board.board.id} cardId={card.id} />
                </p>
              </div>
              <TimerButton cardId={card.id} started={card.timerStarted} disabled={!canEdit} onChange={() => Promise.all([load(), s.reloadBoard(), s.refreshTimer()])} />
              <IconButton icon={X} label={tr("Close (Esc)")} onClick={close} />
            </div>

            {/* Viewers can read everything (tabs, attachments, linked cards); only editing controls are disabled. */}
            <div className="contents">
              <div className="flex gap-6 px-6 py-5">
                <div className="min-w-0 flex-1 space-y-6">
                  <div className="flex flex-wrap gap-x-6 gap-y-3">
                    {card.labelIds.length > 0 && (
                      <Meta title={tr("Labels")}>
                        <div className="flex flex-wrap gap-1">
                          {labels.filter((l) => card.labelIds.includes(l.id)).map((l) => (
                            <span key={l.id} className={cn("rounded px-2 py-0.5 text-xs font-medium", labelColor(l.color).chip)}>{l.name || "   "}</span>
                          ))}
                        </div>
                      </Meta>
                    )}
                    {card.memberIds.length > 0 && (
                      <Meta title={tr("Assignees")}>
                        <div className="flex flex-wrap gap-1.5">
                          {members.filter((m) => card.memberIds.includes(m.member.id)).map((m) => (
                            <span key={m.member.id} className="inline-flex items-center gap-1.5 rounded-full bg-hover py-0.5 pl-0.5 pr-2 text-xs">
                              <Avatar name={m.member.name} color={m.member.color} src={m.member.avatar || undefined} size={18} />
                              {m.member.name}
                            </span>
                          ))}
                        </div>
                      </Meta>
                    )}
                    {card.priority > 0 && (
                      <Meta title={tr("Priority")}>
                        <span className="inline-flex items-center gap-1.5 text-[13px]"><PriorityBars level={card.priority} />{PRIORITIES[card.priority]}</span>
                      </Meta>
                    )}
                    {(card.dueDate || card.startDate) && (
                      <Meta title={tr("Dates")}>
                        <span className={cn("rounded px-1.5 py-0.5 text-[13px]", due && DUE_STYLES[due])}>
                          {card.startDate && `${fmtLong(card.startDate)} → `}
                          {card.dueDate ? fmtLong(card.dueDate) : tr("no due date")}
                          {due === "overdue" && ` · ${tr("overdue")}`}
                        </span>
                      </Meta>
                    )}
                    {card.recurrence && (
                      <Meta title={tr("Repeats")}>
                        <span className="inline-flex items-center gap-1 text-[13px]"><Repeat size={13} />{tr(RECURRENCES.find((r) => r[0] === card.recurrence)?.[1] ?? "")}</span>
                      </Meta>
                    )}
                    {milestone && (
                      <Meta title={tr("Milestone")}>
                        <span className="inline-flex items-center gap-1 text-[13px]"><Diamond size={12} />{milestone.name}</span>
                      </Meta>
                    )}
                    {card.blockedBy > 0 && (
                      <Meta title={tr("Status")}>
                        <span className="inline-flex items-center gap-1 rounded bg-rose-400/15 px-1.5 py-0.5 text-[13px] text-rose-300 light:text-rose-700">
                          <Ban size={13} /> {tf("Blocked by {n}", { n: card.blockedBy })}
                        </span>
                      </Meta>
                    )}
                  </div>

                  <Section icon={AlignLeft} title={tr("Description")}>
                    <DescriptionEditor key={card.id} value={card.description} readOnly={!canEdit} dirtyRef={dirty} confirmDiscard={guard} onSave={(description) => patch({ description }, tr("Edit description"))} />
                  </Section>

                  {board.fields.length > 0 && (
                    <Section icon={SlidersHorizontal} title={tr("Custom fields")}>
                      <fieldset disabled={!canEdit} className="grid grid-cols-2 gap-3">
                        {board.fields.map((f) => (
                          <FieldInput
                            key={f.id}
                            field={f}
                            value={board.fieldValues.find((v) => v.cardId === card.id && v.fieldId === f.id)?.value ?? ""}
                            onSave={(v) => act(() => api.setFieldValue(card.id, f.id, v))}
                          />
                        ))}
                      </fieldset>
                    </Section>
                  )}

                  <fieldset disabled={!canEdit} className="contents">
                    <Checklist items={d.checklist} cardId={card.id} act={act} onOpenCard={(cid) => goTo(cid)} />
                  </fieldset>

                  <Relations d={d} act={act} canEdit={canEdit} onOpen={(r) => goTo(r.id, r.boardId)} />

                  <Section
                    icon={Paperclip}
                    title={tr("Attachments")}
                    aside={
                      canEdit && <Button
                        size="sm"
                        variant="ghost"
                        icon={Plus}
                        onClick={async () => {
                          const picked = await openDialog({ multiple: true, directory: false });
                          if (!picked) return;
                          const files = Array.isArray(picked) ? picked : [picked];
                          await act(async () => {
                            for (const f of files) await api.addAttachment(card.id, f);
                          });
                        }}
                      >
                        {tr("Add")}
                      </Button>
                    }
                  >
                    {d.attachments.length === 0 ? (
                      <p className="text-[13px] text-subtle">{tr("No attachments")}</p>
                    ) : (
                      <div className="space-y-1">
                        {d.attachments.map((a) => {
                          const pics = d.attachments.filter((x) => IMAGE_EXT.test(x.name));
                          const pic = pics.findIndex((x) => x.id === a.id);
                          const isCover = card.cover === `image:${a.id}`;
                          const view = () => (pic >= 0 ? setViewing(pic) : s.run(() => api.openAttachment(a.id)));
                          return (
                          <div key={a.id} className="anim-drop group flex items-center gap-3 rounded-md border border-line px-2 py-2 transition-colors hover:bg-hover/50">
                            {pic >= 0 ? (
                              <button type="button" onClick={view} title={tr("View picture")} className="shrink-0 overflow-hidden rounded-md transition-transform hover:scale-[1.04]">
                                <AttachmentThumb id={a.id} className="h-10 w-14" />
                              </button>
                            ) : (
                              <span className="flex h-10 w-14 shrink-0 items-center justify-center rounded-md bg-hover"><File size={16} className="text-muted" /></span>
                            )}
                            <button type="button" className="min-w-0 flex-1 text-left" onClick={view}>
                              <div className="truncate text-[13px] hover:underline">{a.name}</div>
                              <div className="flex items-center gap-1.5 text-[11px] text-subtle">
                                {formatSize(a.size)} · {timeAgo(a.createdAt)}
                                {isCover && <span className="inline-flex items-center gap-1 rounded bg-hover px-1.5 text-muted"><ImageIcon size={10} /> {tr("Cover")}</span>}
                              </div>
                            </button>
                            {pic >= 0 && !isCover && canEdit && (
                              <Button size="sm" variant="ghost" className="opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" onClick={() => act(() => api.setCardCover(card.id, `image:${a.id}`))}>
                                {tr("Make cover")}
                              </Button>
                            )}
                            <IconButton icon={ExternalLink} label={tr("Open file")} className="h-7 w-7 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" size={14} onClick={() => s.run(() => api.openAttachment(a.id))} />
                            {canEdit && (
                              <IconButton
                                icon={Trash2}
                                label={tr("Remove attachment")}
                                className="h-7 w-7 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
                                size={14}
                                onClick={() =>
                                  s.ask({
                                    title: tr("Remove attachment"),
                                    message: tf("\"{name}\" will be removed from this card and deleted from app storage.", { name: a.name }),
                                    action: tr("Remove"),
                                    onConfirm: () => void act(() => api.deleteAttachment(a.id)),
                                  })
                                }
                              />
                            )}
                          </div>
                          );
                        })}
                      </div>
                    )}
                  </Section>

                  <fieldset disabled={!canEdit} className="contents">
                    <TimeSection d={d} act={act} onEstimate={(estimate) => patch({ estimate }, tr("Set estimate"))} />
                  </fieldset>

                  <Discussion d={d} act={act} canEdit={canEdit} />
                </div>

                <fieldset disabled={!canEdit} className="w-52 shrink-0 space-y-5">
                  <SideGroup title={tr("Properties")}>
                    <Popover width="w-52" align="right" trigger={({ toggle }) => <SideButton icon={Tag} onClick={toggle}>{tr("Labels")}</SideButton>}>
                      <LabelPicker
                        boardId={board.board.id}
                        labels={labels}
                        selected={card.labelIds}
                        onToggle={(lid) => act(() => s.toggleCardLabel(card.id, lid))}
                        onChanged={() => Promise.all([load(), s.reloadBoard()])}
                      />
                    </Popover>
                    <Popover width="w-56" align="right" trigger={({ toggle }) => <SideButton icon={Users} onClick={toggle}>{tr("Assignees")}</SideButton>}>
                      {members.length === 0 && <p className="px-2 py-2 text-xs text-muted">{tr("No members in this workspace.")}</p>}
                      {members.map((m) => {
                        const on = card.memberIds.includes(m.member.id);
                        return (
                          <MenuItem key={m.member.id} onClick={() => act(() => s.toggleCardMember(card.id, m.member.id))} hint={on ? <Check size={13} /> : m.role === "viewer" ? tr("viewer") : undefined}>
                            <span className="inline-flex items-center gap-2">
                              <Avatar name={m.member.name} color={m.member.color} src={m.member.avatar || undefined} size={18} />
                              {m.member.name}
                              {m.member.id === currentMemberId && <span className="text-subtle">{tr("(you)")}</span>}
                            </span>
                          </MenuItem>
                        );
                      })}
                    </Popover>
                    <Popover width="w-60" align="right" trigger={({ toggle }) => <SideButton icon={PanelTop} onClick={toggle}>{tr("Cover")}</SideButton>}>
                      {(closeP) => (
                        <CoverPicker
                          cover={card.cover}
                          images={d.attachments.filter((a) => IMAGE_EXT.test(a.name))}
                          onPick={(c) => { closeP(); act(() => api.setCardCover(card.id, c)); }}
                        />
                      )}
                    </Popover>
                    <Popover width="w-44" align="right" trigger={({ toggle }) => <SideButton icon={PriorityIcon} onClick={toggle}>{tr("Priority")}</SideButton>}>
                      {(closeP) =>
                        PRIORITIES.map((p, i) => (
                          <MenuItem key={p} active={card.priority === i} onClick={() => { closeP(); patch({ priority: i }, tr("Set priority")); }} hint={card.priority === i ? <Check size={13} /> : undefined}>
                            <span className="inline-flex items-center gap-2"><span className="inline-flex w-5 justify-center"><PriorityBars level={i} /></span>{tr(p)}</span>
                          </MenuItem>
                        ))
                      }
                    </Popover>
                    <DateField label={tr("Start")} icon={CalendarDays} value={card.startDate} onChange={(v) => patch({ startDate: v }, tr("Set start date"))} />
                    <DateField label={tr("Due")} icon={CalendarDays} value={card.dueDate} onChange={(v) => patch({ dueDate: v }, tr("Set due date"))} />
                    <ReminderField card={card} onChange={(at, repeat) => act(() => api.setCardReminder(card.id, at, repeat))} />
                    <label className="flex h-8 items-center gap-2 rounded-md border border-line-strong bg-card px-2 text-[13px]" title={tr("Repeat")}>
                      <Repeat size={15} className="shrink-0 text-muted" />
                      <select aria-label={tr("Repeat")} value={card.recurrence} onChange={(e) => patch({ recurrence: e.target.value }, tr("Set repeat"))} className="min-w-0 flex-1 bg-transparent text-[13px] outline-none">
                        {RECURRENCES.map(([v, l]) => <option key={v} value={v}>{tr(l)}</option>)}
                      </select>
                    </label>
                    {card.recurrence && !card.dueDate && <p className="px-1 text-[11px] text-subtle">{tr("Next occurrence is scheduled from today when completed.")}</p>}
                    <label className="flex h-8 items-center gap-2 rounded-md border border-line-strong bg-card px-2 text-[13px]" title={tr("Milestone")}>
                      <Diamond size={14} className="shrink-0 text-muted" />
                      <select aria-label={tr("Milestone")} value={card.milestoneId ?? 0} onChange={(e) => patch({ milestoneId: Number(e.target.value) }, tr("Set milestone"))} className="min-w-0 flex-1 bg-transparent text-[13px] outline-none">
                        <option value={0}>{tr("No milestone")}</option>
                        {board.milestones.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
                      </select>
                    </label>
                  </SideGroup>

                  <SideGroup title={tr("Actions")}>
                    <SideButton icon={card.completed ? Circle : CheckCircle2} onClick={() => patch({ completed: !card.completed }, tr(card.completed ? "Mark incomplete" : "Mark complete"))}>
                      {tr(card.completed ? "Mark incomplete" : "Mark complete")}
                    </SideButton>
                    <Popover width="w-48" align="right" trigger={({ toggle }) => <SideButton icon={ArrowRight} onClick={toggle}>{tr("Move")}</SideButton>}>
                      {(closeM) =>
                        lists.map((l) => (
                          <MenuItem key={l.id} active={l.id === card.listId} hint={l.id === card.listId ? tr("current") : undefined}
                            onClick={async () => { closeM(); if (l.id !== card.listId) { await s.moveCardTo(card, l.id, 1_000_000); load(); } }}>
                            {l.name}
                          </MenuItem>
                        ))
                      }
                    </Popover>
                    <SideButton icon={CalendarPlus} onClick={() => act(() => api.planAdd(todayStr(), card.id)).then((ok) => ok && s.notify(tr("Added to today's plan")))}>{tr("Plan for today")}</SideButton>
                    <SideButton icon={Play} onClick={() => guard(() => s.set({ focusOpen: true, openCardId: null, pomodoro: { ...useStore.getState().pomodoro, cardId: card.id } }))}>{tr("Focus mode")}</SideButton>
                    <SideButton
                      icon={Copy}
                      onClick={async () => {
                        const newId = await s.run(() => api.duplicateCard(card.id));
                        await s.reloadBoard();
                        if (newId) {
                          recordDuplicate(card.id, newId);
                          goTo(newId);
                        }
                      }}
                    >
                      {tr("Duplicate")}
                    </SideButton>
                    <SideButton icon={LayoutTemplate} onClick={() => act(() => api.setCardTemplate(card.id, !card.isTemplate)).then((ok) => ok && s.notify(tr(card.isTemplate ? "No longer a template" : "Saved as a template: pick it from “Add card” in any list")))}>
                      {tr(card.isTemplate ? "Stop using as template" : "Make template")}
                    </SideButton>
                    <SideButton icon={Archive} onClick={() => (card.archived ? act(() => api.archiveCard(card.id, false)) : guard(() => { dirty.current = false; s.archiveCard(card); }))}>
                      {tr(card.archived ? "Restore" : "Archive")}
                    </SideButton>
                    <SideButton
                      icon={Trash2}
                      danger
                      onClick={() =>
                        s.ask({
                          title: tr("Delete card"),
                          message: tf("\"{title}\" will be permanently deleted.", { title: card.title }),
                          action: tr("Delete card"),
                          onConfirm: async () => {
                            const ok = await s.runOk(() => api.deleteCard(card.id));
                            if (ok) {
                              dirty.current = false;
                              s.set({ openCardId: null });
                            }
                            s.reloadBoard();
                          },
                        })
                      }
                    >
                      {tr("Delete")}
                    </SideButton>
                  </SideGroup>
                  <p className="px-1 text-[11px] leading-4 text-subtle">
                    {tf("Created {when}", { when: timeAgo(card.createdAt) })}
                    <br />
                    {tf("Updated {when}", { when: timeAgo(card.updatedAt) })}
                    {card.completedAt && card.completed && (<><br />{tf("Completed {when}", { when: timeAgo(card.completedAt) })}</>)}
                  </p>
                </fieldset>
              </div>
            </div>
          </>
        )}
      </div>
    </div>
  );
}

const fmtLong = (d: string) =>
  new Date(d + "T00:00").toLocaleDateString(locale(), { weekday: "short", month: "short", day: "numeric", year: "numeric" });

/** Let Ctrl+Z remove a duplicated card again. */
function recordDuplicate(fromId: number, newId: number) {
  let id = newId;
  useStore.getState().record({
    label: tr("Duplicate card"),
    undo: () => api.deleteCard(id),
    redo: async () => {
      id = await api.duplicateCard(fromId);
    },
  });
}

// ---------- Timer ----------

function TimerButton({ cardId, started, disabled, onChange }: { cardId: number; started: number | null; disabled?: boolean; onChange: () => Promise<unknown> }) {
  const run = useStore((s) => s.run);
  const [, tick] = useState(0);
  useEffect(() => {
    if (!started) return;
    const t = window.setInterval(() => tick((x) => x + 1), 1000);
    return () => window.clearInterval(t);
  }, [started]);
  return (
    <Button
      size="sm"
      disabled={disabled}
      variant={started ? "primary" : "secondary"}
      icon={started ? Square : Timer}
      className={cn("mt-0.5", started && "border-accent text-accent")}
      onClick={async () => {
        await run(() => (started ? api.stopTimer() : api.startTimer(cardId)));
        await onChange();
      }}
      title={tr(started ? "Stop timer" : "Start timer")}
    >
      {started ? formatClock((Date.now() - started) / 1000) : tr("Start timer")}
    </Button>
  );
}

type Act = (fn: () => Promise<unknown>) => Promise<boolean>;

function TimeSection({ d, act, onEstimate }: { d: CardDetail; act: Act; onEstimate: (m: number) => void }) {
  const s = useStore.getState();
  const members = useStore((x) => x.board?.members) ?? [];
  const [manual, setManual] = useState("");
  const [note, setNote] = useState("");
  const [est, setEst] = useState(d.card.estimate ? formatMinutes(d.card.estimate) : "");
  useEffect(() => setEst(d.card.estimate ? formatMinutes(d.card.estimate) : ""), [d.card.estimate]);
  const spent = d.card.timeSpent;
  const commitEst = () => {
    const m = parseDuration(est);
    if (m === null) return s.notify(tr("Use a duration like 1h 30m, 45m or 2h"));
    if (m !== d.card.estimate) onEstimate(m);
  };
  const addManual = async () => {
    const m = parseDuration(manual);
    if (!m) return s.notify(tr("Use a duration like 1h 30m, 45m or 2h"));
    if (!(await act(() => api.addTimeEntry(d.card.id, m, note)))) return;
    setManual("");
    setNote("");
  };
  return (
    <Section icon={Clock} title={tr("Time tracking")} aside={<span className="text-xs text-muted">{d.card.estimate > 0 ? tf("{spent} logged of {estimate}", { spent: formatMinutes(spent), estimate: formatMinutes(d.card.estimate) }) : tf("{spent} logged", { spent: formatMinutes(spent) })}</span>}>
      {d.card.estimate > 0 && (
        <div className="mb-3 h-1.5 overflow-hidden rounded-full bg-hover">
          <div className={cn("h-full rounded-full", spent > d.card.estimate ? "bg-rose-400/70" : "bg-accent")} style={{ width: `${Math.min(100, (spent / d.card.estimate) * 100)}%` }} />
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <label className="flex items-center gap-2 text-xs text-muted">
          {tr("Estimate")}
          <Input value={est} placeholder={tr("e.g. 2h")} className="h-7 w-24" onChange={(e) => setEst(e.target.value)} onBlur={commitEst} onKeyDown={(e) => e.key === "Enter" && commitEst()} />
        </label>
        <span className="mx-1 h-4 w-px bg-line" />
        <Input value={manual} aria-label={tr("Log time")} placeholder={tr("Log time, e.g. 45m")} className="h-7 w-36" onChange={(e) => setManual(e.target.value)} onKeyDown={(e) => e.key === "Enter" && addManual()} />
        <Input value={note} aria-label={tr("Note")} placeholder={tr("Note (optional)")} className="h-7 w-40 flex-1" onChange={(e) => setNote(e.target.value)} onKeyDown={(e) => e.key === "Enter" && addManual()} />
        <Button size="sm" onClick={addManual} disabled={!manual.trim()}>{tr("Log")}</Button>
      </div>
      {d.timeEntries.length > 0 && (
        <div className="mt-3 space-y-0.5">
          {d.timeEntries.slice(0, 8).map((t) => {
            const m = members.find((x) => x.member.id === t.memberId)?.member;
            return (
              <div key={t.id} className="group flex h-7 items-center gap-2 text-xs text-muted">
                {m ? <Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={16} /> : <Clock size={13} />}
                <span className="w-16 tabular-nums text-fg">{t.endedAt ? formatMinutes(Math.round((t.endedAt - t.startedAt) / 60000)) : tr("running")}</span>
                <span className="min-w-0 flex-1 truncate">{t.note}</span>
                <span className="text-subtle">{timeAgo(t.startedAt)}</span>
                {t.endedAt && (
                  <IconButton
                    icon={Trash2}
                    label={tr("Delete entry")}
                    size={12}
                    className="h-6 w-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
                    onClick={() =>
                      s.ask({
                        title: tr("Delete time entry"),
                        message: tf("{time} of logged time will be removed from this card.", { time: formatMinutes(Math.round((t.endedAt! - t.startedAt) / 60000)) }),
                        action: tr("Delete"),
                        onConfirm: () => void act(() => api.deleteTimeEntry(t.id)),
                      })
                    }
                  />
                )}
              </div>
            );
          })}
        </div>
      )}
    </Section>
  );
}

// ---------- Checklist with subtasks ----------

/** Re-create checklist items (with their subtasks) that were deleted, for undo. Returns the new top id. */
async function restoreChecklist(cardId: number, all: ChecklistItem[], root: ChecklistItem, parent: number | null): Promise<number> {
  const id = await api.addChecklistItem(cardId, root.text, parent);
  if (root.done) await api.updateChecklistItem(id, undefined, true);
  for (const c of all.filter((x) => x.parentId === root.id)) await restoreChecklist(cardId, all, c, id);
  return id;
}

function Checklist({ items, cardId, act, onOpenCard }: { items: ChecklistItem[]; cardId: number; act: Act; onOpenCard: (id: number) => void }) {
  const st = useStore.getState();
  const children = useMemo(() => {
    const m = new Map<number | null, ChecklistItem[]>();
    for (const i of items) m.set(i.parentId, [...(m.get(i.parentId) ?? []), i]);
    return m;
  }, [items]);
  const [addingTo, setAddingTo] = useState<number | null>(null);
  const done = items.filter((i) => i.done).length;
  const addItem = async (text: string, parent: number | null) => {
    let id = 0;
    if (await act(async () => { id = await api.addChecklistItem(cardId, text, parent); }))
      st.record({ label: tr("Add item"), undo: () => api.deleteChecklistItem(id), redo: async () => { id = await api.addChecklistItem(cardId, text, parent); } });
  };
  const render = (parent: number | null, depth: number): React.ReactNode =>
    (children.get(parent) ?? []).map((item) => (
      <div key={item.id}>
        <ChecklistRow
          item={item}
          depth={depth}
          onToggle={async () => {
            if (await act(() => api.updateChecklistItem(item.id, undefined, !item.done)))
              st.record({ label: tr("Check item"), undo: () => api.updateChecklistItem(item.id, undefined, item.done), redo: () => api.updateChecklistItem(item.id, undefined, !item.done) });
          }}
          onRename={async (t) => {
            if (await act(() => api.updateChecklistItem(item.id, t)))
              st.record({ label: tr("Rename item"), undo: () => api.updateChecklistItem(item.id, item.text), redo: () => api.updateChecklistItem(item.id, t) });
          }}
          onDelete={() => {
            const subs = items.filter((x) => x.parentId === item.id).length;
            st.ask({
              title: tr("Delete item"),
              message: subs ? tf("\"{text}\" and its subtasks will be deleted.", { text: item.text }) : tf("\"{text}\" will be deleted.", { text: item.text }),
              action: tr("Delete"),
              onConfirm: async () => {
                const snapshot = items;
                let id = item.id;
                if (await act(() => api.deleteChecklistItem(id)))
                  st.record({
                    label: tr("Delete item"),
                    undo: async () => { id = await restoreChecklist(cardId, snapshot, item, item.parentId); },
                    redo: () => api.deleteChecklistItem(id),
                  });
              },
            });
          }}
          onAddSub={() => setAddingTo(item.id)}
          onConvert={async () => {
            let newId: number | undefined;
            await act(async () => {
              newId = await api.convertChecklistItem(item.id);
            });
            if (newId) onOpenCard(newId);
          }}
        />
        {render(item.id, depth + 1)}
        {addingTo === item.id && (
          <div style={{ paddingLeft: (depth + 1) * 22 }}>
            <AddItem autoOpen placeholder={tr("Add a subtask…")} onClose={() => setAddingTo(null)} onAdd={(t) => addItem(t, item.id)} />
          </div>
        )}
      </div>
    ));
  return (
    <Section icon={ListChecks} title={tr("Checklist & subtasks")} aside={items.length > 0 && <span className="text-xs text-muted">{done}/{items.length}</span>}>
      {items.length > 0 && (
        <div className="mb-2 h-1 overflow-hidden rounded-full bg-line">
          <div className="h-full rounded-full bg-accent transition-[width]" style={{ width: `${(done / items.length) * 100}%` }} />
        </div>
      )}
      <div className="space-y-0.5">{render(null, 0)}</div>
      <AddItem onAdd={(t) => addItem(t, null)} />
    </Section>
  );
}

function ChecklistRow({ item, depth, onToggle, onRename, onDelete, onAddSub, onConvert }: {
  item: ChecklistItem; depth: number; onToggle: () => void; onRename: (t: string) => void; onDelete: () => void; onAddSub: () => void; onConvert: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const [v, setV] = useState(item.text);
  useEffect(() => setV(item.text), [item.text]);
  return (
    <div className="group -ml-1 flex min-h-8 items-center gap-2 rounded-md px-1 hover:bg-hover/50" style={{ marginLeft: depth * 22 - 4 }}>
      {depth > 0 && <CornerDownRight size={12} className="-mr-1 shrink-0 text-subtle" />}
      <button
        type="button"
        role="checkbox"
        aria-checked={item.done}
        aria-label={item.text}
        onClick={onToggle}
        className={cn("flex h-4 w-4 shrink-0 items-center justify-center rounded border transition-colors", item.done ? "border-accent bg-accent text-app" : "border-line-strong hover:border-subtle")}
      >
        {item.done && <Check size={11} strokeWidth={3} />}
      </button>
      {editing ? (
        <input
          autoFocus
          value={v}
          onChange={(e) => setV(e.target.value)}
          onBlur={() => {
            setEditing(false);
            if (v.trim() && v.trim() !== item.text) onRename(v.trim());
            else setV(item.text);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            if (e.key === "Escape") {
              e.preventDefault();
              setV(item.text);
              setEditing(false);
            }
          }}
          className="h-7 flex-1 rounded border border-line-strong bg-app px-1.5 text-[13px] outline-none"
        />
      ) : (
        <span onDoubleClick={() => setEditing(true)} className={cn("flex-1 py-1 text-[13px] leading-5", item.done && "text-subtle line-through")}>{item.text}</span>
      )}
      {!editing && (
        <div className="flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
          {depth < 3 && <IconButton icon={Plus} label={tr("Add subtask")} className="h-6 w-6" size={13} onClick={onAddSub} />}
          <IconButton icon={SquareStack} label={tr("Convert to card")} className="h-6 w-6" size={13} onClick={onConvert} />
          <IconButton icon={Pencil} label={tr("Edit")} className="h-6 w-6" size={13} onClick={() => setEditing(true)} />
          <IconButton icon={Trash2} label={tr("Delete")} className="h-6 w-6" size={13} onClick={onDelete} />
        </div>
      )}
    </div>
  );
}

function AddItem({ onAdd, autoOpen, onClose, placeholder = tr("Add an item…") }: { onAdd: (t: string) => Promise<void>; autoOpen?: boolean; onClose?: () => void; placeholder?: string }) {
  const [open, setOpenState] = useState(!!autoOpen);
  const [v, setV] = useState("");
  const setOpen = (o: boolean) => {
    setOpenState(o);
    if (!o) onClose?.();
  };
  if (!open)
    return (
      <Button size="sm" variant="ghost" icon={Plus} className="mt-1 -ml-2" onClick={() => setOpen(true)}>
        {tr("Add item")}
      </Button>
    );
  const submit = async () => {
    if (!v.trim()) return setOpen(false);
    await onAdd(v.trim());
    setV("");
  };
  return (
    <div className="mt-1 flex items-center gap-1.5">
      <Input
        autoFocus
        value={v}
        placeholder={placeholder}
        onChange={(e) => setV(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") submit();
          if (e.key === "Escape") {
            e.preventDefault();
            setOpen(false);
          }
        }}
        onBlur={() => !v.trim() && setOpen(false)}
      />
      <Button size="sm" variant="primary" onMouseDown={(e) => e.preventDefault()} onClick={submit}>{tr("Add")}</Button>
    </div>
  );
}

// ---------- Dependencies & links ----------

function Relations({ d, act, canEdit, onOpen }: { d: CardDetail; act: Act; canEdit: boolean; onOpen: (r: CardRef) => void }) {
  const go = onOpen;
  const Row = ({ r, onRemove }: { r: CardRef; onRemove: () => void }) => (
    <div className="group flex h-8 items-center gap-2 rounded-md px-1 hover:bg-hover/50">
      {r.completed ? <CheckCircle2 size={14} className="shrink-0 text-emerald-300/80 light:text-emerald-700" /> : <Circle size={14} className="shrink-0 text-subtle" />}
      <button type="button" onClick={() => go(r)} className={cn("min-w-0 flex-1 truncate text-left text-[13px] hover:underline", r.completed && "text-muted line-through")}>
        {r.title}
      </button>
      <span className="truncate text-[11px] text-subtle">{r.boardName} / {r.listName}</span>
      {canEdit && <IconButton icon={X} label={tr("Remove")} size={12} className="h-6 w-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" onClick={onRemove} />}
    </div>
  );
  const empty = !d.blockedBy.length && !d.blocking.length && !d.links.length;
  return (
    <Section
      icon={Link2}
      title={tr("Dependencies & links")}
      aside={
        canEdit && (
          <div className="flex gap-1">
            <CardPicker label={tr("Blocked by…")} exclude={d.card.id} onPick={(r) => act(() => api.addDependency(d.card.id, r.id))} />
            <CardPicker label={tr("Link card…")} exclude={d.card.id} onPick={(r) => act(() => api.addCardLink(d.card.id, r.id))} />
          </div>
        )
      }
    >
      {empty && <p className="text-[13px] text-subtle">{tr(canEdit ? "Link related cards on any board, or mark cards this one is waiting on." : "No linked cards")}</p>}
      {d.blockedBy.length > 0 && <SubHead>{tr("Blocked by")}</SubHead>}
      {d.blockedBy.map((r) => <Row key={`b${r.id}`} r={r} onRemove={() => act(() => api.removeDependency(d.card.id, r.id))} />)}
      {d.blocking.length > 0 && <SubHead>{tr("Blocking")}</SubHead>}
      {d.blocking.map((r) => <Row key={`k${r.id}`} r={r} onRemove={() => act(() => api.removeDependency(r.id, d.card.id))} />)}
      {d.links.length > 0 && <SubHead>{tr("Linked")}</SubHead>}
      {d.links.map((r) => <Row key={`l${r.id}`} r={r} onRemove={() => act(() => api.removeCardLink(d.card.id, r.id))} />)}
    </Section>
  );
}

const SubHead = ({ children }: { children: React.ReactNode }) => <div className="mb-0.5 mt-2 text-[11px] font-medium uppercase tracking-wide text-subtle first:mt-0">{children}</div>;

function CardPicker({ label, exclude, onPick }: { label: string; exclude: number; onPick: (r: CardRef) => void }) {
  const [q, setQ] = useState("");
  const [res, setRes] = useState<CardRef[]>([]);
  const run = useStore((s) => s.run);
  useEffect(() => {
    const t = window.setTimeout(() => run(() => api.findCards(q, exclude)).then((r) => r && setRes(r)), 120);
    return () => window.clearTimeout(t);
  }, [q, exclude]);
  return (
    <Popover width="w-80" align="right" trigger={({ toggle }) => <Button size="sm" variant="ghost" icon={Plus} onClick={toggle}>{label}</Button>}>
      {(close) => (
        <div className="space-y-1">
          <Input autoFocus value={q} placeholder={tr("Search cards on any board…")} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.stopPropagation()} />
          <div className="max-h-64 overflow-y-auto">
            {res.map((r) => (
              <MenuItem key={r.id} onClick={() => { close(); onPick(r); }} hint={r.boardName}>{r.title}</MenuItem>
            ))}
            {!res.length && <p className="px-2 py-3 text-xs text-subtle">{tr("No matching cards")}</p>}
          </div>
        </div>
      )}
    </Popover>
  );
}

// ---------- Comments & activity ----------

const QUICK_REACTIONS = ["👍", "❤️", "🎉", "😄", "👀", "🚀", "✅", "🙏"];

function Discussion({ d, act, canEdit }: { d: CardDetail; act: Act; canEdit: boolean }) {
  const s = useStore(useShallow((x) => ({ members: x.members, board: x.board, currentMemberId: x.currentMemberId, ask: x.ask })));
  const [tab, setTab] = useState<"comments" | "activity">("comments");
  const byId = new Map(s.members.map((m) => [m.id, m]));
  // Mention suggestions: people on this board plus everyone in the community for shared boards.
  const members = useMemo(() => {
    const seen = new Map<number, (typeof s.members)[number]>();
    for (const m of s.board?.members.map((x) => x.member) ?? []) seen.set(m.id, m);
    for (const m of s.members) if (m.community) seen.set(m.id, m);
    return [...seen.values()].filter((m) => m.id !== s.currentMemberId);
  }, [s.board, s.members, s.currentMemberId]);
  const [editing, setEditing] = useState<number | null>(null);
  const [editText, setEditText] = useState("");
  const [replyTo, setReplyTo] = useState<number | null>(null);
  const top = d.comments.filter((c) => !c.parentId);
  const replies = (id: number) => d.comments.filter((c) => c.parentId === id).sort((a, b) => a.createdAt - b.createdAt);

  const one = (c: CardDetail["comments"][number], reply: boolean) => {
    const m = c.memberId ? byId.get(c.memberId) : undefined;
    const mine = c.memberId === s.currentMemberId;
    return (
      <div key={c.id} className="group flex gap-2.5">
        {m ? <Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={reply ? 22 : 26} /> : <span className={cn("shrink-0 rounded-full bg-hover", reply ? "h-[22px] w-[22px]" : "h-[26px] w-[26px]")} />}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 text-xs">
            <span className="font-semibold">{m?.name ?? tr("Unknown")}</span>
            <span className="text-subtle">{timeAgo(c.createdAt)}{c.updatedAt !== c.createdAt && ` · ${tr("edited")}`}</span>
            {mine && canEdit && editing !== c.id && (
              <span className="ml-auto flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
                <IconButton icon={Pencil} label={tr("Edit comment")} size={12} className="h-6 w-6" onClick={() => { setEditing(c.id); setEditText(c.body); }} />
                <IconButton icon={Trash2} label={tr("Delete comment")} size={12} className="h-6 w-6"
                  onClick={() => s.ask({ title: tr("Delete comment"), message: tr(reply ? "This reply will be permanently deleted." : "This comment and its replies will be permanently deleted."), action: tr("Delete"), onConfirm: () => void act(() => api.deleteComment(c.id)) })} />
              </span>
            )}
          </div>
          {editing === c.id ? (
            <div className="mt-1 space-y-1.5">
              <Textarea autoFocus rows={3} value={editText} onChange={(e) => setEditText(e.target.value)} onKeyDown={(e) => e.stopPropagation()} />
              <div className="flex gap-1.5">
                <Button size="sm" variant="primary" onClick={async () => { if (await act(() => api.updateComment(c.id, editText))) setEditing(null); }}>{tr("Save")}</Button>
                <Button size="sm" variant="ghost" onClick={() => setEditing(null)}>{tr("Cancel")}</Button>
              </div>
            </div>
          ) : (
            <div className="mt-1 rounded-lg border border-line bg-card px-3 py-2"><Markdown text={c.body} /></div>
          )}
          <div className="mt-1 flex flex-wrap items-center gap-1">
            {c.reactions.map((r) => {
              const me = s.currentMemberId !== null && r.memberIds.includes(s.currentMemberId);
              const who = r.memberIds.map((id) => byId.get(id)?.name ?? tr("Someone")).join(", ");
              return (
                <button
                  key={r.emoji}
                  title={who}
                  disabled={!canEdit}
                  aria-pressed={me}
                  onClick={() => act(() => api.toggleReaction(c.id, r.emoji))}
                  className={cn("anim-pop inline-flex h-6 items-center gap-1 rounded-full border px-2 text-xs tabular-nums transition-colors",
                    me ? "border-accent/60 bg-accent/15 text-fg" : "border-line-strong text-muted hover:bg-hover")}
                >
                  <span>{r.emoji}</span>{r.memberIds.length || 1}
                </button>
              );
            })}
            {canEdit && <Popover
              width="w-auto"
              trigger={({ toggle }) => (
                <button onClick={toggle} title={tr("Add reaction")} aria-label={tr("Add reaction")} className="inline-flex h-6 w-6 items-center justify-center rounded-full text-subtle opacity-0 transition-opacity hover:bg-hover hover:text-fg focus-visible:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100">
                  <SmilePlus size={13} />
                </button>
              )}
            >
              {(close) => (
                <div className="flex gap-0.5 p-1">
                  {QUICK_REACTIONS.map((e) => (
                    <button key={e} onClick={() => { close(); act(() => api.toggleReaction(c.id, e)); }} className="flex h-8 w-8 items-center justify-center rounded-md text-base transition-transform hover:scale-125 hover:bg-hover">
                      {e}
                    </button>
                  ))}
                </div>
              )}
            </Popover>}
            {!reply && canEdit && (
              <button onClick={() => setReplyTo(replyTo === c.id ? null : c.id)} className="inline-flex h-6 items-center gap-1 rounded px-1.5 text-xs text-subtle hover:bg-hover hover:text-fg">
                <CornerDownRight size={12} /> {tr("Reply")}
              </button>
            )}
          </div>
        </div>
      </div>
    );
  };

  return (
    <section>
      <div className="mb-3 flex items-center gap-2">
        <MessageSquare size={15} className="text-muted" />
        <Tabs
          value={tab}
          onChange={setTab}
          items={[
            { id: "comments", label: `${tr("Comments")}${d.comments.length ? ` · ${d.comments.length}` : ""}` },
            { id: "activity", label: tr("Activity"), icon: ActivityIcon },
          ]}
        />
      </div>
      <div className="pl-[23px]">
        {tab === "comments" ? (
          <div className="space-y-4">
            {canEdit && <CommentComposer members={members} onSubmit={(body) => act(() => api.addComment(d.card.id, body))} />}
            {!canEdit && top.length === 0 && <p className="text-[13px] text-subtle">{tr("No comments yet")}</p>}
            {top.map((c) => {
              const rs = replies(c.id);
              return (
                <div key={c.id} className="space-y-2">
                  {one(c, false)}
                  {(rs.length > 0 || replyTo === c.id) && (
                    <div className="ml-[13px] space-y-2.5 border-l-2 border-line pl-5">
                      {rs.map((r) => one(r, true))}
                      {replyTo === c.id && (
                        <div className="anim-drop">
                          <CommentComposer
                            members={members}
                            autoFocus
                            placeholder={tr("Reply… Ctrl+Enter to send")}
                            onSubmit={async (body) => { if (await act(() => api.replyComment(d.card.id, c.id, body))) setReplyTo(null); return true; }}
                          />
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        ) : d.activity.length === 0 ? (
          <p className="text-[13px] text-subtle">{tr("No activity yet")}</p>
        ) : (
          <div className="-mx-2">{d.activity.map((a) => <ActivityItem key={a.id} a={a} />)}</div>
        )}
      </div>
    </section>
  );
}

function CommentComposer({ members, onSubmit, autoFocus, placeholder }: {
  members: { id: number; name: string; color: string; avatar?: string }[];
  onSubmit: (b: string) => Promise<boolean>;
  autoFocus?: boolean;
  placeholder?: string;
}) {
  const [v, setV] = useState("");
  const [focused, setFocused] = useState(!!autoFocus);
  const ref = useRef<HTMLTextAreaElement>(null);
  const caret = ref.current?.selectionStart ?? v.length;
  const m = /@([\p{L}\d]*)$/u.exec(v.slice(0, caret));
  const suggestions = m ? members.filter((x) => x.name.toLowerCase().startsWith(m[1].toLowerCase())).slice(0, 5) : [];
  const insert = (name: string) => {
    if (!m) return;
    const before = v.slice(0, caret - m[0].length);
    const next = `${before}@${name} ${v.slice(caret)}`;
    setV(next);
    requestAnimationFrame(() => {
      ref.current?.focus();
      const pos = before.length + name.length + 2;
      ref.current?.setSelectionRange(pos, pos);
    });
  };
  const submit = async () => {
    if (!v.trim()) return;
    // Keep the text if sending failed, so nothing is lost.
    if (await onSubmit(v.trim())) setV("");
  };
  return (
    <div className="relative">
      <Textarea
        ref={ref}
        rows={focused || v ? 3 : 1}
        value={v}
        autoFocus={autoFocus}
        placeholder={placeholder ?? tr("Write a comment… Use @ to mention someone. Markdown supported.")}
        onFocus={() => setFocused(true)}
        onBlur={() => setTimeout(() => setFocused(false), 150)}
        onChange={(e) => {
          setV(e.target.value);
          reportTyping();
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (suggestions.length && (e.key === "Tab" || e.key === "Enter") && !e.ctrlKey) {
            e.preventDefault();
            insert(suggestions[0].name);
            return;
          }
          if (e.key === "Enter" && e.ctrlKey) submit();
          if (e.key === "Escape") (e.target as HTMLTextAreaElement).blur();
        }}
      />
      {suggestions.length > 0 && focused && (
        <div className="absolute left-0 top-full z-20 mt-1 w-56 rounded-lg border border-line-strong bg-panel p-1 shadow-lg shadow-black/20">
          {suggestions.map((x) => (
            <MenuItem key={x.id} onClick={() => insert(x.name)}>
              <span className="inline-flex items-center gap-2"><Avatar name={x.name} color={x.color} src={x.avatar || undefined} size={18} />{x.name}</span>
            </MenuItem>
          ))}
        </div>
      )}
      {(focused || v) && (
        <div className="mt-1.5 flex items-center gap-2">
          <Button size="sm" variant="primary" onMouseDown={(e) => e.preventDefault()} onClick={submit} disabled={!v.trim()}>{tr("Comment")}</Button>
          <span className="text-[11px] text-subtle">{tr("Ctrl+Enter to send")}</span>
        </div>
      )}
    </div>
  );
}

// ---------- Custom fields ----------

function FieldInput({ field, value, onSave }: { field: CustomField; value: string; onSave: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const commit = () => v !== value && onSave(v);
  return (
    <label className="block">
      <div className="mb-1 text-[11px] font-medium uppercase tracking-wide text-subtle">{field.name}</div>
      {field.kind === "select" ? (
        <Select value={value} onChange={(e) => onSave(e.target.value)} className="w-full">
          <option value="">—</option>
          {field.options.map((o) => <option key={o} value={o}>{o}</option>)}
        </Select>
      ) : field.kind === "checkbox" ? (
        <input type="checkbox" checked={value === "true"} onChange={(e) => onSave(e.target.checked ? "true" : "")} />
      ) : field.kind === "date" ? (
        <DateInput value={value} onChange={onSave} placeholder={tr("No date")} className="w-full" />
      ) : (
        <Input
          value={v}
          inputMode={field.kind === "number" ? "decimal" : undefined}
          placeholder={field.kind === "number" ? "0" : tr("Empty")}
          onChange={(e) => setV(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && commit()}
        />
      )}
    </label>
  );
}

// ---------- Small building blocks ----------

function DateField({ label, icon: Icon, value, onChange }: { label: string; icon: React.ElementType; value: string | null; onChange: (v: string) => void }) {
  return (
    <div className="group/date relative">
      <label className="flex h-8 items-center gap-2 rounded-md border border-line-strong bg-card px-2 text-[13px] focus-within:border-subtle" title={label}>
        <Icon size={15} className="shrink-0 text-muted" />
        <span className="w-8 shrink-0 text-[11px] text-subtle">{label}</span>
        <DateInput bare icon={false} clearable={false} value={value} onChange={onChange} placeholder={tr("None")} className="min-w-0 flex-1 !px-0 text-fg hover:!bg-transparent" aria-label={tf("{label} date", { label })} />
      </label>
      {value && (
        <button title={tf("Clear {label} date", { label: label.toLowerCase() })} aria-label={tf("Clear {label} date", { label: label.toLowerCase() })} onClick={() => onChange("")} className="absolute -right-1.5 -top-1.5 flex h-4 w-4 items-center justify-center rounded-full border border-line-strong bg-panel text-subtle opacity-0 hover:text-fg focus-visible:opacity-100 group-focus-within/date:opacity-100 group-hover/date:opacity-100">
          <X size={10} />
        </button>
      )}
    </div>
  );
}

function PriorityIcon({ size = 15 }: { size?: number; strokeWidth?: number; className?: string }) {
  return (
    <span className="inline-flex items-center justify-center text-muted" style={{ width: size, height: size }}>
      <PriorityBars level={3} />
    </span>
  );
}

function Meta({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div>
      <div className="mb-1.5 text-[11px] font-medium uppercase tracking-wide text-subtle">{title}</div>
      {children}
    </div>
  );
}

function Section({ icon: Icon, title, aside, children }: { icon: React.ElementType; title: string; aside?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section>
      <div className="mb-2 flex items-center gap-2">
        <Icon size={15} className="text-muted" />
        <h4 className="flex-1 text-[13px] font-semibold">{title}</h4>
        {aside}
      </div>
      <div className="pl-[23px]">{children}</div>
    </section>
  );
}

const REMIND_REPEATS: [string, string][] = [["", "Once"], ["daily", "Every day"], ["weekdays", "Weekdays"], ["weekly", "Every week"], ["monthly", "Every month"]];

const toLocalInput = (ms: number) => {
  const d = new Date(ms);
  d.setMinutes(d.getMinutes() - d.getTimezoneOffset());
  return d.toISOString().slice(0, 16);
};

function ReminderField({ card, onChange }: { card: { remindAt: number | null; remindRepeat: string }; onChange: (at: number | null, repeat: string) => void }) {
  const [custom, setCustom] = useState(card.remindAt ? toLocalInput(card.remindAt) : "");
  return (
    <Popover
      width="w-64"
      align="right"
      trigger={({ toggle }) => (
        <button onClick={toggle} className={cn("flex h-8 w-full items-center gap-2 rounded-md border border-line-strong bg-card px-2 text-left text-[13px] hover:bg-hover", card.remindAt && "text-accent")}>
          <BellRing size={15} className="shrink-0" />
          <span className="min-w-0 flex-1 truncate">{card.remindAt ? formatWhen(card.remindAt) : <span className="text-muted">{tr("Remind me")}</span>}</span>
          {card.remindRepeat && <Repeat size={12} className="shrink-0 text-muted" />}
        </button>
      )}
    >
      {(close) => (
        <div className="space-y-2 p-2">
          <div className="text-[11px] font-semibold uppercase tracking-wide text-subtle">{tr("Remind me")}</div>
          {snoozeTimes().map(([label, t]) => (
            <MenuItem key={label} onClick={() => { close(); onChange(t, card.remindRepeat); }} hint={<span className="text-[11px]">{formatWhen(t)}</span>}>{label}</MenuItem>
          ))}
          <MenuSeparator />
          <DateInput time value={custom} onChange={setCustom} placeholder={tr("Pick a date and time")} className="w-full bg-card" />
          <Select value={card.remindRepeat} onChange={(e) => card.remindAt && onChange(card.remindAt, e.target.value)} className="w-full" disabled={!card.remindAt}>
            {REMIND_REPEATS.map(([v, l]) => <option key={v} value={v}>{tr(l)}</option>)}
          </Select>
          <div className="flex gap-1.5">
            <Button size="sm" variant="primary" className="flex-1" disabled={!custom} onClick={() => { close(); onChange(new Date(custom).getTime(), card.remindRepeat); }}>{tr("Set")}</Button>
            {card.remindAt && <Button size="sm" variant="ghost" onClick={() => { close(); onChange(null, ""); }}>{tr("Clear")}</Button>}
          </div>
        </div>
      )}
    </Popover>
  );
}

/** Same list as the app uses to pick a card's cover (commands/board.rs IMAGE_EXT). */
const IMAGE_EXT = /\.(png|jpe?g|gif|webp|bmp)$/i;

function CoverBanner({ cover, onClick }: { cover: string; onClick: () => void }) {
  const img = cover.startsWith("image:") ? Number(cover.slice(6)) : null;
  const src = useImage(img ? () => attachmentUrl(img) : null, cover);
  if (!cover || cover.startsWith("image-uid:")) return null;
  // Like Trello: the whole picture, centred on a dark band; click to view it full size.
  if (img)
    return src ? (
      <button type="button" onClick={onClick} title={tr("View picture")} className="group relative flex h-48 w-full items-center justify-center overflow-hidden rounded-t-xl bg-black/30">
        <img src={src} alt="" aria-hidden className="absolute inset-0 h-full w-full scale-110 object-cover opacity-30 blur-2xl" />
        <img src={src} alt="" className="anim-fade relative h-full w-auto max-w-full object-contain transition-transform duration-300 group-hover:scale-[1.03]" />
      </button>
    ) : (
      <div className="shimmer h-48 w-full rounded-t-xl" />
    );
  return <div className={cn("h-16 w-full rounded-t-xl", swatch(cover))} />;
}

function CoverThumb({ id, active, onClick }: { id: number; active: boolean; onClick: () => void }) {
  const src = useImage(() => attachmentUrl(id), `a${id}`);
  return (
    <button onClick={onClick} className={cn("h-12 overflow-hidden rounded-md border-2", active ? "border-fg" : "border-transparent hover:border-line-strong")}>
      {src ? <img src={src} alt="" className="h-full w-full object-cover" /> : <div className="shimmer h-full w-full" />}
    </button>
  );
}

function CoverPicker({ cover, images, onPick }: { cover: string; images: { id: number; name: string }[]; onPick: (c: string) => void }) {
  return (
    <div className="space-y-2.5 p-2">
      <div className="text-[11px] font-semibold uppercase tracking-wide text-subtle">{tr("Color")}</div>
      <div className="grid grid-cols-4 gap-1.5">
        {SWATCH_NAMES.map((c) => (
          <button key={c} title={c} onClick={() => onPick(c)} className={cn("h-8 rounded-md border-2", swatch(c), cover === c ? "border-fg" : "border-transparent")} />
        ))}
      </div>
      <div className="text-[11px] font-semibold uppercase tracking-wide text-subtle">{tr("Image")}</div>
      {images.length === 0 ? (
        <p className="text-xs text-muted">{tr("Attach a picture to this card to use it as the cover.")}</p>
      ) : (
        <div className="grid grid-cols-3 gap-1.5">
          {images.map((a) => <CoverThumb key={a.id} id={a.id} active={cover === `image:${a.id}`} onClick={() => onPick(`image:${a.id}`)} />)}
        </div>
      )}
      {cover && <Button size="sm" variant="ghost" className="w-full" onClick={() => onPick("")}>{tr("Remove cover")}</Button>}
    </div>
  );
}

function SideGroup({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div>
      <div className="mb-1.5 px-1 text-[11px] font-medium uppercase tracking-wide text-subtle">{title}</div>
      <div className="space-y-1">{children}</div>
    </div>
  );
}

function SideButton({ icon: Icon, children, onClick, danger }: { icon: React.ElementType; children: React.ReactNode; onClick: () => void; danger?: boolean }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "flex h-8 w-full items-center gap-2 rounded-md border border-line-strong bg-card px-2 text-[13px] transition-colors outline-none focus-visible:ring-2 focus-visible:ring-line-strong disabled:opacity-40",
        danger ? "text-rose-300 light:text-rose-700 hover:bg-rose-500/10" : "text-fg hover:bg-hover",
      )}
    >
      <Icon size={15} className={danger ? "" : "text-muted"} />
      {children}
    </button>
  );
}

function TitleEditor({ value, onSave, disabled }: { value: string; onSave: (v: string) => void; disabled?: boolean }) {
  const [v, setV] = useState(value);
  const ref = useRef<HTMLTextAreaElement>(null);
  useEffect(() => setV(value), [value]);
  useEffect(() => {
    const el = ref.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = el.scrollHeight + "px";
    }
  }, [v]);
  const commit = () => {
    const t = v.trim();
    if (t && t !== value) onSave(t);
    else setV(value);
  };
  return (
    <textarea
      ref={ref}
      rows={1}
      value={v}
      readOnly={disabled}
      onChange={(e) => setV(e.target.value.replace(/\n/g, ""))}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          (e.target as HTMLTextAreaElement).blur();
        }
        if (e.key === "Escape") {
          e.preventDefault();
          setV(value);
          (e.target as HTMLTextAreaElement).blur();
        }
      }}
      className="-mx-1.5 w-[calc(100%+12px)] resize-none overflow-hidden rounded-md border border-transparent bg-transparent px-1.5 py-0.5 text-lg font-semibold leading-7 text-fg outline-none hover:border-line focus:border-line-strong focus:bg-app"
    />
  );
}

const TOOLBAR: { icon: React.ElementType; label: string; wrap: [string, string]; line?: boolean }[] = [
  { icon: Heading, label: "Heading", wrap: ["## ", ""], line: true },
  { icon: Bold, label: "Bold", wrap: ["**", "**"] },
  { icon: Italic, label: "Italic", wrap: ["*", "*"] },
  { icon: Code, label: "Code", wrap: ["`", "`"] },
  { icon: Link2, label: "Link", wrap: ["[", "](https://)"] },
  { icon: ListIcon, label: "Bulleted list", wrap: ["- ", ""], line: true },
  { icon: ListTodo, label: "Task list", wrap: ["- [ ] ", ""], line: true },
];

function PresenceBanner({ boardId, cardId }: { boardId: number; cardId: number }) {
  const others = usePresence(boardId, cardId);
  if (!others.length) return null;
  const typing = others.filter((o) => o.typing);
  const names = (list: typeof others) => list.map((o) => o.name).join(", ");
  return (
    <div className="anim-drop flex items-center gap-2 border-b border-line bg-accent/10 px-6 py-2 text-xs">
      <span className="flex -space-x-1">{others.slice(0, 3).map((o) => <MemberAvatar key={o.uid} memberId={o.memberId} name={o.name} size={18} />)}</span>
      {typing.length ? (
        <span className="inline-flex items-center gap-1.5"><b>{names(typing)}</b> {tr(typing.length === 1 ? "is typing here" : "are typing here")} <TypingDots /></span>
      ) : (
        <span><b>{names(others)}</b> {tr(others.length === 1 ? "has this card open. Edits sync instantly, so coordinate before both changing the description." : "have this card open. Edits sync instantly, so coordinate before both changing the description.")}</span>
      )}
    </div>
  );
}

function DescriptionEditor({ value, onSave, readOnly, dirtyRef, confirmDiscard }: {
  value: string;
  onSave: (v: string) => void;
  readOnly?: boolean;
  /** Set while there's unsaved text, so the card can ask before closing. */
  dirtyRef: React.MutableRefObject<boolean>;
  /** Runs the callback after asking whether unsaved text may be thrown away. */
  confirmDiscard: (fn: () => void) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [preview, setPreview] = useState(false);
  const [v, setV] = useState(value);
  dirtyRef.current = editing && v !== value;
  useEffect(() => () => void (dirtyRef.current = false), []);
  const ref = useRef<HTMLTextAreaElement>(null);
  // The description you started editing from; if it changes underneath you, warn instead of discarding your draft.
  const base = useRef(value);
  const [conflict, setConflict] = useState(false);
  useEffect(() => {
    if (editing && v !== base.current && value !== base.current) {
      setConflict(true);
      return;
    }
    setV(value);
    base.current = value;
  }, [value]);
  if (!editing)
    return value ? (
      <div onClick={() => !readOnly && setEditing(true)} className="cursor-text rounded-md px-3 py-2 transition-colors hover:bg-hover/40">
        <Markdown text={value} onToggleTask={readOnly ? undefined : (line) => onSave(toggleTaskLine(value, line))} />
      </div>
    ) : (
      <div onClick={() => !readOnly && setEditing(true)} className="min-h-16 cursor-text rounded-md border border-dashed border-line-strong px-3 py-2 text-[13px] text-subtle hover:border-subtle">
        {tr(readOnly ? "No description" : "Add a more detailed description… Markdown is supported.")}
      </div>
    );
  const save = () => {
    setEditing(false);
    setPreview(false);
    setConflict(false);
    base.current = v;
    dirtyRef.current = false;
    if (v !== value) onSave(v);
  };
  const cancel = () => {
    const discard = () => {
      setV(value);
      setEditing(false);
      setPreview(false);
      setConflict(false);
    };
    if (v === value) return discard();
    confirmDiscard(discard);
  };
  const format = (wrap: [string, string], line?: boolean) => {
    const el = ref.current;
    if (!el) return;
    const [a, b] = [el.selectionStart, el.selectionEnd];
    let next: string;
    let caret: number;
    if (line) {
      const start = v.lastIndexOf("\n", a - 1) + 1;
      next = v.slice(0, start) + wrap[0] + v.slice(start);
      caret = b + wrap[0].length;
    } else {
      next = v.slice(0, a) + wrap[0] + v.slice(a, b) + wrap[1] + v.slice(b);
      caret = b + wrap[0].length;
    }
    setV(next);
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(caret, caret);
    });
  };
  return (
    <div className="space-y-2">
      {conflict && (
        <div className="anim-drop flex items-center gap-2 rounded-md border border-amber-400/40 bg-amber-400/10 px-3 py-2 text-xs">
          <span className="flex-1">{tr("Someone else changed this description while you were editing. Saving will replace their version.")}</span>
          <Button size="sm" variant="ghost" onClick={() => { setV(value); base.current = value; setConflict(false); }}>{tr("Use theirs")}</Button>
          <Button size="sm" variant="ghost" onClick={() => { navigator.clipboard?.writeText(v).catch(() => {}); setV(value); base.current = value; setConflict(false); }}>{tr("Copy mine, use theirs")}</Button>
        </div>
      )}
      <div className="flex items-center gap-1">
        <Tabs value={preview ? "preview" : "write"} onChange={(x) => setPreview(x === "preview")} items={[{ id: "write", label: tr("Write") }, { id: "preview", label: tr("Preview") }]} />
        {!preview && (
          <div className="ml-2 flex">
            {TOOLBAR.map((t) => (
              <IconButton key={t.label} icon={t.icon as never} label={tr(t.label)} size={14} className="h-7 w-7" onMouseDown={(e) => e.preventDefault()} onClick={() => format(t.wrap, t.line)} />
            ))}
          </div>
        )}
      </div>
      {preview ? (
        <div className="min-h-32 rounded-md border border-line px-3 py-2">{v ? <Markdown text={v} /> : <span className="text-[13px] text-subtle">{tr("Nothing to preview")}</span>}</div>
      ) : (
        <textarea
          ref={ref}
          autoFocus
          value={v}
          rows={8}
          onChange={(e) => {
            setV(e.target.value);
            reportTyping();
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && e.ctrlKey) save();
            if (e.key === "Escape") {
              e.preventDefault();
              cancel();
            }
          }}
          className="markdown-editor w-full resize-y rounded-md border border-line-strong bg-app px-3 py-2 text-[12.5px] leading-5 text-fg outline-none focus:border-subtle"
          aria-label={tr("Description")}
          placeholder={tr("Write a description… **bold**, *italic*, - [ ] tasks, [links](https://…)")}
        />
      )}
      <div className="flex items-center gap-2">
        <Button size="sm" variant="primary" onClick={save}>{tr("Save")}</Button>
        <Button size="sm" variant="ghost" onClick={cancel}>{tr("Cancel")}</Button>
        <span className="ml-auto text-[11px] text-subtle">{tr("Ctrl+Enter to save")}</span>
      </div>
    </div>
  );
}

function LabelPicker({ boardId, labels, selected, onToggle, onChanged }: {
  boardId: number; labels: Label[]; selected: number[]; onToggle: (id: number) => void; onChanged: () => Promise<unknown>;
}) {
  const run = useStore((s) => s.run);
  const ask = useStore((s) => s.ask);
  const [editing, setEditing] = useState<Label | "new" | null>(null);
  const [name, setName] = useState("");
  const [color, setColor] = useState("slate");

  const startEdit = (l: Label | "new") => {
    setEditing(l);
    setName(l === "new" ? "" : l.name);
    setColor(l === "new" ? "sky" : l.color);
  };
  const save = async () => {
    if (editing === "new") await run(() => api.createLabel(boardId, name, color));
    else if (editing) await run(() => api.updateLabel(editing.id, name, color));
    setEditing(null);
    onChanged();
  };

  if (editing)
    return (
      <div className="space-y-2.5 p-1.5">
        <Input autoFocus value={name} placeholder={tr("Label name")} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && save()} />
        <div className="grid grid-cols-4 gap-1.5">
          {Object.keys(LABEL_COLORS).map((c) => (
            <button key={c} title={c} onClick={() => setColor(c)} className={cn("h-6 rounded", LABEL_COLORS[c].dot, color === c && "ring-2 ring-fg ring-offset-2 ring-offset-panel")} />
          ))}
        </div>
        <div className="flex gap-1.5">
          <Button size="sm" variant="primary" className="flex-1" onClick={save}>{tr("Save")}</Button>
          {editing !== "new" && (
            <IconButton icon={Trash2} label={tr("Delete label")} className="h-7 w-7" size={14}
              onClick={() => {
                const l = editing;
                ask({
                  title: tr("Delete label"),
                  message: tf("\"{name}\" will be removed from every card on this board.", { name: l.name || tr("Unnamed") }),
                  action: tr("Delete"),
                  onConfirm: async () => { await run(() => api.deleteLabel(l.id)); setEditing(null); onChanged(); },
                });
              }} />
          )}
          <IconButton icon={X} label={tr("Cancel")} className="h-7 w-7" size={14} onClick={() => setEditing(null)} />
        </div>
      </div>
    );

  return (
    <>
      <div className="max-h-64 overflow-y-auto">
        {labels.map((l) => (
          <div key={l.id} className="group flex items-center">
            <button onClick={() => onToggle(l.id)} className="flex h-8 flex-1 items-center gap-2 rounded-md px-2 text-[13px] hover:bg-hover">
              <span className={cn("flex h-4 w-4 items-center justify-center rounded border", selected.includes(l.id) ? "border-accent bg-accent text-app" : "border-line-strong")}>
                {selected.includes(l.id) && <Check size={11} strokeWidth={3} />}
              </span>
              <span className={cn("h-2.5 w-2.5 rounded-full", labelColor(l.color).dot)} />
              <span className="flex-1 truncate text-left">{l.name || tr("Unnamed")}</span>
            </button>
            <IconButton icon={Pencil} label={tr("Edit label")} className="h-7 w-7 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" size={12} onClick={() => startEdit(l)} />
          </div>
        ))}
      </div>
      {labels.length > 0 && <MenuSeparator />}
      <MenuItem icon={Plus} onClick={() => startEdit("new")}>{tr("Create label")}</MenuItem>
    </>
  );
}

/** Code for linking GitHub pull requests to a shared card (click to copy). */
function CardCode({ boardId, cardId }: { boardId: number; cardId: number }) {
  const shared = useStore((s) => !!s.community?.linkedBoardIds.includes(boardId));
  const notify = useStore((s) => s.notify);
  const [code, setCode] = useState<string | null>(null);
  useEffect(() => {
    if (shared) api.cardCode(cardId).then(setCode).catch(() => setCode(null));
  }, [shared, cardId]);
  if (!shared || !code) return null;
  return (
    <button
      type="button"
      title={tr("Card code: put it in a GitHub pull request to link it here. Click to copy.")}
      onClick={() => navigator.clipboard.writeText(code).then(() => notify(tf("Copied {text}", { text: code })), () => notify(tr("Couldn't copy to the clipboard")))}
      className="ml-2 rounded bg-hover px-1.5 py-0.5 font-mono text-[11px] hover:text-fg"
    >
      {code}
    </button>
  );
}
