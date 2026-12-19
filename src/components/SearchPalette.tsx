import {
  BarChart3, CalendarCheck, CheckSquare, Columns3, CreditCard, Database, FilePlus, Inbox, Kanban, Keyboard, LayoutTemplate,
  List as ListIcon, Moon, PanelLeft, Plus, Redo2, Search, Settings, SquarePen, Sun, Undo2, Workflow, Zap, type LucideIcon,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type BoardViewKind, type SearchResult } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, errMsg } from "../lib/utils";
import { Kbd, useEscapeLayer, useFocusTrap } from "./ui";
import { t as tr, tf } from "../lib/i18n";

interface Item {
  key: string;
  group: string;
  title: string;
  subtitle?: string;
  icon: LucideIcon;
  run: () => void | Promise<void>;
}

const ICONS = { board: Columns3, list: ListIcon, card: CreditCard };
const GROUPS: [SearchResult["kind"], string][] = [["board", "Boards"], ["list", "Lists"], ["card", "Cards"]];
const OPTION_ID = (i: number) => `palette-option-${i}`;

function useCommands(close: () => void): Item[] {
  const s = useStore();
  return useMemo(() => {
    const go = (fn: () => void) => () => {
      close();
      fn();
    };
    const cmds: Omit<Item, "group" | "key">[] = [
      { title: tr("Quick capture"), subtitle: tr("Add a card from anywhere"), icon: SquarePen, run: go(() => s.set({ captureOpen: true })) },
      { title: tr("New board"), icon: Plus, run: go(() => s.workspaceId && s.set({ newBoardOpen: true })) },
      { title: tr("Go to Boards"), icon: Columns3, run: go(() => s.setView("home")) },
      { title: tr("Go to My tasks"), icon: CheckSquare, run: go(() => s.setView("mytasks")) },
      { title: tr("Go to Planner"), icon: CalendarCheck, run: go(() => s.setView("planner")) },
      { title: tr("Go to Inbox"), icon: Inbox, run: go(() => s.setView("inbox")) },
      { title: tr("Go to Analytics"), icon: BarChart3, run: go(() => s.setView("analytics")) },
      { title: tr("Advanced search"), icon: Search, run: go(() => s.setView("search")) },
      { title: tr("Templates"), icon: LayoutTemplate, run: go(() => s.setView("templates")) },
      { title: tr("Settings"), icon: Settings, run: go(() => s.setView("settings")) },
      { title: tr("Start focus session"), subtitle: tr("Pomodoro timer"), icon: Zap, run: go(() => s.set({ focusOpen: true })) },
      { title: tr("Toggle sidebar"), icon: PanelLeft, run: go(() => {
        const v = !useStore.getState().sidebarCollapsed;
        s.set({ sidebarCollapsed: v });
        api.setSetting("sidebarCollapsed", String(v)).catch(() => {});
      }) },
      { title: tr(s.settings.theme === "light" ? "Switch to dark theme" : "Switch to light theme"), icon: s.settings.theme === "light" ? Moon : Sun, run: go(() => s.setSetting("theme", s.settings.theme === "light" ? "dark" : "light")) },
      { title: tr("Undo"), icon: Undo2, run: go(() => s.undo()) },
      { title: tr("Redo"), icon: Redo2, run: go(() => s.redo()) },
      { title: tr("Back up database now"), icon: Database, run: go(() => s.run(() => api.createBackup()).then((n) => n && s.notify(tf("Backup created: {name}", { name: n })))) },
      { title: tr("Keyboard shortcuts"), icon: Keyboard, run: go(() => s.set({ shortcutsOpen: true })) },
    ];
    if (s.view === "board" && s.board) {
      const views: [BoardViewKind, string][] = [["kanban", "Board"], ["table", "Table"], ["list", "List"], ["calendar", "Calendar"], ["timeline", "Timeline"], ["dashboard", "Dashboard"], ["workload", "Workload"]];
      for (const [v, l] of views) cmds.push({ title: tf("Switch to {view} view", { view: tr(l) }), icon: Kanban, run: go(() => s.setBoardView(v)) });
      cmds.push(
        { title: tr("Add card to first list"), icon: FilePlus, run: go(() => s.board?.lists[0] && s.set({ composeListId: s.board.lists[0].id, boardView: "kanban" })) },
        { title: tr("Board automations"), icon: Workflow, run: go(() => s.set({ boardSettings: "automations" })) },
        { title: tr("Board settings"), icon: Settings, run: go(() => s.set({ boardSettings: "general" })) },
      );
    }
    return cmds.map((c, i) => ({ ...c, group: tr("Commands"), key: `cmd${i}` }));
  }, [s.view, s.board?.board.id, s.settings.theme, s.sidebarCollapsed, s.workspaceId]);
}

export function SearchPalette() {
  const s = useStore();
  const [q, setQ] = useState("");
  const [results, setResults] = useState<SearchResult[]>([]);
  const [sel, setSel] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const close = () => s.set({ searchOpen: false });
  const commands = useCommands(close);
  const commandMode = q.startsWith(">");
  const text = (commandMode ? q.slice(1) : q).trim().toLowerCase();

  useEffect(() => {
    if (commandMode || !text) {
      setResults([]);
      return;
    }
    const t = setTimeout(() => {
      api.search(text).then(setResults).catch((e) => s.notify(errMsg(e)));
    }, 120);
    return () => clearTimeout(t);
  }, [text, commandMode]);
  useEffect(() => setSel(0), [q, results]);

  const chooseResult = async (r: SearchResult) => {
    close();
    await s.openBoard(r.boardId);
    if (r.kind === "card") s.set({ openCardId: r.id });
  };

  const items: Item[] = useMemo(() => {
    const cmd = commands.filter((c) => !text || c.title.toLowerCase().includes(text) || c.subtitle?.toLowerCase().includes(text));
    if (commandMode) return cmd;
    const found: Item[] = GROUPS.flatMap(([k, label]) =>
      results.filter((r) => r.kind === k).map((r) => ({ key: `${r.kind}${r.id}`, group: tr(label), title: r.title, subtitle: r.subtitle, icon: ICONS[r.kind], run: () => chooseResult(r) })),
    );
    if (!text) {
      const recent = s.boards.filter((b) => !b.archived).sort((a, b) => b.updatedAt - a.updatedAt).slice(0, 5);
      return [
        ...recent.map((b) => ({ key: `rb${b.id}`, group: tr("Recent boards"), title: b.name, subtitle: s.workspaces.find((w) => w.id === b.workspaceId)?.name, icon: Columns3, run: () => { close(); s.openBoard(b.id); } })),
        ...cmd.slice(0, 8),
      ];
    }
    const more: Item = { key: "adv", group: tr("Search"), title: tf("Search all cards for “{q}”", { q: text }), subtitle: tr("Advanced search with filters"), icon: Search, run: () => { close(); s.set({ pendingSearch: text }); s.setView("search"); } };
    return [...found, ...cmd.slice(0, 6), more];
  }, [commands, results, text, commandMode, s.boards]);

  useEffect(() => {
    listRef.current?.querySelector(`[data-idx="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const box = useRef<HTMLDivElement>(null);
  useFocusTrap(box, true);
  useEscapeLayer(true, close);

  const groups = [...new Set(items.map((i) => i.group))];
  let idx = -1;
  return (
    <div className="fixed inset-0 z-40 flex justify-center bg-overlay px-4 pt-[12vh]" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div ref={box} role="dialog" aria-modal="true" aria-label={tr("Search or run a command…")} className="flex h-fit max-h-[70vh] w-full max-w-xl flex-col overflow-hidden rounded-xl border border-line-strong bg-panel shadow-xl shadow-black/25">
        <div className="flex items-center gap-3 border-b border-line px-4">
          <Search size={16} className="text-muted" />
          <input
            autoFocus
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder={tr("Search, or type > for commands…")}
            role="combobox"
            aria-expanded
            aria-controls="palette-list"
            aria-autocomplete="list"
            aria-activedescendant={items[sel] ? OPTION_ID(sel) : undefined}
            className="h-12 flex-1 bg-transparent text-[14px] text-fg outline-none placeholder:text-subtle"
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setSel((v) => Math.min(v + 1, items.length - 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setSel((v) => Math.max(v - 1, 0));
              } else if (e.key === "Enter" && items[sel]) {
                items[sel].run();
              }
            }}
          />
          <Kbd>Esc</Kbd>
        </div>
        <div ref={listRef} id="palette-list" role="listbox" aria-label={tr("Results")} className="overflow-y-auto p-2">
          {text && items.length === 0 && <p className="px-3 py-8 text-center text-[13px] text-subtle">{tf("No results for “{q}”", { q: text })}</p>}
          {groups.map((g) => (
            <div key={g} role="group" aria-label={g} className="mb-1">
              <div aria-hidden className="px-2 pb-1 pt-2 text-[11px] font-medium uppercase tracking-wide text-subtle">{g}</div>
              {items.filter((i) => i.group === g).map((it) => {
                idx++;
                const i = idx;
                return (
                  <button
                    key={it.key}
                    id={OPTION_ID(i)}
                    role="option"
                    aria-selected={sel === i}
                    tabIndex={-1}
                    data-idx={i}
                    onMouseMove={() => setSel(i)}
                    onClick={() => it.run()}
                    className={cn("flex w-full items-center gap-3 rounded-md px-2.5 py-2 text-left", sel === i && "bg-hover")}
                  >
                    <it.icon size={15} className="shrink-0 text-muted" />
                    <span className="min-w-0 flex-1 truncate text-[13px]">{it.title}</span>
                    {it.subtitle && <span className="max-w-[45%] truncate text-xs text-subtle">{it.subtitle}</span>}
                  </button>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
