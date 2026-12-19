import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  Cloud, CloudOff, Activity, Archive, Bell, CalendarDays, Check, Copy, Download, FileSpreadsheet, Filter, GanttChart, Keyboard, Kanban,
  LayoutDashboard, LayoutTemplate, List as ListIcon, MoreHorizontal, Redo2, RotateCcw, Search, Settings2, Square, Star, Table2,
  Timer, Trash2, Undo2, Users, Workflow, X, Zap,
  Loader2,
} from "lucide-react";
import { useEffect, useState } from "react";
import { api, type AccessRole, type BoardViewKind, type Card, type CommunityMember, type List } from "../lib/api";
import { TeamRoleRow, useTeams } from "./TeamsPanel";
import { EMPTY_FILTERS, filtersActive, useCanEdit, useIsShared, usePresence, useStore, type DueFilter, type StatusFilter } from "../lib/store";
import { cn, errMsg, formatClock, labelColor, PRIORITIES } from "../lib/utils";
import { Avatar, Button, EmptyState, IconButton, InlineEdit, Input, Kbd, MenuItem, MenuLabel, MenuSeparator, Modal, Popover } from "./ui";
import { t as tr, tf } from "../lib/i18n";
import { useShallow } from "zustand/react/shallow";

const TITLES: Record<string, string> = {
  templates: "Templates", settings: "Settings", home: "Boards", mytasks: "My tasks", planner: "Planner",
  inbox: "Inbox", analytics: "Analytics", search: "Search", workspace: "Workspace settings",
};

export function TopBar() {
  const s = useStore(
    useShallow((x) => ({ workspaces: x.workspaces, workspaceId: x.workspaceId, view: x.view, board: x.view === "board" ? x.board?.board ?? null : null, unread: x.unread })),
  );
  const act = useStore.getState();
  const ws = s.workspaces.find((w) => w.id === s.workspaceId);
  const board = s.board;
  const canEdit = useCanEdit();
  const showWs = ws && ["home", "board", "workspace"].includes(s.view);

  return (
    <header className="flex h-12 shrink-0 items-center gap-3 border-b border-line bg-app px-4">
      <div className="flex min-w-0 flex-1 items-center gap-2 text-[13px]">
        {showWs && (
          <>
            <button className="truncate text-muted hover:text-fg" onClick={() => act.setView("home")}>{ws.name}</button>
            <span className="text-subtle">/</span>
          </>
        )}
        {board ? (
          <>
            {canEdit ? (
              <InlineEdit
                value={board.name}
                className="max-w-80 font-semibold"
                inputClassName="h-7 max-w-80 text-[13px] font-semibold"
                onSave={async (v) => {
                  await act.run(() => api.updateBoard(board.id, v, board.description));
                  act.reloadBoard();
                  act.refreshNav();
                }}
              />
            ) : (
              <span className="truncate font-semibold">{board.name}</span>
            )}
            <IconButton
              icon={Star}
              label={tr(board.starred ? "Unstar board" : "Star board")}
              aria-pressed={board.starred}
              className={cn("h-7 w-7", board.starred && "text-fg [&_svg]:fill-current")}
              size={14}
              onClick={async () => {
                await act.run(() => api.toggleStarBoard(board.id));
                act.reloadBoard();
                act.refreshNav();
              }}
            />
          </>
        ) : (
          <span className="font-semibold">{TITLES[s.view] ? tr(TITLES[s.view]) : ""}</span>
        )}
      </div>

      <button
        data-tour="search"
        onClick={() => act.set({ searchOpen: true })}
        className="flex h-8 w-72 items-center gap-2 rounded-md border border-line-strong bg-panel px-2.5 text-[13px] text-subtle transition-colors hover:border-subtle"
      >
        <Search size={14} />
        <span className="flex-1 text-left">{tr("Search or run a command…")}</span>
        <Kbd>Ctrl K</Kbd>
      </button>

      <div className="flex flex-1 items-center justify-end gap-1">
        <RunningTimer />
        <PomodoroChip />
        <IconButton icon={Undo2} label={tr("Undo (Ctrl+Z)")} onClick={() => act.undo()} />
        <IconButton icon={Redo2} label={tr("Redo (Ctrl+Shift+Z)")} onClick={() => act.redo()} />
        <div className="relative">
          <IconButton icon={Bell} label={tr("Inbox")} active={s.view === "inbox"} onClick={() => act.setView("inbox")} />
          {s.unread > 0 && (
            <span className="pointer-events-none absolute right-1 top-1 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-accent px-0.5 text-[9px] font-bold text-accent-fg">
              {s.unread > 9 ? "9+" : s.unread}
            </span>
          )}
        </div>
        <IconButton icon={Keyboard} label={tr("Keyboard shortcuts (?)")} onClick={() => act.set({ shortcutsOpen: true })} />
      </div>
    </header>
  );
}

function RunningTimer() {
  const timer = useStore((s) => s.timer);
  const s = useStore.getState();
  const [, tick] = useState(0);
  useEffect(() => {
    if (!timer) return;
    const t = window.setInterval(() => tick((x) => x + 1), 1000);
    return () => window.clearInterval(t);
  }, [timer]);
  if (!timer) return null;
  return (
    <div className="mr-1 flex h-8 items-center gap-1 rounded-md border border-accent/50 pl-2 pr-1 text-[12.5px] text-accent">
      <Timer size={13} />
      {/* Open the card over its own board, whatever board is showing now. */}
      <button className="max-w-40 truncate hover:underline" title={timer.title} aria-label={tf("Running timer: {title}", { title: timer.title })} onClick={() => s.openCard(timer.cardId, timer.boardId)}>
        {formatClock((Date.now() - timer.startedAt) / 1000)}
      </button>
      <IconButton
        icon={Square}
        label={tr("Stop timer")}
        size={12}
        className="h-6 w-6 text-accent"
        onClick={async () => {
          await s.run(() => api.stopTimer());
          await Promise.all([s.refreshTimer(), s.reloadBoard()]);
        }}
      />
    </div>
  );
}

function PomodoroChip() {
  const p = useStore((s) => s.pomodoro);
  const set = useStore((s) => s.set);
  const [, tick] = useState(0);
  useEffect(() => {
    if (!p.endsAt) return;
    const t = window.setInterval(() => tick((x) => x + 1), 1000);
    return () => window.clearInterval(t);
  }, [p.endsAt]);
  if (!p.endsAt) return null;
  return (
    <button
      onClick={() => set({ focusOpen: true })}
      title={tr("Open focus mode")}
      className="mr-1 flex h-8 items-center gap-1.5 rounded-md border border-line-strong px-2 text-[12.5px] tabular-nums text-muted hover:text-fg"
    >
      <Zap size={13} className={p.mode === "work" ? "text-accent" : ""} />
      {formatClock((p.endsAt - Date.now()) / 1000)}
    </button>
  );
}

const VIEWS: { id: BoardViewKind; label: string; icon: typeof Kanban }[] = [
  { id: "kanban", label: tr("Board"), icon: Kanban },
  { id: "table", label: tr("Table"), icon: Table2 },
  { id: "list", label: tr("List"), icon: ListIcon },
  { id: "calendar", label: tr("Calendar"), icon: CalendarDays },
  { id: "timeline", label: tr("Timeline"), icon: GanttChart },
  { id: "dashboard", label: tr("Dashboard"), icon: LayoutDashboard },
  { id: "workload", label: tr("Workload"), icon: Users },
];

/** Second header row for boards: view switcher and board actions. */
/** Avatars of community members who have this board open. */
function BoardPresence({ boardId }: { boardId: number }) {
  const here = usePresence(boardId);
  const members = useStore((s) => s.members);
  if (!here.length) return null;
  return (
    <div className="anim-fade mr-1 flex -space-x-1.5" title={`${here.map((p) => p.name).join(", ")} ${here.length === 1 ? "is" : "are"} here`}>
      {here.slice(0, 5).map((p) => {
        const m = members.find((x) => x.id === p.memberId);
        return (
          <span key={p.uid} className="relative rounded-full ring-2 ring-app">
            <Avatar name={p.name} color={m?.color ?? "sky"} src={m?.avatar || undefined} size={22} />
            <span className="absolute -bottom-0.5 -right-0.5 h-2 w-2 rounded-full bg-emerald-400 ring-2 ring-app" />
          </span>
        );
      })}
      {here.length > 5 && <span className="flex h-[22px] w-[22px] items-center justify-center rounded-full bg-hover text-[10px] ring-2 ring-app">+{here.length - 5}</span>}
    </div>
  );
}

export function BoardToolbar() {
  // Actions from the store, plus only the data this toolbar shows (so toasts and timer ticks don't re-render it).
  const s = { ...useStore.getState(), ...useStore(useShallow((x) => ({ board: x.board, boardView: x.boardView, activityOpen: x.activityOpen, community: x.community }))) };
  const canEdit = useCanEdit();
  const shared = useIsShared(s.board?.board.id);
  const board = s.board!.board;
  const [archivedOpen, setArchivedOpen] = useState(false);
  const [templateOpen, setTemplateOpen] = useState(false);
  const [dupOpen, setDupOpen] = useState(false);
  const [accessOpen, setAccessOpen] = useState(false);
  const exportFile = async (kind: "json" | "csv" | "ics") => {
    const path = await saveDialog({
      defaultPath: `${board.name.replace(/[\\/:*?"<>|]/g, "_")}.${kind}`,
      filters: [{ name: kind === "ics" ? "Calendar" : kind.toUpperCase(), extensions: [kind] }],
    });
    if (!path) return;
    const ok = await s.run(() =>
      (kind === "json" ? api.exportBoard(board.id, path) : kind === "csv" ? api.exportBoardCsv(board.id, path) : api.exportIcs(board.id, path)).then(() => true),
    );
    if (ok) s.notify(tf("Exported to {path}", { path }));
  };
  return (
    <div className="flex h-11 shrink-0 items-center gap-2 border-b border-line bg-app px-3">
      <div data-tour="views" className="flex min-w-0 items-center gap-0.5 overflow-x-auto">
        {VIEWS.map((v) => (
          <button
            key={v.id}
            onClick={() => s.setBoardView(v.id)}
            className={cn(
              "inline-flex h-8 items-center gap-1.5 rounded-md px-2.5 text-[13px] transition-colors",
              s.boardView === v.id ? "bg-hover font-medium text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
            )}
          >
            <v.icon size={14} strokeWidth={1.75} />
            {v.label}
          </button>
        ))}
      </div>
      <div className="flex-1" />
      {shared && <BoardPresence boardId={board.id} />}
      {shared && (
        <button
          onClick={() => s.setView("settings")}
          title={s.community?.pending ? "Waiting for an admin to approve your request" : s.community?.lastError ? `Sync issue: ${s.community.lastError}` : `Synced with ${s.community?.communityName ?? "community"}`}
          className="mr-1 inline-flex h-7 items-center gap-1.5 rounded-md border border-line px-2 text-xs text-muted hover:bg-hover hover:text-fg"
        >
          {s.community?.pending ? <Loader2 size={13} className="animate-spin text-sky-400" /> : s.community?.lastError ? <CloudOff size={13} className="text-amber-500" /> : <Cloud size={13} />}
          {tr("Shared")}
        </button>
      )}
      <BoardMembers />
      <FilterMenu />
      <IconButton icon={Activity} label={`${tr("Activity")} (A)`} active={s.activityOpen} onClick={() => s.set({ activityOpen: !s.activityOpen })} />
      {canEdit && <IconButton icon={Workflow} label={tr("Automations")} onClick={() => s.set({ boardSettings: "automations" })} />}
      <Popover align="right" width="w-60" trigger={({ toggle }) => <IconButton icon={MoreHorizontal} label={tr("Board menu")} onClick={toggle} />}>
        {(close) => (
          <>
            {canEdit && <MenuItem icon={Settings2} onClick={() => (close(), s.set({ boardSettings: "general" }))}>Board settings</MenuItem>}
            {canEdit && <MenuItem icon={Workflow} onClick={() => (close(), s.set({ boardSettings: "automations" }))}>Automations</MenuItem>}
            <MenuItem icon={Archive} onClick={() => (close(), setArchivedOpen(true))}>Archived items</MenuItem>
            <MenuSeparator />
            <MenuItem icon={Copy} onClick={() => (close(), setDupOpen(true))}>Duplicate board</MenuItem>
            <MenuItem icon={LayoutTemplate} onClick={() => (close(), setTemplateOpen(true))}>Save as template</MenuItem>
            <MenuItem icon={Download} onClick={() => (close(), exportFile("json"))}>Export / share board file</MenuItem>
            <MenuItem icon={FileSpreadsheet} onClick={() => (close(), exportFile("csv"))}>Export as CSV</MenuItem>
            <MenuItem icon={CalendarDays} onClick={() => (close(), exportFile("ics"))}>Export calendar (.ics)</MenuItem>
            {(s.community?.communities ?? []).some((x) => x.connected && !x.revoked) && (
              <>
                <MenuSeparator />
                {shared ? (
                  <>
                    <MenuItem icon={Users} onClick={() => (close(), setAccessOpen(true))}>Who has access…</MenuItem>
                    <MenuItem
                      icon={CloudOff}
                      onClick={() => {
                        close();
                        s.ask({
                          title: "Stop syncing this board?",
                          message: "This computer keeps a private copy. The board stays in the community for everyone else.",
                          action: "Stop syncing",
                          onConfirm: async () => {
                            await s.run(() => api.communityUnlinkBoard(board.id, false));
                            s.refreshCommunity();
                          },
                        });
                      }}
                    >
                      Stop syncing
                    </MenuItem>
                    {["owner", "admin"].includes(s.community?.communities.find((x) => x.boardIds.includes(board.id))?.role ?? "") && (
                      <MenuItem
                        icon={CloudOff}
                        danger
                        onClick={() => {
                          close();
                          s.ask({
                            title: "Remove from community?",
                            message: `"${board.name}" stops syncing for every member. Everyone keeps their own private copy.`,
                            action: "Remove for everyone",
                            onConfirm: async () => {
                              await s.run(() => api.communityUnlinkBoard(board.id, true));
                              s.refreshCommunity();
                            },
                          });
                        }}
                      >
                        Remove from community
                      </MenuItem>
                    )}
                  </>
                ) : (
                  (s.community?.communities ?? [])
                    .filter((x) => x.connected && !x.revoked && x.role !== "viewer")
                    .map((x) => (
                      <MenuItem
                        key={x.id}
                        icon={Cloud}
                        onClick={async () => {
                          close();
                          const ok = await s.run(() => api.communityShareBoard(board.id, x.id).then(() => true));
                          if (ok) {
                            await s.refreshCommunity();
                            s.notify(`Shared with ${x.name}`);
                          }
                        }}
                      >
                        Share with {x.name}
                      </MenuItem>
                    ))
                )}
              </>
            )}
            {canEdit && (
              <>
                <MenuSeparator />
                <MenuItem
                  icon={Archive}
                  onClick={async () => {
                    close();
                    if (!(await s.runOk(() => api.archiveBoard(board.id, true)))) return;
                    s.notify(tr("Board archived. Restore it from the Boards page."));
                    await s.refreshNav();
                    s.setView("home");
                  }}
                >
                  Archive board
                </MenuItem>
                <MenuItem
                  icon={Trash2}
                  danger
                  onClick={() => {
                    close();
                    s.ask({
                      title: "Delete board",
                      message: `"${board.name}" and all of its lists and cards will be permanently deleted.`,
                      action: "Delete board",
                      always: true,
                      onConfirm: async () => {
                        await s.run(() => api.deleteBoard(board.id));
                        await s.refreshNav();
                      },
                    });
                  }}
                >
                  Delete board
                </MenuItem>
              </>
            )}
          </>
        )}
      </Popover>
      {archivedOpen && <ArchivedModal boardId={board.id} onClose={() => setArchivedOpen(false)} />}
      {accessOpen && <BoardAccessModal boardId={board.id} onClose={() => setAccessOpen(false)} />}
      {templateOpen && <SaveTemplateModal boardId={board.id} defaultName={board.name} onClose={() => setTemplateOpen(false)} />}
      {dupOpen && <DuplicateModal boardId={board.id} defaultName={`${board.name} copy`} onClose={() => setDupOpen(false)} />}
    </div>
  );
}

function BoardMembers() {
  const members = useStore((s) => s.board?.members ?? []);
  const setView = useStore((s) => s.setView);
  if (!members.length) return null;
  return (
    <button onClick={() => setView("workspace")} title="Workspace members" className="mr-1 flex -space-x-1.5 rounded-md p-1 hover:bg-hover">
      {members.slice(0, 4).map((m) => (
        <Avatar key={m.member.id} name={m.member.name} color={m.member.color} src={m.member.avatar || undefined} size={22} title={`${m.member.name} · ${m.role}`} />
      ))}
      {members.length > 4 && <span className="flex h-[22px] w-[22px] items-center justify-center rounded-full bg-hover text-[10px] text-muted ring-2 ring-panel">+{members.length - 4}</span>}
    </button>
  );
}

const DUE_OPTIONS: [DueFilter, string][] = [
  ["any", "Any time"],
  ["overdue", "Overdue"],
  ["today", "Due today"],
  ["week", "Due within 7 days"],
  ["none", "No due date"],
];
const STATUS_OPTIONS: [StatusFilter, string][] = [
  ["all", "All"],
  ["open", "Open"],
  ["done", "Completed"],
];

function FilterMenu() {
  const { filters: f, setFilters, set, board, filterOpen, currentMemberId } = useStore(
    useShallow((x) => ({ filters: x.filters, setFilters: x.setFilters, set: x.set, board: x.board, filterOpen: x.filterOpen, currentMemberId: x.currentMemberId })),
  );
  const active = filtersActive(f);
  const count = f.priorities.length + f.labelIds.length + f.memberIds.length + (f.due !== "any" ? 1 : 0) + (f.status !== "all" ? 1 : 0) + (f.text ? 1 : 0);
  const toggle = <T,>(arr: T[], v: T) => (arr.includes(v) ? arr.filter((x) => x !== v) : [...arr, v]);
  const Chip = ({ on, onClick, children }: { on: boolean; onClick: () => void; children: React.ReactNode }) => (
    <button
      onClick={onClick}
      className={cn("inline-flex h-7 items-center gap-1.5 rounded-md border px-2 text-xs transition-colors", on ? "border-subtle bg-hover text-fg" : "border-line-strong text-muted hover:text-fg")}
    >
      {on && <Check size={12} />}
      {children}
    </button>
  );
  return (
    <Popover
      align="right"
      width="w-80"
      open={filterOpen}
      onOpenChange={(o) => set({ filterOpen: o })}
      trigger={({ toggle: t, open }) => (
        <Button variant={active ? "secondary" : "ghost"} icon={Filter} onClick={t} className={cn(open && "bg-hover")}>
          {tr("Filter")}{count > 0 && <span className="ml-0.5 rounded bg-primary px-1.5 text-[11px] text-primary-fg">{count}</span>}
        </Button>
      )}
    >
      <div className="max-h-[70vh] space-y-3 overflow-y-auto p-2">
        <Input placeholder="Filter cards by keyword…" value={f.text} onChange={(e) => setFilters({ text: e.target.value })} autoFocus />
        {board && board.members.length > 0 && (
          <div>
            <MenuLabel>Assignee</MenuLabel>
            <div className="flex flex-wrap gap-1.5 px-1">
              {currentMemberId && (
                <Chip on={f.memberIds.includes(currentMemberId)} onClick={() => setFilters({ memberIds: toggle(f.memberIds, currentMemberId) })}>Me</Chip>
              )}
              {board.members.filter((m) => m.member.id !== currentMemberId).map((m) => (
                <Chip key={m.member.id} on={f.memberIds.includes(m.member.id)} onClick={() => setFilters({ memberIds: toggle(f.memberIds, m.member.id) })}>
                  {m.member.name}
                </Chip>
              ))}
              <Chip on={f.memberIds.includes(0)} onClick={() => setFilters({ memberIds: toggle(f.memberIds, 0) })}>Unassigned</Chip>
            </div>
          </div>
        )}
        <div>
          <MenuLabel>Priority</MenuLabel>
          <div className="flex flex-wrap gap-1.5 px-1">
            {PRIORITIES.map((p, i) => (
              <Chip key={p} on={f.priorities.includes(i)} onClick={() => setFilters({ priorities: toggle(f.priorities, i) })}>{p}</Chip>
            ))}
          </div>
        </div>
        {board && board.labels.length > 0 && (
          <div>
            <MenuLabel>Labels</MenuLabel>
            <div className="flex flex-wrap gap-1.5 px-1">
              {board.labels.map((l) => (
                <Chip key={l.id} on={f.labelIds.includes(l.id)} onClick={() => setFilters({ labelIds: toggle(f.labelIds, l.id) })}>
                  <span className={cn("h-2 w-2 rounded-full", labelColor(l.color).dot)} />
                  {l.name || "Unnamed"}
                </Chip>
              ))}
            </div>
          </div>
        )}
        <div>
          <MenuLabel>Due date</MenuLabel>
          <div className="flex flex-wrap gap-1.5 px-1">
            {DUE_OPTIONS.slice(1).map(([v, l]) => (
              <Chip key={v} on={f.due === v} onClick={() => setFilters({ due: f.due === v ? "any" : v })}>{l}</Chip>
            ))}
          </div>
        </div>
        <div>
          <MenuLabel>Status</MenuLabel>
          <div className="flex flex-wrap gap-1.5 px-1">
            {STATUS_OPTIONS.map(([v, l]) => (
              <Chip key={v} on={f.status === v} onClick={() => setFilters({ status: v })}>{l}</Chip>
            ))}
          </div>
        </div>
        {active && (
          <Button variant="ghost" size="sm" icon={X} className="w-full" onClick={() => set({ filters: EMPTY_FILTERS })}>Clear filters</Button>
        )}
      </div>
    </Popover>
  );
}

function BoardAccessModal({ boardId, onClose }: { boardId: number; onClose: () => void }) {
  const s = useStore();
  const [info, setInfo] = useState<Awaited<ReturnType<typeof api.communityBoardAccess>> | null>(null);
  const [people, setPeople] = useState<CommunityMember[]>([]);
  const [access, setAccess] = useState<"everyone" | "restricted">("everyone");
  const [roles, setRoles] = useState<Record<string, string>>({});
  const { teams, supported: teamsSupported } = useTeams();
  const [teamRoles, setTeamRoles] = useState<Record<string, AccessRole | "none">>({});
  useEffect(() => {
    Promise.all([api.communityBoardAccess(boardId), api.communityMembers()])
      .then(([a, m]) => {
        setInfo(a);
        setPeople(m);
        setAccess(a.access);
        setRoles(Object.fromEntries(a.members.map((x) => [x.uid, x.role])));
        setTeamRoles(Object.fromEntries((a.teams ?? []).map((x) => [x.uid, x.role])));
      })
      .catch((e) => s.notify(errMsg(e)));
  }, [boardId]);
  const save = async () => {
    const members = Object.entries(roles).filter(([, r]) => r === "editor" || r === "viewer").map(([uid, role]) => ({ uid, role }));
    const chosenTeams = Object.entries(teamRoles).filter(([, r]) => r !== "none").map(([uid, role]) => ({ uid, role }));
    const ok = await s.run(() => api.communitySetBoardAccess(boardId, access, members, teamsSupported ? chosenTeams : undefined).then(() => true));
    if (ok) {
      const parts = [chosenTeams.length && `${chosenTeams.length} ${chosenTeams.length === 1 ? "team" : "teams"}`, members.length && `${members.length} ${members.length === 1 ? "person" : "people"}`].filter(Boolean);
      s.notify(access === "everyone" ? "Everyone in the community can see this board" : `Only ${parts.join(" and ") || "admins"} ${parts.length ? "(plus admins) " : ""}can see this board`);
      onClose();
    }
  };
  const manage = info?.canManage ?? false;
  const always = (m: CommunityMember) => m.role === "owner" || m.role === "admin" || m.uid === info?.createdBy;
  return (
    <Modal
      open
      onClose={onClose}
      title="Who has access"
      width="max-w-lg"
      footer={manage ? <><Button variant="ghost" onClick={onClose}>{tr("Cancel")}</Button><Button variant="primary" onClick={save}>{tr("Save")}</Button></> : <Button onClick={onClose}>{tr("Close")}</Button>}
    >
      {!info ? (
        <div className="shimmer m-5 h-32 rounded-lg" />
      ) : (
        <div className="space-y-4 p-5">
          {!manage && <p className="text-xs text-muted">Only admins and the person who shared this board can change who has access.</p>}
          <div className="grid grid-cols-2 gap-2">
            {(["everyone", "restricted"] as const).map((a) => (
              <button
                key={a}
                disabled={!manage}
                onClick={() => setAccess(a)}
                className={cn("rounded-lg border p-3 text-left transition-colors", access === a ? "border-accent bg-accent/10" : "border-line hover:bg-hover/40")}
              >
                <div className="text-[13px] font-medium">{a === "everyone" ? "Everyone in the community" : teamsSupported && teams?.length ? "Only teams and people I choose" : "Only people I choose"}</div>
                <div className="mt-0.5 text-xs text-muted">{a === "everyone" ? "Members edit, viewers read." : "Others won't see this board at all."}</div>
              </button>
            ))}
          </div>
          {access === "restricted" && !!teams?.length && (
            <div className="anim-drop space-y-1">
              <div className="px-2 text-[11px] font-semibold uppercase tracking-wide text-subtle">Teams</div>
              {teams.map((t) => (
                <TeamRoleRow key={t.uid} team={t} disabled={!manage} value={teamRoles[t.uid] ?? "none"} onChange={(r) => setTeamRoles((x) => ({ ...x, [t.uid]: r }))} />
              ))}
            </div>
          )}
          {access === "restricted" && (
            <div className="anim-drop max-h-72 space-y-1 overflow-y-auto">
              {!!teams?.length && <div className="px-2 text-[11px] font-semibold uppercase tracking-wide text-subtle">People</div>}
              {people.map((m) => (
                <div key={m.uid} className="flex items-center gap-3 rounded-md px-2 py-1.5 hover:bg-hover/40">
                  <Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={24} />
                  <span className="min-w-0 flex-1 truncate text-[13px]">{m.name}</span>
                  {always(m) ? (
                    <span className="text-xs text-subtle">{m.uid === info.createdBy ? "Shared it" : "Admin"} · always</span>
                  ) : (
                    <select
                      disabled={!manage}
                      value={roles[m.uid] ?? "none"}
                      onChange={(e) => setRoles((r) => ({ ...r, [m.uid]: e.target.value }))}
                      className="h-7 rounded-md border border-line-strong bg-card px-1.5 text-xs"
                    >
                      <option value="none">No access</option>
                      <option value="viewer">Can view</option>
                      {m.role !== "viewer" && <option value="editor">Can edit</option>}
                    </select>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}

function ArchivedModal({ boardId, onClose }: { boardId: number; onClose: () => void }) {
  const s = useStore();
  const [cards, setCards] = useState<Card[] | null>(null);
  const [lists, setLists] = useState<List[]>([]);
  const load = () =>
    Promise.all([api.listArchivedCards(boardId), api.listArchivedLists(boardId)])
      .then(([c, l]) => {
        setCards(c);
        setLists(l);
      })
      .catch((e) => s.notify(errMsg(e)));
  useEffect(() => {
    load();
  }, [boardId]);
  const listName = (id: number) => s.board?.lists.find((l) => l.id === id)?.name ?? lists.find((l) => l.id === id)?.name ?? "";
  const after = async (fn: () => Promise<unknown>) => {
    await s.run(fn);
    load();
    s.reloadBoard();
  };
  const [q, setQ] = useState("");
  const match = (t: string) => t.toLowerCase().includes(q.trim().toLowerCase());
  const shownLists = lists.filter((l) => match(l.name));
  const shownCards = (cards ?? []).filter((c) => match(c.title) || match(listName(c.listId)));
  const total = (cards?.length ?? 0) + lists.length;
  return (
    <Modal open onClose={onClose} title="Archived items" width="max-w-lg">
      {total > 0 && (
        <div className="flex items-center gap-2 border-b border-line px-4 py-2.5">
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder={`Search ${total} archived item${total === 1 ? "" : "s"}…`} className="flex-1" autoFocus />
          {shownCards.length > 1 && (
            <Button size="sm" icon={RotateCcw} onClick={() => after(async () => { for (const c of shownCards) await api.archiveCard(c.id, false); })}>
              Restore {shownCards.length}
            </Button>
          )}
        </div>
      )}
      <div className="max-h-[60vh] overflow-y-auto p-2">
        {cards && total === 0 && (
          <EmptyState icon={Archive} title="Nothing archived" description="Cards and lists you archive appear here so you can restore them later." />
        )}
        {total > 0 && shownLists.length + shownCards.length === 0 && <p className="px-3 py-6 text-center text-[13px] text-muted">No archived items match “{q}”.</p>}
        {shownLists.length > 0 && <MenuLabel>Lists</MenuLabel>}
        {shownLists.map((l) => (
          <div key={`l${l.id}`} className="group flex items-center gap-2 rounded-md px-3 py-2 hover:bg-hover/50">
            <div className="min-w-0 flex-1 truncate text-[13px] font-medium">{l.name}</div>
            <Button size="sm" icon={RotateCcw} onClick={() => after(() => api.archiveList(l.id, false))}>Restore</Button>
            <IconButton
              icon={Trash2}
              label={tr("Delete permanently")}
              className="h-7 w-7"
              size={14}
              onClick={() =>
                s.ask({
                  title: "Delete list",
                  message: `"${l.name}" and every card in it will be permanently deleted.`,
                  action: "Delete",
                  onConfirm: () => after(() => api.deleteList(l.id)),
                })
              }
            />
          </div>
        ))}
        {shownCards.length > 0 && <MenuLabel>Cards</MenuLabel>}
        {shownCards.map((c) => (
          <div key={c.id} className="flex items-center gap-2 rounded-md px-3 py-2 hover:bg-hover/50">
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13px]">{c.title}</div>
              <div className="text-xs text-subtle">in {listName(c.listId)}</div>
            </div>
            <Button size="sm" icon={RotateCcw} onClick={() => after(() => api.archiveCard(c.id, false))}>Restore</Button>
            <IconButton
              icon={Trash2}
              label={tr("Delete permanently")}
              className="h-7 w-7"
              size={14}
              onClick={() =>
                s.ask({
                  title: "Delete card",
                  message: `"${c.title}" will be permanently deleted.`,
                  action: "Delete",
                  onConfirm: () => after(() => api.deleteCard(c.id)),
                })
              }
            />
          </div>
        ))}
      </div>
    </Modal>
  );
}

function DuplicateModal({ boardId, defaultName, onClose }: { boardId: number; defaultName: string; onClose: () => void }) {
  const s = useStore();
  const [name, setName] = useState(defaultName);
  const [cards, setCards] = useState(true);
  const go = async () => {
    const id = await s.run(() => api.duplicateBoard(boardId, name, cards));
    if (id) {
      await s.refreshNav();
      await s.openBoard(id);
      onClose();
    }
  };
  return (
    <Modal open onClose={onClose} title="Duplicate board" footer={<><Button variant="ghost" onClick={onClose}>{tr("Cancel")}</Button><Button variant="primary" onClick={go} disabled={!name.trim()}>{tr("Duplicate")}</Button></>}>
      <div className="space-y-3 p-5">
        <Input value={name} onChange={(e) => setName(e.target.value)} autoFocus onKeyDown={(e) => e.key === "Enter" && go()} />
        <label className="flex items-center gap-2 text-[13px]">
          <input type="checkbox" checked={cards} onChange={(e) => setCards(e.target.checked)} />
          Copy cards, checklists, labels and custom field values
        </label>
      </div>
    </Modal>
  );
}

function SaveTemplateModal({ boardId, defaultName, onClose }: { boardId: number; defaultName: string; onClose: () => void }) {
  const s = useStore();
  const [name, setName] = useState(`${defaultName} template`);
  const [desc, setDesc] = useState("");
  const [cards, setCards] = useState(false);
  const save = async () => {
    const ok = await s.run(() => api.saveBoardAsTemplate(boardId, name, desc, cards).then(() => true));
    if (ok) {
      s.notify("Template saved");
      onClose();
    }
  };
  return (
    <Modal open onClose={onClose} title="Save as template" footer={<><Button variant="ghost" onClick={onClose}>{tr("Cancel")}</Button><Button variant="primary" onClick={save} disabled={!name.trim()}>Save template</Button></>}>
      <div className="space-y-3 p-5">
        <label className="block space-y-1.5">
          <span className="text-xs text-muted">Name</span>
          <Input value={name} onChange={(e) => setName(e.target.value)} autoFocus />
        </label>
        <label className="block space-y-1.5">
          <span className="text-xs text-muted">Description</span>
          <Input value={desc} onChange={(e) => setDesc(e.target.value)} placeholder="Optional" />
        </label>
        <label className="flex items-center gap-2 text-[13px]">
          <input type="checkbox" checked={cards} onChange={(e) => setCards(e.target.checked)} />
          Include cards and checklists (project template)
        </label>
      </div>
    </Modal>
  );
}
