import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { isPermissionGranted, requestPermission } from "@tauri-apps/plugin-notification";
import { Bell, Database, Download, FolderOpen, Globe, Keyboard as KeyboardIcon, RotateCcw, Send, SlidersHorizontal, Timer, Upload, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type BackupInfo, type BoardData } from "../../lib/api";
import { bindings, comboFromEvent, SHORTCUT_DEFS } from "../../lib/shortcuts";
import { useStore } from "../../lib/store";
import { cn, formatSize, timeAgo } from "../../lib/utils";
import { Button, IconButton, Kbd, Select, Toggle } from "../ui";
import { BoolSetting, Card, NumberSetting, Page, Row, Segmented } from "./kit";
import { language, LANGUAGES, setLanguage, t as tr, tf } from "../../lib/i18n";

export function BehaviorPage() {
  return (
    <Page icon={SlidersHorizontal} title={tr("Boards & cards")} description="How new cards are added and when Tallystone asks before deleting.">
      <Card>
        <Row title="New card position" desc="Where cards are added within a list.">
          <div className="w-40"><Segmented k="newCardPosition" options={[["bottom", "Bottom"], ["top", "Top"]]} /></div>
        </Row>
        <Row title="Confirm before deleting" desc="Ask before anything is permanently deleted."><BoolSetting k="confirmDelete" /></Row>
      </Card>
    </Page>
  );
}

export function LanguagePage() {
  return (
    <Page icon={Globe} title={tr("Language & region")} description="The app's language, and how calendars lay out weeks.">
      <Card>
        <Row title={tr("Language")} desc="Menus and common buttons are translated; anything not translated yet stays in English. The app reloads when you switch.">
          <div className="flex gap-1.5">
            {LANGUAGES.map((l) => (
              <button
                key={l.id}
                onClick={() => l.id !== language() && setLanguage(l.id)}
                className={cn("h-8 rounded-lg border px-3 text-[13px] transition-colors", l.id === language() ? "border-accent bg-accent/10 font-medium" : "border-line text-muted hover:bg-hover/40 hover:text-fg")}
              >
                {l.name}
              </button>
            ))}
          </div>
        </Row>
        <Row title="Week starts on" desc="Used by the calendar and planner.">
          <div className="w-44"><Segmented k="weekStart" options={[[1, "Monday"], [0, "Sunday"]]} /></div>
        </Row>
      </Card>
    </Page>
  );
}

export function NotificationsPage() {
  const s = useStore();
  const [granted, setGranted] = useState<boolean | null>(null);
  const [sent, setSent] = useState(false);
  useEffect(() => {
    isPermissionGranted().then(setGranted).catch(() => setGranted(false));
  }, []);
  return (
    <Page
      icon={Bell}
      title={tr("Notifications")}
      description="Choose what reaches your inbox and Windows notifications."
      actions={
        <Button
          size="sm"
          icon={sent ? undefined : Send}
          className="press"
          onClick={async () => {
            const { sendNotification } = await import("@tauri-apps/plugin-notification");
            let ok = await isPermissionGranted();
            if (!ok) ok = (await requestPermission()) === "granted";
            if (!ok) return s.notify("Notifications are blocked in Windows settings");
            sendNotification({ title: "Tallystone", body: "Notifications are working." });
            setSent(true);
            setTimeout(() => setSent(false), 2000);
          }}
        >
          {sent ? <span className="anim-pop">Sent</span> : "Send test"}
        </Button>
      }
    >
      <Card>
        <Row title="Desktop notifications" desc={granted === false ? "Windows hasn't allowed notifications for Tallystone yet." : "Show Windows notifications for new items."}>
          <div className="flex items-center gap-2">
            {granted === false && <Button size="sm" onClick={async () => setGranted((await requestPermission()) === "granted")}>Allow</Button>}
            <BoolSetting k="desktopNotifications" />
          </div>
        </Row>
      </Card>
      <Card title="Notify me about">
        <Row title="Due dates" desc="Cards that are due soon or overdue."><BoolSetting k="notifyDue" /></Row>
        <Row title="Reminder lead time" desc="How early due reminders start."><NumberSetting k="reminderDays" min={0} max={14} suffix="days" /></Row>
        <Row title="Mentions" desc="Someone @mentions you in a comment."><BoolSetting k="notifyMentions" /></Row>
        <Row title="Assignments" desc="You're assigned to a card."><BoolSetting k="notifyAssigned" /></Row>
        <Row title="Automation messages" desc="Messages sent by your automation rules."><BoolSetting k="notifyAutomation" /></Row>
      </Card>
    </Page>
  );
}

export function ProductivityPage() {
  const s = useStore();
  const [boardId, setBoardId] = useState<number>(0);
  const [data, setData] = useState<BoardData | null>(null);
  const boards = s.boards.filter((b) => !b.archived);
  useEffect(() => {
    (async () => {
      for (const b of boards) {
        if (!s.settings.captureListId) break;
        const d = await api.getBoardData(b.id).catch(() => null);
        if (d?.lists.some((l) => l.id === s.settings.captureListId)) {
          setBoardId(b.id);
          setData(d);
          return;
        }
      }
    })();
  }, []);
  const pickBoard = async (id: number) => {
    setBoardId(id);
    setData(id ? await api.getBoardData(id) : null);
  };
  return (
    <Page icon={Timer} title={tr("Focus & capture")} description="Focus sessions, and where quick capture puts new cards.">
      <Card title={tr("Focus timer")}>
        <Row title="Focus length"><NumberSetting k="pomodoroWork" min={5} max={120} suffix="minutes" /></Row>
        <Row title="Break length"><NumberSetting k="pomodoroBreak" min={1} max={60} suffix="minutes" /></Row>
      </Card>
      <Card title={tr("Quick capture")} description="Where Ctrl+Shift+Space adds cards by default.">
        <Row title="Destination">
          <div className="flex gap-2">
            <Select value={boardId} onChange={(e) => pickBoard(Number(e.target.value))} className="w-40">
              <option value={0}>Choose board…</option>
              {boards.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
            </Select>
            <Select value={s.settings.captureListId} disabled={!data} onChange={(e) => s.setSetting("captureListId", Number(e.target.value))} className="w-36">
              <option value={0}>Choose list…</option>
              {data?.lists.map((l) => <option key={l.id} value={l.id}>{l.name}</option>)}
            </Select>
          </div>
        </Row>
        <Row title="Global shortcut" desc="Works even when Tallystone is in the background. The tray icon has Quick add too.">
          <ShortcutSetting />
        </Row>
      </Card>
    </Page>
  );
}

function ShortcutSetting() {
  const s = useStore();
  const [value, setValue] = useState<string | null>(null);
  const [recording, setRecording] = useState(false);
  useEffect(() => {
    api.getQuickAddShortcut().then(setValue).catch(() => setValue(""));
  }, []);
  const save = async (v: string) => {
    const ok = await s.run(() => api.setQuickAddShortcut(v).then(() => true));
    if (ok) {
      setValue(v);
      s.notify(v ? `Quick add: ${v.replace("CommandOrControl", "Ctrl")}` : "Global shortcut turned off");
    }
  };
  const record = (e: React.KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return setRecording(false);
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
    const mods = [e.ctrlKey && "CommandOrControl", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean);
    if (!mods.length) return;
    const key = e.code.startsWith("Key") ? e.code.slice(3) : e.code.startsWith("Digit") ? e.code.slice(5) : e.key.length === 1 ? e.key.toUpperCase() : e.code;
    setRecording(false);
    save([...mods, key].join("+"));
  };
  if (value === null) return null;
  return (
    <div className="flex items-center gap-2">
      <button
        onClick={() => setRecording(true)}
        onKeyDown={recording ? record : undefined}
        onBlur={() => setRecording(false)}
        className={cn("h-8 min-w-40 rounded-md border px-3 font-mono text-xs", recording ? "border-accent text-accent" : "border-line-strong bg-card")}
      >
        {recording ? "Press keys…" : value ? value.replace("CommandOrControl", "Ctrl").replace(/\+/g, " + ") : "Off"}
      </button>
      {value && <Button size="sm" variant="ghost" onClick={() => save("")}>Turn off</Button>}
    </div>
  );
}

export function KeyboardPage() {
  const { settings, setSetting } = useStore();
  const [recording, setRecording] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const b = bindings(settings.shortcuts);
  useEffect(() => {
    if (!recording) return;
    const h = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return setRecording(null);
      const combo = comboFromEvent(e);
      if (!combo) return;
      const clash = Object.entries(b).find(([id, c]) => id !== recording && c.toLowerCase() === combo.toLowerCase());
      if (clash) {
        useStore.getState().notify(`${combo} is already used by "${SHORTCUT_DEFS.find((d) => d.id === clash[0])?.label}"`);
        return;
      }
      setSetting("shortcuts", { ...settings.shortcuts, [recording]: combo });
      setRecording(null);
    };
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, [recording, settings.shortcuts]);
  const defs = SHORTCUT_DEFS.filter((d) => !filter || d.label.toLowerCase().includes(filter.toLowerCase()));
  return (
    <Page
      icon={KeyboardIcon}
      title={tr("Keyboard")}
      description="Click a shortcut, then press the keys you want."
      actions={
        Object.keys(settings.shortcuts).length > 0 && (
          <Button size="sm" variant="ghost" icon={RotateCcw} onClick={() => setSetting("shortcuts", {})}>Reset all</Button>
        )
      }
    >
      <Card>
        <div className="py-3">
          <input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filter shortcuts…" className="h-8 w-full rounded-lg border border-line-strong bg-app px-3 text-[13px] outline-none focus:border-subtle" />
        </div>
        <div className="divide-y divide-line">
          {defs.map((d) => {
            const custom = d.id in settings.shortcuts;
            return (
              <div key={d.id} className="flex items-center gap-3 py-2 text-[13px]">
                <span className="flex-1">{d.label}</span>
                <button onClick={() => setRecording(d.id)} className="press rounded-md px-1 py-0.5 hover:bg-hover">
                  {recording === d.id ? (
                    <span className="anim-pulse rounded border border-accent px-2 py-0.5 text-xs text-accent">Press keys…</span>
                  ) : (
                    <span className="flex gap-1">{b[d.id].split("+").map((k, i) => <Kbd key={i}>{k}</Kbd>)}</span>
                  )}
                </button>
                <IconButton
                  icon={RotateCcw}
                  label={tr("Reset to default")}
                  size={13}
                  className={cn("h-7 w-7", !custom && "invisible")}
                  onClick={() => {
                    const next = { ...settings.shortcuts };
                    delete next[d.id];
                    setSetting("shortcuts", next);
                  }}
                />
              </div>
            );
          })}
        </div>
      </Card>
    </Page>
  );
}

export function DataPage() {
  const s = useStore();
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const [auto, setAuto] = useState(true);
  const load = () => api.listBackups().then(setBackups).catch((e) => s.notify(String(e)));
  useEffect(() => {
    load();
    api.getSettings().then((r) => setAuto(r.autoBackup !== "false"));
  }, []);
  const afterRestore = async () => {
    await s.init();
    s.setView("home");
  };
  return (
    <Page
      icon={Database}
      title={tr("Data & backups")}
      description="Everything lives on this computer. Back it up, move it, or start over."
      actions={<Button size="sm" variant="ghost" icon={FolderOpen} onClick={() => s.run(() => api.openDataFolder())}>Open folder</Button>}
    >
      <Card
        title={tr("Backups")}
        description="Point-in-time copies of your data."
        actions={<Button size="sm" variant="primary" icon={Database} className="press" onClick={async () => { const n = await s.run(() => api.createBackup()); if (n) s.notify(tf("Backup created: {name}", { name: n })); load(); }}>Back up now</Button>}
      >
        <Row title="Daily automatic backup" desc="Made at startup once a day. The latest 7 are kept.">
          <Toggle checked={auto} onChange={async (v) => { setAuto(v); await s.run(() => api.setSetting("autoBackup", String(v))); }} />
        </Row>
        {backups.length > 0 && (
          <div className="stagger max-h-64 overflow-y-auto py-2">
            {backups.map((b) => (
              <div key={b.name} className="group flex items-center gap-3 rounded-lg px-2 py-1.5 text-[13px] hover:bg-hover/50">
                <Database size={14} className="text-subtle" />
                <span className="min-w-0 flex-1 truncate">{b.name}</span>
                <span className="text-xs text-subtle">{formatSize(b.size)} · {timeAgo(b.createdAt)}</span>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() =>
                    s.ask({
                      title: tr("Restore backup"),
                      message: tf("All current data will be replaced with \"{name}\". A safety backup of the current data is made first.", { name: b.name }),
                      action: tr("Restore"),
                      always: true,
                      onConfirm: async () => {
                        const ok = await s.runOk(() => api.restoreBackup(b.name));
                        if (ok) {
                          s.notify(tr("Backup restored"));
                          await afterRestore();
                        }
                      },
                    })
                  }
                >
                  {tr("Restore")}
                </Button>
                <IconButton
                  icon={X}
                  label={tr("Delete backup")}
                  size={13}
                  className="h-7 w-7 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
                  onClick={() =>
                    s.ask({
                      title: tr("Delete backup"),
                      message: tf("\"{name}\" will be permanently deleted.", { name: b.name }),
                      action: tr("Delete"),
                      onConfirm: async () => { await s.run(() => api.deleteBackup(b.name)); load(); },
                    })
                  }
                />
              </div>
            ))}
          </div>
        )}
      </Card>
      <Card title="Move your data">
        <Row title="Export everything" desc="One JSON file with all workspaces, boards, cards, settings and history.">
          <Button
            size="sm"
            icon={Download}
            onClick={async () => {
              const path = await saveDialog({ defaultPath: "tallystone-export.json", filters: [{ name: "JSON", extensions: ["json"] }] });
              if (path && (await s.run(() => api.exportAll(path).then(() => true)))) s.notify(tf("Exported to {path}", { path }));
            }}
          >
            Export
          </Button>
        </Row>
        <Row title="Import everything" desc="Replace all data with a full export. A backup is made first. Single boards and Trello files import from the Boards page.">
          <Button
            size="sm"
            icon={Upload}
            onClick={async () => {
              const path = await openDialog({ multiple: false, directory: false, filters: [{ name: "JSON", extensions: ["json"] }] });
              if (!path || Array.isArray(path)) return;
              s.ask({
                title: tr("Replace all data"),
                message: tr("Everything in the app will be replaced with the contents of this file. A backup of the current data is made first."),
                action: tr("Import and replace"),
                always: true,
                onConfirm: async () => {
                  const res = await s.run(() => api.importAll(path));
                  if (res) {
                    await afterRestore();
                    // Imported webhooks/automations stay off until you review them: say so.
                    s.notify(res.notice ? `${tr("Import complete")}. ${res.notice}` : tr("Import complete"));
                  }
                },
              });
            }}
          >
            Import
          </Button>
        </Row>
      </Card>
    </Page>
  );
}
