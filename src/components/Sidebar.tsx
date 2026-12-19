import {
  ChevronDown,
  ChevronRight,
  Cloud,
  Columns3,
  LayoutTemplate,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  Plus,
  Settings,
  Star,
  Trash2,
  Home,
  CheckSquare,
  CalendarCheck,
  Target,
  Inbox,
  Search,
  BarChart3,
  Archive,
  Users,
  Share2,
  CloudOff,
} from "lucide-react";
import { useState } from "react";
import { openSettingsPage } from "./SettingsView";
import { communityTabRequest } from "./Community";
import { api } from "../lib/api";
import { useStore } from "../lib/store";
import { useShallow } from "zustand/react/shallow";
import { cn, swatch } from "../lib/utils";
import { Avatar, IconButton, InlineEdit, MenuItem, Popover, MenuSeparator, Input, useContextMenu } from "./ui";
import { t as tr } from "../lib/i18n";

function NavItem({
  icon: Icon,
  label,
  active,
  onClick,
  collapsed,
  onContextMenu,
  trailing,
  tour,
}: {
  tour?: string;
  icon: typeof Home;
  label: string;
  active?: boolean;
  onClick: () => void;
  collapsed: boolean;
  onContextMenu?: (e: React.MouseEvent) => void;
  trailing?: React.ReactNode;
}) {
  return (
    <button
      data-tour={tour}
      onClick={onClick}
      onContextMenu={onContextMenu}
      title={collapsed ? label : undefined}
      className={cn(
        "group flex h-8 w-full items-center gap-2.5 rounded-md text-[13px] transition-colors",
        collapsed ? "justify-center" : "px-2.5",
        active ? "bg-hover text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
      )}
    >
      <Icon size={16} strokeWidth={1.75} className="shrink-0" />
      {!collapsed && <span className="flex-1 truncate text-left">{label}</span>}
      {!collapsed && trailing}
    </button>
  );
}

export function Sidebar() {
  // Actions plus only the data the sidebar shows, so card edits and toasts don't re-render it.
  const s = {
    ...useStore.getState(),
    ...useStore(
      useShallow((x) => ({
        view: x.view, workspaces: x.workspaces, community: x.community, workspaceId: x.workspaceId, boards: x.boards, boardId: x.boardId,
        unread: x.unread, sidebarCollapsed: x.sidebarCollapsed, members: x.members, currentMemberId: x.currentMemberId,
      })),
    ),
  };
  const ctx = useContextMenu((c) => c.open);
  const collapsed = s.sidebarCollapsed;
  const ws = s.workspaces.find((w) => w.id === s.workspaceId);
  const wsBoards = s.boards.filter((b) => b.workspaceId === s.workspaceId && !b.archived);
  const starred = s.boards.filter((b) => b.starred && !b.archived);
  const me = s.members.find((m) => m.id === s.currentMemberId);
  const [newWs, setNewWs] = useState("");
  const [renaming, setRenaming] = useState(false);

  const toggle = () => {
    s.set({ sidebarCollapsed: !collapsed });
    api.setSetting("sidebarCollapsed", String(!collapsed)).catch(() => {});
  };

  const createWorkspace = async (close: () => void) => {
    const name = newWs.trim();
    if (!name) return;
    const w = await s.run(() => api.createWorkspace(name));
    if (w) {
      setNewWs("");
      close();
      await s.refreshNav();
      s.selectWorkspace(w.id);
    }
  };

  const deleteWorkspace = () => {
    if (!ws) return;
    s.ask({
      title: "Delete workspace",
      message: `"${ws.name}" and all of its boards, lists and cards will be permanently deleted.`,
      action: "Delete workspace",
      always: true,
      onConfirm: async () => {
        await s.run(() => api.deleteWorkspace(ws.id));
        await s.refreshNav();
        const next = useStore.getState().workspaces[0];
        if (next) s.selectWorkspace(next.id);
        else s.set({ workspaceId: null, view: "home", board: null, boardId: null });
      },
    });
  };

  const boardMenu = (e: React.MouseEvent, id: number, isStarred: boolean) =>
    ctx(e, [
      { label: "Open", icon: Columns3, onClick: () => s.openBoard(id) },
      {
        label: isStarred ? "Unstar" : "Star",
        icon: Star,
        onClick: async () => {
          await s.run(() => api.toggleStarBoard(id));
          s.refreshNav();
        },
      },
      {
        label: "Archive",
        icon: Archive,
        onClick: async () => {
          await s.run(() => api.archiveBoard(id, true));
          s.refreshNav();
        },
      },
      { separator: true },
      {
        label: "Delete board",
        icon: Trash2,
        danger: true,
        onClick: () =>
          s.ask({
            title: "Delete board",
            message: "This board and all of its lists and cards will be permanently deleted.",
            action: "Delete board",
            always: true,
            onConfirm: async () => {
              await s.run(() => api.deleteBoard(id));
              s.refreshNav();
            },
          }),
      },
    ]);

  const linked = s.community?.linkedBoardIds ?? [];
  const groups = (s.community?.communities ?? []).filter((c) => c.connected);
  const openKey = (id: number) => (id === 1 ? "sharedOpen" : `sharedOpen-${id}`);
  const [closedShared, setClosedShared] = useState<number[]>(() => [1, 2, 3, 4, 5, 6, 7, 8].filter((id) => localStorage.getItem(openKey(id)) === "0"));
  const toggleShared = (id: number) => {
    const closed = closedShared.includes(id);
    localStorage.setItem(openKey(id), closed ? "1" : "0");
    setClosedShared(closed ? closedShared.filter((x) => x !== id) : [...closedShared, id]);
  };
  const [closedWs, setClosedWs] = useState<number[]>(() => {
    try {
      return JSON.parse(localStorage.getItem("sharedWsClosed") ?? "[]");
    } catch {
      return [];
    }
  });
  const toggleWs = (id: number) => {
    const next = closedWs.includes(id) ? closedWs.filter((x) => x !== id) : [...closedWs, id];
    localStorage.setItem("sharedWsClosed", JSON.stringify(next));
    setClosedWs(next);
  };
  const connected = (s.community?.communities ?? []).filter((c) => c.connected && c.role !== "viewer");
  const sharedIn = (wsId: number) => (s.community?.communities ?? []).find((c) => c.sharedWorkspaceIds.includes(wsId));
  const shareWorkspace = async (wsId: number, community: number) => {
    const ok = await s.run(async () => (await api.communityShareWorkspace(wsId, community), true));
    if (ok) {
      await s.refreshCommunity();
      s.notify("Workspace shared. Its boards, and any you add later, sync with the community.");
    }
  };
  const unshareWorkspace = (wsId: number) => {
    const c = sharedIn(wsId);
    s.ask({
      title: "Stop sharing workspace",
      message: `This computer stops syncing the workspace's boards with ${c?.name ?? "the community"}, and boards you add later stay private. Members keep the copies they already have.`,
      action: "Stop sharing",
      onConfirm: async () => {
        await s.run(() => api.communityUnshareWorkspace(wsId, true));
        await s.refreshCommunity();
      },
    });
  };
  const sharedWsMenu = (e: React.MouseEvent, wsId: number, community: number) => {
    const w = s.workspaces.find((x) => x.id === wsId);
    if (!w) return;
    ctx(e, [
      { label: "Open workspace", icon: Columns3, onClick: () => s.selectWorkspace(wsId) },
      ...(w.community == null && sharedIn(wsId)
        ? [{ label: "Stop sharing workspace", icon: CloudOff, danger: true, onClick: () => unshareWorkspace(wsId) }]
        : w.community == null
          ? [{ label: "Share whole workspace", icon: Share2, onClick: () => shareWorkspace(wsId, community) }]
          : []),
    ]);
  };
  return (
    <aside
      data-tour="sidebar"
      className={cn(
        "flex h-full shrink-0 flex-col border-r border-line bg-panel transition-[width] duration-150",
        collapsed ? "w-14" : "w-64",
      )}
    >
      {/* Workspace switcher */}
      <div className={cn("flex h-12 items-center border-b border-line", collapsed ? "justify-center" : "gap-1 px-2")}>
        {!collapsed && (
          <Popover
            width="w-60"
            className="min-w-0 flex-1"
            trigger={({ toggle: t }) =>
              renaming && ws ? (
                <InlineEdit
                  autoEdit
                  value={ws.name}
                  inputClassName="h-8 text-[13px] font-semibold"
                  onSave={async (v) => {
                    setRenaming(false);
                    await s.run(() => api.renameWorkspace(ws.id, v));
                    s.refreshNav();
                  }}
                  onCancel={() => setRenaming(false)}
                />
              ) : (
                <button
                  onClick={t}
                  className="flex h-8 w-full items-center gap-2 rounded-md px-2 hover:bg-hover"
                >
                  <span className={cn("flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-[11px] font-semibold", ws && ws.color !== "slate" ? `${swatch(ws.color)} text-white` : "bg-primary text-primary-fg")}>
                    {(ws?.name ?? "?").slice(0, 1).toUpperCase()}
                  </span>
                  <span className="flex-1 truncate text-left text-[13px] font-semibold">{ws?.name ?? "No workspace"}</span>
                  <ChevronDown size={14} className="text-muted" />
                </button>
              )
            }
          >
            {(close) => (
              <>
                <div className="px-2 pb-1 pt-1.5 text-[11px] font-medium uppercase tracking-wide text-subtle">Workspaces</div>
                <div className="max-h-60 overflow-y-auto">
                  {s.workspaces.map((w) => (
                    <MenuItem
                      key={w.id}
                      active={w.id === s.workspaceId}
                      onClick={() => {
                        s.selectWorkspace(w.id);
                        close();
                      }}
                    >
                      <span className="inline-flex items-center gap-2">
                        {w.starred && <Star size={12} className="fill-current text-muted" />}
                        {w.name}
                      </span>
                    </MenuItem>
                  ))}
                </div>
                {ws && (
                  <>
                    <MenuSeparator />
                    <MenuItem
                      icon={Users}
                      onClick={() => {
                        close();
                        s.setView("workspace");
                      }}
                    >
                      Workspace settings & members
                    </MenuItem>
                    <MenuItem
                      icon={Star}
                      onClick={async () => {
                        close();
                        await s.run(() => api.toggleStarWorkspace(ws.id));
                        s.refreshNav();
                      }}
                    >
                      {ws.starred ? "Remove from favorites" : "Add to favorites"}
                    </MenuItem>
                    {ws.community == null && sharedIn(ws.id) && (
                      <MenuItem
                        icon={CloudOff}
                        onClick={() => {
                          close();
                          unshareWorkspace(ws.id);
                        }}
                      >
                        Stop sharing with {sharedIn(ws.id)!.name}
                      </MenuItem>
                    )}
                    {ws.community == null &&
                      !sharedIn(ws.id) &&
                      connected.map((c) => (
                        <MenuItem
                          key={c.id}
                          icon={Share2}
                          onClick={() => {
                            close();
                            shareWorkspace(ws.id, c.id);
                          }}
                        >
                          {connected.length > 1 ? `Share workspace with ${c.name}` : "Share workspace with community"}
                        </MenuItem>
                      ))}
                    <MenuItem
                      icon={Pencil}
                      onClick={() => {
                        close();
                        setRenaming(true);
                      }}
                    >
                      Rename workspace
                    </MenuItem>
                    <MenuItem
                      icon={Trash2}
                      danger
                      onClick={() => {
                        close();
                        deleteWorkspace();
                      }}
                    >
                      Delete workspace
                    </MenuItem>
                  </>
                )}
                <MenuSeparator />
                <form
                  className="flex gap-1 p-1"
                  onSubmit={(e) => {
                    e.preventDefault();
                    createWorkspace(close);
                  }}
                >
                  <Input placeholder="New workspace" value={newWs} onChange={(e) => setNewWs(e.target.value)} className="h-7" />
                  <IconButton icon={Plus} label={tr("Create workspace")} type="submit" className="h-7 w-7" />
                </form>
              </>
            )}
          </Popover>
        )}
        <IconButton icon={collapsed ? PanelLeftOpen : PanelLeftClose} label={tr("Toggle sidebar (Ctrl+B)")} onClick={toggle} />
      </div>

      <nav className="flex-1 overflow-y-auto overflow-x-hidden p-2">
        <div className="space-y-0.5">
          <NavItem
            icon={Home}
            label={tr("Boards")}
            collapsed={collapsed}
            active={s.view === "home"}
            onClick={() => s.setView("home")}
          />
          <NavItem icon={CheckSquare} label={tr("My tasks")} collapsed={collapsed} active={s.view === "mytasks"} onClick={() => s.setView("mytasks")} />
          <NavItem icon={CalendarCheck} label={tr("Planner")} collapsed={collapsed} active={s.view === "planner"} onClick={() => s.setView("planner")} />
          <NavItem icon={Target} label={tr("Goals")} collapsed={collapsed} active={s.view === "goals"} onClick={() => s.setView("goals")} />
          <NavItem
            icon={Inbox}
            label={tr("Inbox")}
            collapsed={collapsed}
            active={s.view === "inbox"}
            onClick={() => s.setView("inbox")}
            trailing={s.unread > 0 && <span className="rounded bg-hover px-1.5 text-[11px] tabular-nums text-fg">{s.unread}</span>}
          />
          <NavItem icon={Search} label={tr("Search")} collapsed={collapsed} active={s.view === "search"} onClick={() => s.setView("search")} />
          <NavItem icon={BarChart3} label={tr("Analytics")} collapsed={collapsed} active={s.view === "analytics"} onClick={() => s.setView("analytics")} />
          <NavItem
            icon={LayoutTemplate}
            label={tr("Templates")}
            collapsed={collapsed}
            active={s.view === "templates"}
            onClick={() => s.setView("templates")}
          />
        </div>

        {starred.length > 0 && (
          <Section title={tr("Starred")} collapsed={collapsed}>
            {starred.map((b) => (
              <NavItem
                key={b.id}
                icon={Star}
                label={b.name}
                collapsed={collapsed}
                active={s.view === "board" && s.boardId === b.id}
                onClick={() => s.openBoard(b.id)}
                onContextMenu={(e) => boardMenu(e, b.id, true)}
              />
            ))}
          </Section>
        )}

        {groups.map((g) => {
          const shared = s.boards.filter((b) => g.boardIds.includes(b.id) && !b.archived);
          // Group the community's boards by workspace; whole shared workspaces show even when empty.
          const wsIds = [...new Set([...g.sharedWorkspaceIds, ...shared.map((b) => b.workspaceId)])];
          const wsGroups = wsIds
            .map((id) => ({ ws: s.workspaces.find((w) => w.id === id), boards: shared.filter((b) => b.workspaceId === id).sort((a, b) => a.name.localeCompare(b.name)) }))
            .filter((x) => x.ws)
            .sort((a, b) => a.ws!.name.localeCompare(b.ws!.name));
          return (
          <Section
            key={g.id}
            title={g.name ? `Shared · ${g.name}` : "Shared"}
            collapsed={collapsed}
            open={!closedShared.includes(g.id)}
            onToggle={() => toggleShared(g.id)}
            action={
              <span className="relative inline-flex">
                <IconButton
                  icon={Users}
                  label={g.pendingRequests ? `${g.pendingRequests} join ${g.pendingRequests === 1 ? "request" : "requests"} waiting` : tr("Community settings")}
                  className="h-6 w-6"
                  size={13}
                  onClick={async () => {
                    const st = await api.communitySelect(g.id).catch(() => null);
                    if (st) useStore.setState({ community: st });
                    if (g.pendingRequests) communityTabRequest("members");
                    openSettingsPage("community");
                  }}
                />
                {!!g.pendingRequests && (
                  <span key={g.pendingRequests} className="anim-pop pointer-events-none absolute -right-1 -top-1 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-accent px-[3px] text-[9px] font-bold leading-none text-accent-fg ring-2 ring-app">
                    {g.pendingRequests}
                  </span>
                )}
              </span>
            }
          >
            {wsGroups.map(({ ws: w, boards }) => {
              const open = !closedWs.includes(w!.id);
              const whole = g.sharedWorkspaceIds.includes(w!.id) || w!.community != null;
              return (
                <div key={w!.id}>
                  {!collapsed && (
                    <button
                      onClick={() => toggleWs(w!.id)}
                      onContextMenu={(e) => sharedWsMenu(e, w!.id, g.id)}
                      title={whole ? "Whole workspace shared" : "Some boards shared"}
                      className="group flex h-7 w-full items-center gap-2 rounded-md px-2 text-[12.5px] text-muted hover:bg-hover/60 hover:text-fg"
                    >
                      <ChevronRight size={12} className={cn("shrink-0 transition-transform duration-200", open && "rotate-90")} />
                      <span className={cn("flex h-4 w-4 shrink-0 items-center justify-center rounded text-[9px] font-semibold", w!.color !== "slate" ? `${swatch(w!.color)} text-white` : "bg-primary text-primary-fg")}>
                        {w!.name.slice(0, 1).toUpperCase()}
                      </span>
                      <span className="flex-1 truncate text-left font-medium">{w!.name}</span>
                      <span className="text-[11px] tabular-nums text-subtle">{boards.length}</span>
                    </button>
                  )}
                  {(open || collapsed) && (
                    <div className={cn("space-y-0.5", !collapsed && "ml-3 border-l border-line pl-1.5")}>
                      {boards.map((b) => (
                        <NavItem
                          key={b.id}
                          icon={Cloud}
                          label={b.name}
                          collapsed={collapsed}
                          active={s.view === "board" && s.boardId === b.id}
                          onClick={() => s.openBoard(b.id)}
                          onContextMenu={(e) => boardMenu(e, b.id, b.starred)}
                        />
                      ))}
                      {boards.length === 0 && !collapsed && <p className="px-2.5 py-1 text-xs text-subtle">No boards yet</p>}
                    </div>
                  )}
                </div>
              );
            })}
            {wsGroups.length === 0 && !collapsed && <p className="px-2.5 py-1.5 text-xs text-subtle">Nothing shared yet. Share a workspace from the workspace menu, or one board from its ⋯ menu.</p>}
          </Section>
          );
        })}

        <Section
          title={tr("Boards")}
          collapsed={collapsed}
          action={
            ws && <IconButton data-tour="new-board" icon={Plus} label={tr("New board")} className="h-6 w-6" size={14} onClick={() => s.set({ newBoardOpen: true })} />
          }
        >
          {wsBoards.map((b) => (
            <NavItem
              key={b.id}
              icon={Columns3}
              label={b.name}
              collapsed={collapsed}
              active={s.view === "board" && s.boardId === b.id}
              onClick={() => s.openBoard(b.id)}
              onContextMenu={(e) => boardMenu(e, b.id, b.starred)}
              trailing={linked.includes(b.id) ? <span title="Shared with your community"><Cloud size={13} className="text-subtle" /></span> : undefined}
            />
          ))}
          {wsBoards.length === 0 && !collapsed && <p className="px-2.5 py-1.5 text-xs text-subtle">No boards yet</p>}
        </Section>
      </nav>

      <div className="space-y-0.5 border-t border-line p-2">
        {me && (
          <button
            onClick={() => s.setView("settings")}
            title={collapsed ? `Signed in locally as ${me.name}` : undefined}
            className={cn("flex h-9 w-full items-center gap-2.5 rounded-md text-[13px] text-muted hover:bg-hover/60 hover:text-fg", collapsed ? "justify-center" : "px-2")}
          >
            <Avatar name={me.name} color={me.color} src={me.avatar || undefined} size={22} className="ring-0" />
            {!collapsed && (
              <span className="min-w-0 flex-1 text-left">
                <span className="block truncate text-fg">{me.name}</span>
                <span className="block text-[11px] text-subtle">Local profile</span>
              </span>
            )}
          </button>
        )}
        <NavItem
          tour="settings"
          icon={Settings}
          label={tr("Settings")}
          collapsed={collapsed}
          active={s.view === "settings"}
          onClick={() => s.setView("settings")}
        />
      </div>
    </aside>
  );
}

function Section({
  title,
  children,
  collapsed,
  action,
  open = true,
  onToggle,
}: {
  title: string;
  children: React.ReactNode;
  collapsed: boolean;
  action?: React.ReactNode;
  /** Collapsible sections pass open + onToggle. */
  open?: boolean;
  onToggle?: () => void;
}) {
  return (
    <div className="mt-5">
      {collapsed ? (
        <div className="mx-2 mb-2 h-px bg-line" />
      ) : (
        <div className="mb-1 flex h-6 items-center justify-between pl-2.5 pr-1">
          {onToggle ? (
            <button onClick={onToggle} className="flex min-w-0 items-center gap-1 text-[11px] font-medium uppercase tracking-wide text-subtle hover:text-fg">
              <ChevronRight size={12} className={cn("shrink-0 transition-transform duration-200", open && "rotate-90")} />
              <span className="truncate">{title}</span>
            </button>
          ) : (
            <span className="text-[11px] font-medium uppercase tracking-wide text-subtle">{title}</span>
          )}
          {action}
        </div>
      )}
      {(open || collapsed) && <div className={cn("space-y-0.5", onToggle && "anim-drop")}>{children}</div>}
    </div>
  );
}
