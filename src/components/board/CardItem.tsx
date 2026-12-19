import { useSortable } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import {
  AlignLeft,
  Archive,
  ArrowRight,
  Ban,
  BellRing,
  CalendarDays,
  CalendarPlus,
  CheckCircle2,
  Circle,
  Copy,
  ExternalLink,
  ListChecks,
  MessageSquare,
  Paperclip,
  Play,
  Repeat,
  Timer,
  Trash2,
  UserPlus,
} from "lucide-react";
import { memo } from "react";
import { useShallow } from "zustand/react/shallow";
import { t as tr, tf } from "../../lib/i18n";
import { api, type Card, type Label, type List } from "../../lib/api";
import { canEditBoard, useStore } from "../../lib/store";
import { cn, DUE_STYLES, dueState, formatDue, formatMinutes, labelColor, PRIORITIES, swatch, todayStr } from "../../lib/utils";

/** Readable name for a label color, e.g. "sky" → "Sky". */
const labelColorName = (c: string) => (c ? c[0].toUpperCase() + c.slice(1) : "");
import { attachmentUrl, useImage } from "../../lib/images";
import { AvatarStack, MemberAvatar, useContextMenu, type CtxItem } from "../ui";

const NO_VIEWERS: never[] = [];

export function TypingDots() {
  return (
    <span className="inline-flex items-center gap-[2px]" aria-label="typing">
      {[0, 1, 2].map((i) => (
        <span key={i} className="h-1 w-1 animate-bounce rounded-full bg-current" style={{ animationDelay: `${i * 120}ms` }} />
      ))}
    </span>
  );
}

export function PriorityBars({ level, className }: { level: number; className?: string }) {
  if (!level) return null;
  return (
    <span className={cn("inline-flex items-end gap-[2px]", className)} title={tf("{level} priority", { level: tr(PRIORITIES[level]) })}>
      {[1, 2, 3, 4].map((i) => (
        <span
          key={i}
          className={cn("w-[3px] rounded-[1px]", i <= level ? (level === 4 ? "bg-rose-300/90 light:bg-rose-600" : "bg-muted") : "bg-line-strong")}
          style={{ height: 3 + i * 2 }}
        />
      ))}
    </span>
  );
}

/** Shared card actions for context menus in every board view. */
export function cardMenuItems(card: Card, lists: List[]): CtxItem[] {
  const s = useStore.getState();
  const done = async (fn: () => Promise<unknown>) => {
    const ok = await s.runOk(fn);
    await useStore.getState().reloadBoard();
    useStore.getState().refreshTimer();
    return ok;
  };
  const others = lists.filter((l) => l.id !== card.listId);
  const me = s.currentMemberId;
  const canEdit = canEditBoard(s);
  const open: CtxItem = { label: tr("Open card"), icon: ExternalLink, onClick: () => s.set({ openCardId: card.id }), hint: "Enter" };
  if (!canEdit) return [open];
  return [
    open,
    {
      label: tr(card.completed ? "Mark incomplete" : "Mark complete"),
      icon: CheckCircle2,
      onClick: () => s.editCard(card, { completed: !card.completed }, tr(card.completed ? "Mark incomplete" : "Mark complete")),
    },
    ...(me
      ? [
          {
            label: tr(card.memberIds.includes(me) ? "Leave card" : "Assign to me"),
            icon: UserPlus,
            onClick: () => done(() => s.toggleCardMember(card.id, me)),
          } as CtxItem,
        ]
      : []),
    { label: tr("Plan for today"), icon: CalendarPlus, onClick: () => done(() => api.planAdd(todayStr(), card.id)).then((ok) => ok && s.notify(tr("Added to today's plan"))) },
    { label: tr(card.timerStarted ? "Stop timer" : "Start timer"), icon: Timer, onClick: () => done(() => (card.timerStarted ? api.stopTimer() : api.startTimer(card.id))) },
    { label: tr("Focus on this"), icon: Play, onClick: () => s.set({ focusOpen: true, pomodoro: { ...useStore.getState().pomodoro, cardId: card.id } }) },
    {
      label: tr("Duplicate"),
      icon: Copy,
      onClick: async () => {
        let id = 0;
        if (await done(async () => { id = await api.duplicateCard(card.id); }))
          s.record({ label: tr("Duplicate card"), undo: () => api.deleteCard(id), redo: async () => { id = await api.duplicateCard(card.id); } });
      },
    },
    ...(others.length
      ? ([{ separator: true }, { heading: tr("Move to") }] as CtxItem[]).concat(
          others.map((l) => ({ label: l.name, icon: ArrowRight, onClick: () => s.moveCardTo(card, l.id, 1_000_000) })),
        )
      : []),
    { separator: true },
    { label: tr("Archive"), icon: Archive, onClick: () => s.archiveCard(card) },
    {
      label: tr("Delete"),
      icon: Trash2,
      danger: true,
      onClick: () =>
        s.ask({
          title: tr("Delete card"),
          message: tf("\"{title}\" will be permanently deleted. Archive it instead if you may need it later.", { title: card.title }),
          action: tr("Delete card"),
          onConfirm: () => void done(() => api.deleteCard(card.id)),
        }),
    },
  ];
}

interface Props {
  card: Card;
  labels: Label[];
  lists: List[];
  overlay?: boolean;
  disabled?: boolean;
}

export function CardBadges({ card, compact }: { card: Card; compact?: boolean }) {
  const due = dueState(card);
  const milestone = useStore((s) => (card.milestoneId ? s.board?.milestones.find((m) => m.id === card.milestoneId) : undefined));
  return (
    <div className={cn("flex flex-wrap items-center gap-x-2.5 gap-y-1 text-[11px] text-muted", compact ? "mt-1" : "mt-2")}>
      {card.priority > 0 && <PriorityBars level={card.priority} />}
      {card.blockedBy > 0 && (
        <span className="inline-flex items-center gap-1 rounded bg-rose-400/15 px-1 py-px text-rose-300 light:text-rose-700" title={tr("Blocked by unfinished cards")}>
          <Ban size={11} />
          {tr("Blocked")}
        </span>
      )}
      {card.dueDate && (
        <span className={cn("inline-flex items-center gap-1 rounded px-1 py-px", due && DUE_STYLES[due])}>
          <CalendarDays size={12} />
          {card.startDate ? `${formatDue(card.startDate)} – ` : ""}
          {formatDue(card.dueDate)}
        </span>
      )}
      {card.recurrence && <Repeat size={12} aria-label={tr("Repeats")} />}
      {card.remindAt && !card.completed && <BellRing size={12} className="text-accent" aria-label={tr("Has a reminder")} />}
      {card.description && <AlignLeft size={12} aria-label={tr("Has description")} />}
      {card.checklistTotal > 0 && (
        <span className={cn("inline-flex items-center gap-1", card.checklistDone === card.checklistTotal && "text-emerald-300/90 light:text-emerald-700")}>
          <ListChecks size={12} />
          {card.checklistDone}/{card.checklistTotal}
        </span>
      )}
      {card.commentCount > 0 && (
        <span className="inline-flex items-center gap-1">
          <MessageSquare size={12} />
          {card.commentCount}
        </span>
      )}
      {card.attachmentCount > 0 && (
        <span className="inline-flex items-center gap-1">
          <Paperclip size={12} />
          {card.attachmentCount}
        </span>
      )}
      {(card.timerStarted || card.timeSpent > 0 || card.estimate > 0) && (
        <span className={cn("inline-flex items-center gap-1", card.timerStarted && "text-accent")}>
          <Timer size={12} />
          {formatMinutes(card.timeSpent)}
          {card.estimate > 0 && `/${formatMinutes(card.estimate)}`}
        </span>
      )}
      {milestone && <span className="truncate rounded border border-line-strong px-1 py-px">◆ {milestone.name}</span>}
    </div>
  );
}

/** How faded an untouched card looks when card aging is on (1 = normal). */
export function agingOpacity(card: Card): number {
  if (card.completed || card.isTemplate) return 1;
  const days = (Date.now() - card.updatedAt) / 86_400_000;
  return days > 28 ? 0.5 : days > 14 ? 0.65 : days > 7 ? 0.82 : 1;
}

function CardCover({ cover, compact }: { cover: string; compact: boolean }) {
  const img = cover.startsWith("image:") ? Number(cover.slice(6)) : null;
  const src = useImage(img ? () => attachmentUrl(img) : null, cover);
  if (!cover || cover.startsWith("image-uid:")) return null;
  if (img) {
    return src ? (
      compact ? (
        <img src={src} alt="" draggable={false} className="anim-fade h-20 w-full rounded-t-[7px] object-cover" />
      ) : (
        // Like Trello: the whole picture at its own shape, up to a sensible height.
        <div className="flex max-h-56 w-full justify-center overflow-hidden rounded-t-[7px] bg-black/15">
          <img src={src} alt="" draggable={false} className="anim-fade max-h-56 w-auto max-w-full object-contain" />
        </div>
      )
    ) : (
      <div className={cn("shimmer w-full rounded-t-[7px]", compact ? "h-20" : "h-32")} />
    );
  }
  return <div className={cn("w-full rounded-t-[7px]", swatch(cover), compact ? "h-5" : "h-8")} />;
}

export const CardView = memo(function CardView({ card, labels, overlay }: Omit<Props, "lists" | "disabled">) {
  const settings = useStore((s) => s.settings);
  const board = useStore((s) => s.board?.board);
  const solid = board?.labelStyle === "solid";
  const fade = board?.cardAging ? agingOpacity(card) : 1;
  // Only this card's viewers: other presence updates don't re-render every card.
  const viewers = useStore(useShallow((s) => (s.presence.length ? s.presence.filter((p) => p.cardId === card.id) : NO_VIEWERS)));
  const members = useStore((s) => s.board?.members);
  const compact = settings.density === "compact";
  const cardLabels = labels.filter((l) => card.labelIds.includes(l.id));
  const assignees = (members ?? []).filter((m) => card.memberIds.includes(m.member.id)).map((m) => m.member);
  const hasBadges =
    settings.showBadges &&
    (card.dueDate || card.description || card.checklistTotal > 0 || card.attachmentCount > 0 || card.priority > 0 ||
      card.commentCount > 0 || card.blockedBy > 0 || card.remindAt || card.timeSpent > 0 || card.estimate > 0 || card.timerStarted || card.recurrence || card.milestoneId);

  return (
    <div
      style={fade < 1 && !overlay ? { opacity: fade, filter: `saturate(${fade})` } : undefined}
      className={cn(
        "group relative overflow-hidden rounded-lg border border-line-strong/70 bg-card text-left transition-[colors,opacity] hover:border-line-strong hover:!opacity-100 hover:![filter:none]",
        overlay && "rotate-[1.5deg] border-subtle shadow-xl shadow-black/30",
        card.timerStarted && "border-accent/60",
        card.isTemplate && "border-dashed",
      )}
      title={fade < 1 ? tr("Not updated in a while") : undefined}
    >
      <CardCover cover={card.cover} compact={compact} />
      {viewers.length > 0 && !overlay && (
        <span
          className="anim-pop absolute right-1.5 top-1.5 z-[1] flex items-center gap-1 rounded-full bg-panel/90 py-0.5 pl-0.5 pr-1.5 text-[10px] text-muted shadow ring-1 ring-line-strong"
          title={`${viewers.map((v) => v.name).join(", ")} ${tr(viewers.some((v) => v.typing) ? "typing" : "viewing")}`}
        >
          <MemberAvatar memberId={viewers[0].memberId} name={viewers[0].name} size={16} />
          {viewers.some((v) => v.typing) ? <TypingDots /> : viewers.length > 1 ? `+${viewers.length - 1}` : null}
        </span>
      )}
      <div className={compact ? "px-2.5 py-1.5" : "px-3 py-2.5"}>
      {card.isTemplate && (
        <span className="mb-1.5 inline-flex items-center gap-1 rounded bg-hover px-1.5 py-px text-[10px] font-semibold uppercase tracking-wide text-muted">{tr("Template")}</span>
      )}
      {cardLabels.length > 0 && (
        <div className={cn("flex flex-wrap gap-1", compact ? "mb-1" : "mb-1.5")}>
          {cardLabels.map((l) =>
            compact || !l.name ? (
              // Color alone isn't enough: name the label for screen readers and in the tooltip.
              <span
                key={l.id}
                role="img"
                aria-label={tf("Label: {name}", { name: l.name || tr(labelColorName(l.color)) })}
                className={cn("w-7 rounded-full", solid ? "h-2" : "h-1.5", labelColor(l.color).dot)}
                title={l.name ? `${l.name} (${tr(labelColorName(l.color))})` : tr(labelColorName(l.color))}
              />
            ) : solid ? (
              <span key={l.id} className={cn("rounded px-1.5 py-px text-[11px] font-semibold text-white [text-shadow:0_1px_1px_rgb(0_0_0/0.25)]", labelColor(l.color).dot)}>
                {l.name}
              </span>
            ) : (
              <span key={l.id} className={cn("rounded px-1.5 py-px text-[11px] font-medium", labelColor(l.color).chip)}>
                {l.name}
              </span>
            ),
          )}
        </div>
      )}
      <div className="flex items-start gap-1.5">
        {card.completed && <CheckCircle2 size={14} className="mt-[3px] shrink-0 text-emerald-300/80 light:text-emerald-700" />}
        <p className={cn("min-w-0 flex-1 break-words text-[13px] leading-5", card.completed && "text-muted line-through decoration-subtle")}>
          {card.title}
        </p>
      </div>
      {(hasBadges || assignees.length > 0) && (
        <div className="flex items-end justify-between gap-2">
          {hasBadges ? <CardBadges card={card} compact={compact} /> : <span />}
          {assignees.length > 0 && (
            <span className={compact ? "mt-1" : "mt-2"}>
              <AvatarStack members={assignees} size={compact ? 18 : 20} />
            </span>
          )}
        </div>
      )}
      </div>
    </div>
  );
});

export function SortableCard({ card, labels, lists, disabled }: Props) {
  const set = useStore((s) => s.set);
  const ctx = useContextMenu((c) => c.open);
  const { setNodeRef, attributes, listeners, transform, transition, isDragging } = useSortable({
    id: `c${card.id}`,
    data: { type: "card", card },
    disabled,
  });
  return (
    <div
      ref={setNodeRef}
      style={{ transform: CSS.Translate.toString(transform), transition }}
      className={cn("rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-2 focus-visible:ring-offset-app", isDragging && "opacity-30")}
      {...attributes}
      {...listeners}
      tabIndex={0}
      aria-label={card.title}
      aria-roledescription={tr("card")}
      data-card-id={card.id}
      onClick={() => set({ openCardId: card.id })}
      onKeyDown={(e) => {
        // Enter opens the card; Space picks it up to move with the arrow keys.
        if (e.key === "Enter") set({ openCardId: card.id });
        else listeners?.onKeyDown?.(e);
      }}
      onContextMenu={(e) => ctx(e, cardMenuItems(card, lists))}
    >
      <div className="group/card relative">
        <CardView card={card} labels={labels} />
        {!disabled && (
          <button
            title={tr(card.completed ? "Mark incomplete" : "Mark complete")}
            aria-label={tr(card.completed ? "Mark incomplete" : "Mark complete")}
            tabIndex={-1}
            onPointerDown={(e) => e.stopPropagation()}
            onKeyDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              useStore.getState().editCard(card, { completed: !card.completed }, tr(card.completed ? "Mark incomplete" : "Mark complete"));
            }}
            className="absolute right-1.5 top-1.5 flex h-6 w-6 items-center justify-center rounded text-subtle opacity-0 hover:bg-hover hover:text-fg in-focus-visible:opacity-100 group-hover/card:opacity-100"
          >
            {card.completed ? <CheckCircle2 size={14} /> : <Circle size={14} />}
          </button>
        )}
      </div>
    </div>
  );
}
