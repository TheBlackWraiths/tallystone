import { Pause, Play, RotateCcw, SkipForward, X, Zap } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, type BoardData, type CardDetail, type TaskRow } from "../lib/api";
import { Markdown } from "../lib/markdown";
import { canEditBoard, currentRole, useStore } from "../lib/store";
import { addDays, cn, formatClock, labelColor, PRIORITIES, todayStr } from "../lib/utils";
import { Button, IconButton, Modal, Select, useEscapeLayer } from "./ui";
import { plural, t as tr, tf } from "../lib/i18n";

// ---------- Quick capture ----------

const DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/** Parse inline tokens: !high, #label, @today/@tomorrow/@fri/@2026-12-24, @me */
export function parseCapture(input: string, labels: { id: number; name: string }[]) {
  let title = input;
  let priority: number | undefined;
  let dueDate: string | undefined;
  let assignMe = false;
  const labelIds: number[] = [];
  title = title.replace(/(^|\s)!(none|low|medium|med|high|urgent)\b/gi, (_, sp, p: string) => {
    const k = p.toLowerCase() === "med" ? "medium" : p.toLowerCase();
    priority = PRIORITIES.findIndex((x) => x.toLowerCase() === k);
    return sp;
  });
  title = title.replace(/(^|\s)@(today|tomorrow|me|mon|tue|wed|thu|fri|sat|sun|\d{4}-\d{2}-\d{2})\b/gi, (_, sp, t: string) => {
    const k = t.toLowerCase();
    if (k === "me") assignMe = true;
    else if (k === "today") dueDate = todayStr();
    else if (k === "tomorrow") dueDate = todayStr(1);
    else if (/^\d{4}/.test(k)) dueDate = k;
    else {
      const target = DAYS.indexOf(k);
      const now = new Date().getDay();
      dueDate = addDays(todayStr(), ((target - now + 7) % 7) || 7);
    }
    return sp;
  });
  title = title.replace(/(^|\s)#([\p{L}\d_-]+)/gu, (m, sp, name: string) => {
    const l = labels.find((x) => x.name.toLowerCase() === name.toLowerCase());
    if (!l) return m;
    labelIds.push(l.id);
    return sp;
  });
  return { title: title.replace(/\s+/g, " ").trim(), priority, dueDate, labelIds, assignMe };
}

export function QuickCapture() {
  const s = useStore();
  const close = () => s.set({ captureOpen: false });
  // Only boards you can add cards to: view-only shared boards are left out.
  const readOnly = s.community?.readOnlyBoardIds ?? [];
  const boards = s.boards.filter((b) => !b.archived && !readOnly.includes(b.id));
  const current = s.board && boards.some((b) => b.id === s.board!.board.id) && canEditBoard(s) ? s.board.board.id : null;
  const [boardId, setBoardId] = useState<number>(current ?? boards[0]?.id ?? 0);
  const [data, setData] = useState<BoardData | null>(null);
  const [listId, setListId] = useState<number>(0);
  const [text, setText] = useState("");
  const [keepOpen, setKeepOpen] = useState(false);

  // Start at the configured capture list if it exists (one lookup, not a load of every board).
  useEffect(() => {
    (async () => {
      const target = s.settings.captureListId;
      if (target) {
        const owner = await api.boardOfList(target).catch(() => null);
        const d = owner && boards.some((b) => b.id === owner) ? await api.getBoardData(owner).catch(() => null) : null;
        if (d && currentRole(d, s.currentMemberId) !== "viewer") {
          setBoardId(owner!);
          setData(d);
          setListId(target);
          return;
        }
      }
      if (boardId) {
        const d = await api.getBoardData(boardId).catch(() => null);
        setData(d);
        setListId(d?.lists.find((l) => !l.isDone)?.id ?? d?.lists[0]?.id ?? 0);
      }
    })();
  }, []);

  const pickBoard = async (id: number) => {
    setBoardId(id);
    const d = await s.run(() => api.getBoardData(id));
    setData(d ?? null);
    setListId(d?.lists.find((l) => !l.isDone)?.id ?? d?.lists[0]?.id ?? 0);
  };

  const parsed = useMemo(() => parseCapture(text, data?.labels ?? []), [text, data]);
  const viewOnly = !!data && currentRole(data, s.currentMemberId) === "viewer";
  const submit = async () => {
    if (!parsed.title || !listId || viewOnly) return;
    const ok = await s.run(async () => {
      const card = await api.createCard(listId, parsed.title, false, { priority: parsed.priority, dueDate: parsed.dueDate });
      for (const l of parsed.labelIds) await api.toggleCardLabel(card.id, l);
      if (parsed.assignMe && s.currentMemberId) await api.toggleCardMember(card.id, s.currentMemberId);
      return true;
    });
    if (!ok) return;
    s.notify(tf("Captured to {where}", { where: `${data?.board.name} / ${data?.lists.find((l) => l.id === listId)?.name}` }));
    setText("");
    if (s.board?.board.id === boardId) s.reloadBoard();
    if (!keepOpen) close();
  };

  return (
    <Modal open onClose={close} title={tr("Quick capture")} width="max-w-lg">
      <div className="space-y-3 px-5 py-4" onKeyDown={(e) => e.stopPropagation()}>
        <input
          autoFocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          aria-label={tr("Quick capture")}
          placeholder={tr("What needs doing?  e.g. Draft brief !high #design @fri @me")}
          className="h-10 w-full rounded-lg border border-line-strong bg-app px-3 text-[14px] outline-none focus:border-subtle"
        />
        {(parsed.priority !== undefined || parsed.dueDate || parsed.labelIds.length > 0 || parsed.assignMe) && (
          <div className="flex flex-wrap gap-1.5 text-xs">
            {parsed.priority !== undefined && <span className="rounded bg-hover px-1.5 py-0.5">Priority: {PRIORITIES[parsed.priority]}</span>}
            {parsed.dueDate && <span className="rounded bg-hover px-1.5 py-0.5">Due {parsed.dueDate}</span>}
            {parsed.assignMe && <span className="rounded bg-hover px-1.5 py-0.5">Assigned to you</span>}
            {parsed.labelIds.map((id) => {
              const l = data?.labels.find((x) => x.id === id);
              return l ? <span key={id} className={cn("rounded px-1.5 py-0.5", labelColor(l.color).chip)}>{l.name}</span> : null;
            })}
          </div>
        )}
        <div className="flex gap-2">
          <Select aria-label={tr("Board")} value={boardId} onChange={(e) => pickBoard(Number(e.target.value))} className="flex-1">
            {boards.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
          </Select>
          <Select aria-label={tr("List")} value={listId} onChange={(e) => setListId(Number(e.target.value))} className="flex-1">
            {data?.lists.map((l) => <option key={l.id} value={l.id}>{l.name}</option>)}
          </Select>
        </div>
        {viewOnly && <p className="text-xs text-amber-500">{tr("You can only view this board. Pick another board to add cards.")}</p>}
        <div className="flex items-center justify-between">
          <label className="flex items-center gap-2 text-xs text-muted">
            <input type="checkbox" checked={keepOpen} onChange={(e) => setKeepOpen(e.target.checked)} /> {tr("Keep open to add more")}
          </label>
          <div className="flex gap-2">
            <Button variant="ghost" onClick={close}>{tr("Cancel")}</Button>
            <Button variant="primary" onClick={submit} disabled={!parsed.title || !listId || viewOnly}>{tr("Add card")}</Button>
          </div>
        </div>
        <p className="text-[11px] text-subtle">Tokens: !low !medium !high !urgent · #label · @today @tomorrow @fri @2026-12-24 · @me</p>
      </div>
    </Modal>
  );
}

// ---------- Focus mode & Pomodoro ----------

/** Focus sessions finished today, kept across restarts and reset each day. */
export function sessionsToday(): number {
  try {
    const v = JSON.parse(localStorage.getItem("pomodoroSessions") ?? "null") as { date: string; count: number } | null;
    return v?.date === todayStr() ? v.count : 0;
  } catch {
    return 0;
  }
}
function addSession(): number {
  const count = sessionsToday() + 1;
  localStorage.setItem("pomodoroSessions", JSON.stringify({ date: todayStr(), count }));
  return count;
}

/** Global ticker: completes pomodoro phases even while focus mode is closed. */
export function usePomodoroTicker(onPhaseEnd: (mode: "work" | "break", cardId: number | null) => void) {
  const endsAt = useStore((s) => s.pomodoro.endsAt);
  useEffect(() => {
    if (!endsAt) return;
    const t = window.setInterval(() => {
      const st = useStore.getState();
      const p = st.pomodoro;
      if (!p.endsAt || Date.now() < p.endsAt) return;
      const finished = p.mode;
      const next = finished === "work" ? "break" : "work";
      const mins = next === "work" ? st.settings.pomodoroWork : st.settings.pomodoroBreak;
      st.set({
        pomodoro: { ...p, mode: next, endsAt: null, remaining: mins * 60, sessions: finished === "work" ? addSession() : sessionsToday() },
      });
      onPhaseEnd(finished, p.cardId);
    }, 500);
    return () => window.clearInterval(t);
  }, [endsAt]);
}

export function FocusMode() {
  const s = useStore();
  const p = s.pomodoro;
  const [detail, setDetail] = useState<CardDetail | null>(null);
  const [options, setOptions] = useState<TaskRow[]>([]);
  const [, tick] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => tick((x) => x + 1), 500);
    return () => window.clearInterval(t);
  }, []);
  useEffect(() => {
    Promise.all([api.listPlan(todayStr()), api.myTasks(false)])
      .then(([plan, mine]) => {
        const seen = new Set<number>();
        setOptions([...plan, ...mine].filter((t) => !t.card.completed && !seen.has(t.card.id) && seen.add(t.card.id)));
      })
      .catch(() => {});
  }, []);
  useEffect(() => {
    if (!p.cardId) return setDetail(null);
    api.getCardDetail(p.cardId).then(setDetail).catch(() => setDetail(null));
  }, [p.cardId]);
  const remaining = p.endsAt ? Math.max(0, (p.endsAt - Date.now()) / 1000) : p.remaining;
  const total = (p.mode === "work" ? s.settings.pomodoroWork : s.settings.pomodoroBreak) * 60;
  const running = !!p.endsAt;
  const setP = (patch: Partial<typeof p>) => s.set({ pomodoro: { ...useStore.getState().pomodoro, ...patch } });
  const close = () => s.set({ focusOpen: false });
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (e.key === " " && (e.target as HTMLElement).tagName !== "SELECT") {
        e.preventDefault();
        running ? setP({ endsAt: null, remaining }) : setP({ endsAt: Date.now() + remaining * 1000 });
      }
    };
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  });
  useEscapeLayer(true, close);
  const card = detail?.card;
  const pct = 1 - remaining / total;
  return (
    <div role="dialog" aria-modal="true" aria-label={tr("Focus mode")} className="fixed inset-0 z-50 flex flex-col bg-app">
      <div className="flex h-12 items-center justify-between border-b border-line px-5">
        <div className="flex items-center gap-2 text-[13px] font-semibold">
          <Zap size={15} className="text-accent" /> {tr("Focus mode")}
          <span className="ml-2 text-xs font-normal text-muted">{plural(sessionsToday(), "{n} session today", "{n} sessions today")}</span>
        </div>
        <IconButton icon={X} label={tr("Exit focus mode (Esc)")} onClick={close} />
      </div>
      <div className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto p-8">
        <div className="w-full max-w-xl text-center">
          <div className="mb-2 text-xs font-semibold uppercase tracking-widest text-muted">{p.mode === "work" ? "Focus" : "Break"}</div>
          <div className="relative mx-auto mb-6 h-56 w-56">
            <svg viewBox="0 0 100 100" className="h-full w-full -rotate-90">
              <circle cx="50" cy="50" r="46" fill="none" stroke="var(--c-line)" strokeWidth="3" />
              <circle cx="50" cy="50" r="46" fill="none" stroke="var(--c-accent)" strokeWidth="3" strokeLinecap="round" strokeDasharray={`${pct * 289} 289`} />
            </svg>
            <div className="absolute inset-0 flex items-center justify-center text-5xl font-semibold tabular-nums">{formatClock(remaining)}</div>
          </div>
          <div className="mb-8 flex justify-center gap-2">
            {running ? (
              <Button variant="primary" icon={Pause} onClick={() => setP({ endsAt: null, remaining })}>Pause</Button>
            ) : (
              <Button variant="primary" icon={Play} onClick={() => setP({ endsAt: Date.now() + remaining * 1000 })}>{remaining < total ? "Resume" : "Start"}</Button>
            )}
            <Button icon={RotateCcw} onClick={() => setP({ endsAt: null, remaining: total })}>Reset</Button>
            <Button
              icon={SkipForward}
              onClick={() => {
                const next = p.mode === "work" ? "break" : "work";
                setP({ mode: next, endsAt: null, remaining: (next === "work" ? s.settings.pomodoroWork : s.settings.pomodoroBreak) * 60 });
              }}
            >
              Skip
            </Button>
          </div>
          <div className="rounded-xl border border-line bg-panel p-4 text-left">
            <div className="mb-2 flex items-center gap-2">
              <span className="text-xs text-muted">Working on</span>
              <Select value={p.cardId ?? 0} onChange={(e) => setP({ cardId: Number(e.target.value) || null })} className="h-7 flex-1">
                <option value={0}>Nothing selected</option>
                {card && !options.some((o) => o.card.id === card.id) && <option value={card.id}>{card.title}</option>}
                {options.map((o) => <option key={o.card.id} value={o.card.id}>{o.card.title} · {o.boardName}</option>)}
              </Select>
            </div>
            {card ? (
              <>
                <div className="text-[15px] font-semibold">{card.title}</div>
                {card.description && <div className="mt-2 max-h-48 overflow-y-auto"><Markdown text={card.description} /></div>}
                {detail.checklist.length > 0 && (
                  <div className="mt-3 space-y-1">
                    {detail.checklist.filter((i) => !i.parentId).map((i) => (
                      <label key={i.id} className="flex items-center gap-2 text-[13px]">
                        <input
                          type="checkbox"
                          checked={i.done}
                          onChange={async () => {
                            await s.run(() => api.updateChecklistItem(i.id, undefined, !i.done));
                            setDetail(await api.getCardDetail(card.id));
                          }}
                        />
                        <span className={i.done ? "text-muted line-through" : ""}>{i.text}</span>
                      </label>
                    ))}
                  </div>
                )}
                <p className="mt-3 text-[11px] text-subtle">Completed focus sessions are logged as time on this card.</p>
              </>
            ) : (
              <p className="text-[13px] text-subtle">Pick a card to log focus time against it, or just use the timer.</p>
            )}
          </div>
          <p className="mt-4 text-[11px] text-subtle">Space to start or pause · Esc to leave (the timer keeps running)</p>
        </div>
      </div>
    </div>
  );
}
