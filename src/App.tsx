import { listen } from "@tauri-apps/api/event";
import { isPermissionGranted, sendNotification } from "@tauri-apps/plugin-notification";
import { X } from "lucide-react";
import { useEffect, useRef } from "react";
import { useShallow } from "zustand/react/shallow";
import { BoardView } from "./components/board/BoardView";
import { CardModal } from "./components/CardModal";
import { AnalyticsView, InboxView, MyTasksView, PlannerView, SearchView, WorkspaceView } from "./components/Pages";
import { GoalsView } from "./components/Goals";
import { blobsChanged } from "./lib/images";
import { FocusMode, QuickCapture, usePomodoroTicker } from "./components/Productivity";
import { SearchPalette } from "./components/SearchPalette";
import { SettingsView } from "./components/SettingsView";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { anyLayerOpen, ContextMenuHost, IconButton } from "./components/ui";
import { TooltipHost, useNativeMenuReplacement } from "./components/ui/pickers";
import { UpdateBanner, UpdateOverlay } from "./components/UpdateBanner";
import { startUpdateChecks } from "./lib/updater";
import { ConfirmDialog, HomeView, NewBoardDialog, ShortcutsModal, TemplatesView } from "./components/Views";
import { api, type BoardViewKind, type Presence } from "./lib/api";
import { bindings, comboFromEvent, SHORTCUT_DEFS } from "./lib/shortcuts";
import { canEditBoard, THEME_TOKENS, useIsLight, useStore } from "./lib/store";
import { Tour } from "./components/Tour";
import { ACCENTS, isTyping } from "./lib/utils";
import { t as tr } from "./lib/i18n";


async function desktopNotify(title: string, body: string) {
  try {
    if (await isPermissionGranted()) sendNotification({ title, body });
  } catch {
    /* notifications unavailable */
  }
}

const KIND_SETTING: Record<string, "notifyDue" | "notifyMentions" | "notifyAssigned" | "notifyAutomation"> = {
  due: "notifyDue", overdue: "notifyDue", mention: "notifyMentions", assigned: "notifyAssigned", automation: "notifyAutomation", unblocked: "notifyAssigned",
};

export default function App() {
  // Subscribe only to what App itself shows: toasts, presence and timer ticks don't re-render the whole tree.
  const s = useStore(
    useShallow((x) => ({
      ready: x.ready, settings: x.settings, currentMemberId: x.currentMemberId, connected: !!x.community?.connected,
      openCardId: x.openCardId, boardId: x.board?.board.id ?? null, hasBoard: !!x.board, view: x.view, searchOpen: x.searchOpen,
      newBoardOpen: x.newBoardOpen, shortcutsOpen: x.shortcutsOpen, captureOpen: x.captureOpen, focusOpen: x.focusOpen, toast: x.toast,
    })),
  );
  const st0 = useStore.getState();
  useNativeMenuReplacement();

  useEffect(() => {
    st0.init();
  }, []);

  // Background update checks
  useEffect(() => startUpdateChecks(() => useStore.getState().settings.autoUpdate), []);

  // Theme, accent and motion
  const theme = s.settings.theme;
  const custom = theme === "custom" ? s.settings.customTheme : null;
  const light = useIsLight();
  const customKey = custom ? JSON.stringify(custom) : "";
  useEffect(() => {
    const el = document.documentElement;
    el.classList.add("theme-fade");
    const t = window.setTimeout(() => el.classList.remove("theme-fade"), 320);
    el.classList.toggle("light", light);
    el.classList.toggle("dark", !light);
    el.classList.toggle("reduce-motion", s.settings.reduceMotion);
    for (const [k] of THEME_TOKENS) {
      if (custom) el.style.setProperty(`--c-${k}`, custom.colors[k]);
      else el.style.removeProperty(`--c-${k}`);
    }
    if (custom) {
      el.style.setProperty("--c-primary", custom.colors.fg);
      el.style.setProperty("--c-primary-fg", custom.colors.app);
    } else {
      el.style.removeProperty("--c-primary");
      el.style.removeProperty("--c-primary-fg");
      const acc = ACCENTS[s.settings.accent] ?? ACCENTS.neutral;
      el.style.setProperty("--c-accent", light ? acc.light : acc.dark);
    }
    // Text on accent-colored badges: dark on light accents, white on dark ones.
    const accent = getComputedStyle(el).getPropertyValue("--c-accent").trim();
    el.style.setProperty("--c-accent-fg", isLightColor(accent) ? "#111111" : "#ffffff");
    return () => window.clearTimeout(t);
  }, [light, theme, customKey, s.settings.accent, s.settings.reduceMotion]);

  // Notifications: reminders + desktop alerts for new unread items.
  const lastSeen = useRef<number | null>(null);
  useEffect(() => {
    if (!s.ready) return;
    const poll = async () => {
      const st = useStore.getState();
      try {
        if (st.settings.notifyDue) {
          await api.checkReminders();
        }
        const list = await api.listNotifications(50);
        const maxId = list.reduce((m, n) => Math.max(m, n.id), 0);
        if (lastSeen.current !== null && st.settings.desktopNotifications) {
          for (const n of list.filter((x) => x.id > lastSeen.current! && !x.read).slice(0, 5)) {
            const k = KIND_SETTING[n.kind];
            if (!k || st.settings[k]) desktopNotify(n.title, n.body);
          }
        }
        lastSeen.current = Math.max(lastSeen.current ?? 0, maxId);
        useStore.setState({ unread: (await api.listNotifications(200)).filter((x) => !x.read).length });
      } catch {
        /* background polling errors are non-fatal */
      }
    };
    poll();
    const t = window.setInterval(poll, 30_000);
    // Synced changes (an assignment, a join request) can add notifications: show them right away.
    window.addEventListener("tally:check-notifications", poll);
    return () => {
      window.clearInterval(t);
      window.removeEventListener("tally:check-notifications", poll);
    };
  }, [s.ready, s.currentMemberId]);

  // Presence: tell the community which shared board/card is open (heartbeat keeps it fresh).
  const boardId = s.boardId;
  useEffect(() => {
    if (!s.connected) return;
    const send = () => api.communityPresence(boardId, s.openCardId, false).catch(() => {});
    send();
    const t = window.setInterval(send, 25_000);
    return () => window.clearInterval(t);
  }, [boardId, s.openCardId, s.connected]);
  useEffect(() => {
    const bye = () => api.communityPresence(null, null, false, true).catch(() => {});
    window.addEventListener("beforeunload", bye);
    return () => window.removeEventListener("beforeunload", bye);
  }, []);

  // Community sync: refresh when other members change shared boards.
  useEffect(() => {
    const quick = listen("quick-add", () => useStore.setState({ captureOpen: true }));
    const files = listen("blobs-ready", () => blobsChanged());
    const presence = listen<Presence[]>("community-presence", (e) => useStore.setState({ presence: e.payload }));
    const changed = listen<{ boardIds: number[]; unlinked: number[] }>("community-changed", async (e) => {
      const st = useStore.getState();
      window.dispatchEvent(new Event("tally:check-notifications"));
      await st.refreshNav().catch(() => {});
      st.refreshMembers();
      if (st.board && e.payload.boardIds.includes(st.board.board.id)) await st.reloadBoard();
      if (e.payload.unlinked.length) {
        st.refreshCommunity();
        st.notify(tr("A shared board was removed from the community. Your local copy was kept."));
      }
    });
    const status = listen("community-status", async () => {
      const before = useStore.getState();
      const could = canEditBoard(before);
      await before.refreshCommunity();
      before.refreshMembers();
      if (before.board) await before.reloadBoard().catch(() => {});
      // Your role changed while this board is open: switch over now and say so.
      const now = useStore.getState();
      if (before.board && now.board?.board.id === before.board.board.id && canEditBoard(now) !== could) {
        if (could) now.set({ boardSettings: null, selected: [] });
        now.notify(tr(could ? "Your access changed: you can now only view this board" : "Your access changed: you can now edit this board"));
      }
      window.dispatchEvent(new Event("tally:check-notifications"));
    });
    return () => {
      changed.then((f) => f());
      quick.then((f) => f());
      files.then((f) => f());
      presence.then((f) => f());
      status.then((f) => f());
    };
  }, []);

  // Poll more often right after data changes so mentions/assignments surface quickly.
  const boardData = useStore((x) => x.board);
  useEffect(() => {
    if (s.ready) st0.refreshUnread();
  }, [boardData]);

  // A card left open without its board (e.g. the board was removed) would otherwise linger invisibly.
  useEffect(() => {
    if (s.openCardId !== null && !s.hasBoard) st0.set({ openCardId: null });
  }, [s.openCardId, s.hasBoard]);

  usePomodoroTicker(async (mode, cardId) => {
    const st = useStore.getState();
    if (mode === "work") {
      if (cardId) {
        await st.run(() => api.addTimeEntry(cardId, st.settings.pomodoroWork, "Focus session"));
        st.reloadBoard();
      }
      st.notify(tr("Focus session complete. Time for a break."));
      if (st.settings.desktopNotifications) desktopNotify(tr("Focus session complete"), tr("Time for a break."));
    } else {
      st.notify(tr("Break over. Ready for the next session?"));
      if (st.settings.desktopNotifications) desktopNotify(tr("Break over"), tr("Ready for the next focus session?"));
    }
  });

  // Keyboard shortcuts (customizable, with two-step "G T" sequences).
  useEffect(() => {
    let pending: string | null = null;
    let pendingTimer: number | undefined;
    const views: Record<string, BoardViewKind> = {
      viewKanban: "kanban", viewTable: "table", viewList: "list", viewCalendar: "calendar",
      viewTimeline: "timeline", viewDashboard: "dashboard", viewWorkload: "workload",
    };
    const runAction = (id: string, e: KeyboardEvent) => {
      const st = useStore.getState();
      e.preventDefault();
      switch (id) {
        case "palette": return st.set({ searchOpen: !st.searchOpen });
        case "capture": return st.set({ captureOpen: true });
        case "undo": return st.undo();
        case "redo": return st.redo();
        case "sidebar": {
          const v = !st.sidebarCollapsed;
          st.set({ sidebarCollapsed: v });
          return api.setSetting("sidebarCollapsed", String(v)).catch(() => {});
        }
        case "newBoard": return st.workspaceId && st.set({ newBoardOpen: true });
        case "settings": return st.setView("settings");
        case "focus": return st.set({ focusOpen: !st.focusOpen });
        case "myTasks": return st.setView("mytasks");
        case "planner": return st.setView("planner");
        case "inbox": return st.setView("inbox");
        case "home": return st.setView("home");
        case "help": return st.set({ shortcutsOpen: true });
        case "newCard": return st.board?.lists.length && st.set({ composeListId: st.board.lists[0].id, boardView: "kanban" });
        case "newList": return st.set({ addListOpen: true, boardView: "kanban" });
        case "filter": return st.set({ filterOpen: true });
        case "activity": return st.set({ activityOpen: !st.activityOpen });
        default:
          if (views[id]) st.setBoardView(views[id]);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      const st = useStore.getState();
      const combo = comboFromEvent(e);
      if (!combo) return;
      const b = bindings(st.settings.shortcuts);
      const typing = isTyping(e);
      // Rich text (descriptions, comments) keeps Ctrl+B / Ctrl+I / Ctrl+K and friends for editing.
      const el = e.target as HTMLElement | null;
      const richText = !!el && (el.tagName === "TEXTAREA" || el.isContentEditable);
      // Any open dialog, popover or picker (including ones with local state) pauses single-key shortcuts.
      const modal = anyLayerOpen();
      const hasMod = combo.includes("Ctrl+") || combo.includes("Alt+");
      for (const d of SHORTCUT_DEFS) {
        const steps = b[d.id].split(" ");
        const isSeq = steps.length === 2;
        const matchNow = isSeq ? pending !== null && pending.toLowerCase() === steps[0].toLowerCase() && combo.toLowerCase() === steps[1].toLowerCase() : combo.toLowerCase() === steps[0].toLowerCase();
        if (!matchNow) continue;
        const bindingHasMod = /Ctrl\+|Alt\+/.test(b[d.id]);
        if (typing && !bindingHasMod) continue;
        if (typing && (d.id === "undo" || d.id === "redo")) continue; // native text undo
        if (richText && !["capture", "focus"].includes(d.id)) continue;
        if (typing && !["palette", "capture", "focus"].includes(d.id)) continue;
        if (modal && !["palette", "capture", "focus", "undo", "redo", "sidebar"].includes(d.id)) continue;
        if (d.board && (st.view !== "board" || !st.board)) continue;
        pending = null;
        runAction(d.id, e);
        return;
      }
      // Start of a two-step sequence?
      if (!typing && !modal && !hasMod && Object.values(b).some((c) => c.split(" ").length === 2 && c.split(" ")[0].toLowerCase() === combo.toLowerCase())) {
        pending = combo;
        window.clearTimeout(pendingTimer);
        pendingTimer = window.setTimeout(() => (pending = null), 1200);
        return;
      }
      pending = null;
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (!s.ready) return <div className="h-full bg-app" />;

  const view =
    s.view === "board" && s.hasBoard ? <BoardView /> :
    s.view === "templates" ? <TemplatesView /> :
    s.view === "settings" ? <SettingsView /> :
    s.view === "mytasks" ? <MyTasksView /> :
    s.view === "planner" ? <PlannerView /> :
    s.view === "inbox" ? <InboxView /> :
    s.view === "analytics" ? <AnalyticsView /> :
    s.view === "search" ? <SearchView /> :
    s.view === "workspace" ? <WorkspaceView /> :
    s.view === "goals" ? <GoalsView /> :
    <HomeView />;

  return (
    <div className="flex h-full">
      <Sidebar />
      <main className="flex min-w-0 flex-1 flex-col">
        <TopBar />
        {view}
      </main>

      {s.openCardId !== null && s.hasBoard && <CardModal />}
      {s.searchOpen && <SearchPalette />}
      {s.newBoardOpen && <NewBoardDialog />}
      {s.shortcutsOpen && <ShortcutsModal />}
      {s.captureOpen && <QuickCapture />}
      {s.focusOpen && <FocusMode />}
      <ConfirmDialog />
      <ContextMenuHost />
      <TooltipHost />
      <UpdateBanner />
      <UpdateOverlay />
      <Tour />

      {s.toast && (
        <div key={s.toast} role="status" aria-live="polite" className="anim-rise fixed bottom-5 left-1/2 z-[60] flex -translate-x-1/2 items-center gap-3 rounded-lg border border-line-strong bg-card py-2 pl-4 pr-2 text-[13px] shadow-lg shadow-black/25">
          {/* Toasts written as plain English are translated here when a translation exists. */}
          <span>{tr(s.toast)}</span>
          <IconButton icon={X} label={tr("Dismiss")} className="h-6 w-6" size={14} onClick={() => st0.set({ toast: null })} />
        </div>
      )}
    </div>
  );
}

/** True for light colors (#rgb / #rrggbb / rgb()), so text on them should be dark. */
function isLightColor(c: string): boolean {
  let r = 0, g = 0, b = 0;
  const hex = c.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i);
  if (hex) {
    const h = hex[1].length === 3 ? hex[1].split("").map((x) => x + x).join("") : hex[1];
    [r, g, b] = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
  } else {
    const m = c.match(/(\d+(?:\.\d+)?)/g);
    if (!m || m.length < 3) return true;
    [r, g, b] = m.slice(0, 3).map(Number);
  }
  return 0.299 * r + 0.587 * g + 0.114 * b > 160;
}
