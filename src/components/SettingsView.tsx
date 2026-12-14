import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { isPermissionGranted, requestPermission } from "@tauri-apps/plugin-notification";
import { Copy, Database, Download, FolderOpen, Pencil, Plus, RefreshCw, RotateCcw, Send, Trash2, Upload, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type ApiStatus, type BackupInfo, type BoardData, type Member, type Webhook } from "../lib/api";
import { bindings, comboFromEvent, SHORTCUT_DEFS } from "../lib/shortcuts";
import { useStore, type Settings } from "../lib/store";
import { ACCENTS, cn, formatSize, swatch, SWATCH_NAMES, timeAgo } from "../lib/utils";
import { CommunitySettings } from "./Community";
import { Avatar, Button, IconButton, Input, Kbd, Select, Toggle } from "./ui";

const SECTIONS = [
  ["appearance", "Appearance"], ["behavior", "Behavior"], ["notifications", "Notifications"], ["productivity", "Productivity"],
  ["profiles", "Profiles"], ["keyboard", "Keyboard"], ["community", "Community"], ["data", "Data & backups"], ["integrations", "Integrations"],
] as const;

function Row({ title, desc, children }: { title: string; desc?: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-6 border-b border-line py-3.5 last:border-0">
      <div className="flex-1">
        <div className="text-[13px] font-medium">{title}</div>
        {desc && <div className="mt-0.5 text-xs text-muted">{desc}</div>}
      </div>
      {children}
    </div>
  );
}

function Group({ id, title, children }: { id: string; title: string; children: React.ReactNode }) {
  return (
    <section id={`settings-${id}`} className="scroll-mt-6">
      <h2 className="mb-1 mt-8 text-[11px] font-medium uppercase tracking-wide text-subtle">{title}</h2>
      <div className="rounded-xl border border-line bg-panel px-5">{children}</div>
    </section>
  );
}

function Segmented<K extends keyof Settings>({ k, options }: { k: K; options: [Settings[K], string][] }) {
  const { settings, setSetting } = useStore();
  return (
    <div className="flex rounded-md border border-line-strong bg-app p-0.5">
      {options.map(([v, l]) => (
        <button
          key={String(v)}
          onClick={() => setSetting(k, v)}
          className={cn("h-7 rounded px-3 text-xs transition-colors", settings[k] === v ? "bg-card text-fg shadow-sm" : "text-muted hover:text-fg")}
        >
          {l}
        </button>
      ))}
    </div>
  );
}

function BoolSetting({ k }: { k: { [P in keyof Settings]: Settings[P] extends boolean ? P : never }[keyof Settings] }) {
  const { settings, setSetting } = useStore();
  return <Toggle checked={settings[k] as boolean} onChange={(v) => setSetting(k, v as never)} />;
}

function NumberSetting({ k, min, max, suffix }: { k: "reminderDays" | "pomodoroWork" | "pomodoroBreak"; min: number; max: number; suffix: string }) {
  const { settings, setSetting } = useStore();
  return (
    <label className="flex items-center gap-2 text-xs text-muted">
      <Input
        type="number"
        min={min}
        max={max}
        value={settings[k]}
        className="w-20"
        onChange={(e) => {
          const n = Math.round(Number(e.target.value));
          if (!Number.isNaN(n)) setSetting(k, Math.min(max, Math.max(min, n)));
        }}
      />
      {suffix}
    </label>
  );
}

export function SettingsView() {
  const s = useStore();
  return (
    <div className="flex min-h-0 flex-1">
      <nav className="w-48 shrink-0 space-y-0.5 border-r border-line p-3">
        {SECTIONS.map(([id, label]) => (
          <button
            key={id}
            onClick={() => document.getElementById(`settings-${id}`)?.scrollIntoView({ behavior: s.settings.reduceMotion ? "auto" : "smooth" })}
            className="block h-8 w-full rounded-md px-2.5 text-left text-[13px] text-muted hover:bg-hover hover:text-fg"
          >
            {label}
          </button>
        ))}
        {import.meta.env.DEV && (
          <button onClick={() => document.getElementById("settings-dev")?.scrollIntoView()} className="block h-8 w-full rounded-md px-2.5 text-left text-[13px] text-muted hover:bg-hover hover:text-fg">
            Developer
          </button>
        )}
      </nav>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto max-w-2xl px-8 pb-16 pt-6">
          <h1 className="text-xl font-semibold">Settings</h1>
          <p className="mt-1 text-[13px] text-muted">Preferences are stored locally with your data.</p>
          <Appearance />
          <Group id="behavior" title="Behavior">
            <Row title="New card position" desc="Where cards are added within a list.">
              <Segmented k="newCardPosition" options={[["bottom", "Bottom"], ["top", "Top"]]} />
            </Row>
            <Row title="Confirm before deleting" desc="Ask for confirmation before permanent deletes.">
              <BoolSetting k="confirmDelete" />
            </Row>
            <Row title="Week starts on" desc="Used by the calendar view.">
              <Segmented k="weekStart" options={[[1, "Monday"], [0, "Sunday"]]} />
            </Row>
          </Group>
          <Notifications />
          <Productivity />
          <Profiles />
          <Keyboard />
          <CommunitySettings />
          <DataSection />
          <Integrations />
          {import.meta.env.DEV && <DevTools />}
        </div>
      </div>
    </div>
  );
}

function Appearance() {
  const { settings, setSetting } = useStore();
  return (
    <Group id="appearance" title="Appearance">
      <Row title="Theme" desc="System follows your Windows setting.">
        <Segmented k="theme" options={[["dark", "Dark"], ["slate", "Slate"], ["light", "Light"], ["system", "System"]]} />
      </Row>
      <Row title="Accent color" desc="Used for progress, selection and highlights.">
        <div className="flex gap-1.5">
          {Object.entries(ACCENTS).map(([k, v]) => (
            <button
              key={k}
              title={k}
              onClick={() => setSetting("accent", k)}
              style={{ background: v.dark }}
              className={cn("h-6 w-6 rounded-full border-2", settings.accent === k ? "border-fg" : "border-transparent")}
            />
          ))}
        </div>
      </Row>
      <Row title="Card density" desc="Compact cards show more per list.">
        <Segmented k="density" options={[["comfortable", "Comfortable"], ["compact", "Compact"]]} />
      </Row>
      <Row title="Card badges" desc="Show dates, checklist, comment and time badges on cards.">
        <BoolSetting k="showBadges" />
      </Row>
      <Row title="Reduce motion" desc="Turn off transitions and animations.">
        <BoolSetting k="reduceMotion" />
      </Row>
    </Group>
  );
}

function Notifications() {
  const s = useStore();
  const [granted, setGranted] = useState<boolean | null>(null);
  useEffect(() => {
    isPermissionGranted().then(setGranted).catch(() => setGranted(false));
  }, []);
  return (
    <Group id="notifications" title="Notifications">
      <Row
        title="Desktop notifications"
        desc={granted === false ? "Windows has not granted permission yet." : "Show Windows notifications for new reminders, mentions and assignments."}
      >
        <div className="flex items-center gap-2">
          {granted === false && (
            <Button size="sm" onClick={async () => setGranted((await requestPermission()) === "granted")}>Allow</Button>
          )}
          <BoolSetting k="desktopNotifications" />
        </div>
      </Row>
      <Row title="Due date reminders" desc="Notify about cards that are due soon or overdue.">
        <BoolSetting k="notifyDue" />
      </Row>
      <Row title="Reminder lead time" desc="How far ahead due reminders start.">
        <NumberSetting k="reminderDays" min={0} max={14} suffix="days" />
      </Row>
      <Row title="Mentions" desc="When someone @mentions your profile in a comment."><BoolSetting k="notifyMentions" /></Row>
      <Row title="Assignments" desc="When you are assigned to a card."><BoolSetting k="notifyAssigned" /></Row>
      <Row title="Automation messages" desc="Notifications sent by automation rules."><BoolSetting k="notifyAutomation" /></Row>
      <Row title="Test" desc="Send a sample desktop notification.">
        <Button
          size="sm"
          icon={Send}
          onClick={async () => {
            const { sendNotification } = await import("@tauri-apps/plugin-notification");
            let ok = await isPermissionGranted();
            if (!ok) ok = (await requestPermission()) === "granted";
            if (!ok) return s.notify("Notifications are blocked by Windows settings");
            sendNotification({ title: "Tallystone", body: "Notifications are working." });
          }}
        >
          Send test
        </Button>
      </Row>
    </Group>
  );
}

function Productivity() {
  const s = useStore();
  const [boardId, setBoardId] = useState<number>(0);
  const [data, setData] = useState<BoardData | null>(null);
  const boards = s.boards.filter((b) => !b.archived);
  useEffect(() => {
    // Find the board that holds the configured capture list.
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
    <Group id="productivity" title="Productivity">
      <Row title="Pomodoro focus length"><NumberSetting k="pomodoroWork" min={5} max={120} suffix="minutes" /></Row>
      <Row title="Pomodoro break length"><NumberSetting k="pomodoroBreak" min={1} max={60} suffix="minutes" /></Row>
      <Row title="Quick capture destination" desc="Default list for Ctrl+Shift+Space quick capture.">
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
    </Group>
  );
}

function Profiles() {
  const s = useStore();
  const [edit, setEdit] = useState<Member | "new" | null>(null);
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [color, setColor] = useState("sky");
  const start = (m: Member | "new") => {
    setEdit(m);
    setName(m === "new" ? "" : m.name);
    setEmail(m === "new" ? "" : m.email);
    setColor(m === "new" ? SWATCH_NAMES[(s.members.length + 3) % SWATCH_NAMES.length] : m.color);
  };
  const save = async () => {
    const id = await s.run(() => api.saveMember(edit === "new" ? null : edit!.id, name, email, color));
    if (id) {
      setEdit(null);
      await s.refreshMembers();
      s.reloadBoard();
    }
  };
  const switchTo = async (id: number) => {
    await s.run(() => api.setSetting("currentMember", String(id)));
    await Promise.all([s.refreshMembers(), s.refreshUnread(), s.reloadBoard()]);
    s.notify(`Now using ${s.members.find((m) => m.id === id)?.name}'s profile`);
  };
  return (
    <Group id="profiles" title="Profiles">
      <Row title="Current profile" desc="Activity, comments, time entries and notifications are attributed to this profile.">
        <Select value={s.currentMemberId ?? 0} onChange={(e) => switchTo(Number(e.target.value))} className="w-44">
          {s.members.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
        </Select>
      </Row>
      <div className="py-3">
        <div className="space-y-1">
          {s.members.map((m) => (
            <div key={m.id} className="group flex items-center gap-3 rounded-md px-1 py-1.5 hover:bg-hover/40">
              <Avatar name={m.name} color={m.color} size={26} />
              <div className="min-w-0 flex-1">
                <div className="text-[13px]">{m.name}{m.id === s.currentMemberId && <span className="ml-1.5 text-xs text-subtle">(you)</span>}</div>
                {m.email && <div className="text-xs text-muted">{m.email}</div>}
              </div>
              <IconButton icon={Pencil} label="Edit profile" size={13} className="h-7 w-7 opacity-0 group-hover:opacity-100" onClick={() => start(m)} />
              {m.id !== s.currentMemberId && (
                <IconButton
                  icon={Trash2}
                  label="Delete profile"
                  size={13}
                  className="h-7 w-7 opacity-0 group-hover:opacity-100"
                  onClick={() =>
                    s.ask({
                      title: "Delete profile",
                      message: `${m.name} will be removed from all workspaces and cards. Their comments remain without an author.`,
                      action: "Delete",
                      onConfirm: async () => {
                        await s.run(() => api.deleteMember(m.id));
                        await s.refreshMembers();
                        s.reloadBoard();
                      },
                    })
                  }
                />
              )}
            </div>
          ))}
        </div>
        {edit ? (
          <div className="mt-3 space-y-2 rounded-lg border border-line-strong p-3">
            <div className="flex gap-2">
              <Input autoFocus value={name} placeholder="Name" onChange={(e) => setName(e.target.value)} />
              <Input value={email} placeholder="Email (optional)" onChange={(e) => setEmail(e.target.value)} />
            </div>
            <div className="flex items-center gap-1.5">
              {SWATCH_NAMES.map((c) => (
                <button key={c} title={c} onClick={() => setColor(c)} className={cn("h-6 w-6 rounded-full border-2", swatch(c), color === c ? "border-fg" : "border-transparent")} />
              ))}
              <div className="flex-1" />
              <Button size="sm" variant="ghost" onClick={() => setEdit(null)}>Cancel</Button>
              <Button size="sm" variant="primary" onClick={save} disabled={!name.trim()}>Save</Button>
            </div>
          </div>
        ) : (
          <Button size="sm" icon={Plus} className="mt-2" onClick={() => start("new")}>Add person</Button>
        )}
        <p className="mt-3 text-[11px] text-subtle">
          Profiles are local to this device. Multi-user sync and sign-in require a sync server, which is not included in this offline build.
        </p>
      </div>
    </Group>
  );
}

function Keyboard() {
  const { settings, setSetting } = useStore();
  const [recording, setRecording] = useState<string | null>(null);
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
  return (
    <Group id="keyboard" title="Keyboard">
      <div className="divide-y divide-line">
        {SHORTCUT_DEFS.map((d) => {
          const custom = d.id in settings.shortcuts;
          return (
            <div key={d.id} className="flex items-center gap-3 py-2 text-[13px]">
              <span className="flex-1 text-muted">{d.label}</span>
              {recording === d.id ? (
                <span className="rounded border border-accent px-2 py-0.5 text-xs text-accent">Press keys… (Esc to cancel)</span>
              ) : (
                <span className="flex gap-1">{b[d.id].split("+").map((k, i) => <Kbd key={i}>{k}</Kbd>)}</span>
              )}
              <Button size="sm" variant="ghost" onClick={() => setRecording(d.id)}>Change</Button>
              <IconButton
                icon={RotateCcw}
                label="Reset to default"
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
    </Group>
  );
}

function DataSection() {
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
    <Group id="data" title="Data & backups">
      <Row title="Automatic daily backup" desc="A backup is made at startup once a day; the latest 7 are kept.">
        <Toggle checked={auto} onChange={async (v) => { setAuto(v); await s.run(() => api.setSetting("autoBackup", String(v))); }} />
      </Row>
      <Row title="Backups" desc="Point-in-time copies of the database.">
        <div className="flex gap-2">
          <Button size="sm" icon={FolderOpen} onClick={() => s.run(() => api.openDataFolder())}>Open folder</Button>
          <Button size="sm" variant="primary" icon={Database} onClick={async () => { const n = await s.run(() => api.createBackup()); if (n) s.notify(`Backup created: ${n}`); load(); }}>Back up now</Button>
        </div>
      </Row>
      {backups.length > 0 && (
        <div className="max-h-56 overflow-y-auto border-b border-line py-2">
          {backups.map((b) => (
            <div key={b.name} className="flex items-center gap-3 py-1.5 text-[13px]">
              <Database size={14} className="text-subtle" />
              <span className="min-w-0 flex-1 truncate">{b.name}</span>
              <span className="text-xs text-subtle">{formatSize(b.size)} · {timeAgo(b.createdAt)}</span>
              <Button
                size="sm"
                variant="ghost"
                onClick={() =>
                  s.ask({
                    title: "Restore backup",
                    message: `All current data will be replaced with "${b.name}". A safety backup of the current data is made first.`,
                    action: "Restore",
                    onConfirm: async () => {
                      const ok = await s.run(() => api.restoreBackup(b.name).then(() => true));
                      if (ok) {
                        s.notify("Backup restored");
                        await afterRestore();
                      }
                    },
                  })
                }
              >
                Restore
              </Button>
              <IconButton icon={X} label="Delete backup" size={13} className="h-7 w-7" onClick={async () => { await s.run(() => api.deleteBackup(b.name)); load(); }} />
            </div>
          ))}
        </div>
      )}
      <Row title="Export everything" desc="A complete JSON file of all workspaces, boards, cards, settings and history.">
        <Button
          size="sm"
          icon={Download}
          onClick={async () => {
            const path = await saveDialog({ defaultPath: "tallystone-export.json", filters: [{ name: "JSON", extensions: ["json"] }] });
            if (path && (await s.run(() => api.exportAll(path).then(() => true)))) s.notify(`Exported to ${path}`);
          }}
        >
          Export JSON
        </Button>
      </Row>
      <Row title="Import everything" desc="Replace all data with a full JSON export. A backup is made first. Single boards and Trello exports are imported from the Boards page.">
        <Button
          size="sm"
          icon={Upload}
          onClick={async () => {
            const path = await openDialog({ multiple: false, directory: false, filters: [{ name: "JSON", extensions: ["json"] }] });
            if (!path || Array.isArray(path)) return;
            s.ask({
              title: "Replace all data",
              message: "Everything in the app will be replaced with the contents of this file. A backup of the current data is made first.",
              action: "Import and replace",
              onConfirm: async () => {
                const ok = await s.run(() => api.importAll(path).then(() => true));
                if (ok) {
                  s.notify("Import complete");
                  await afterRestore();
                }
              },
            });
          }}
        >
          Import JSON
        </Button>
      </Row>
    </Group>
  );
}

function Integrations() {
  const s = useStore();
  const [hooks, setHooks] = useState<Webhook[]>([]);
  const [url, setUrl] = useState("");
  const [events, setEvents] = useState("*");
  const [api_, setApi] = useState<ApiStatus | null>(null);
  const [port, setPort] = useState("");
  const load = () => api.listWebhooks().then(setHooks).catch(() => {});
  useEffect(() => {
    load();
    api.apiStatus().then((st) => { setApi(st); setPort(String(st.port)); }).catch(() => {});
  }, []);
  const add = async () => {
    const ok = await s.run(() => api.saveWebhook(null, url, events, true).then(() => true));
    if (ok) {
      setUrl("");
      setEvents("*");
      load();
    }
  };
  return (
    <Group id="integrations" title="Integrations">
      <div className="border-b border-line py-3.5">
        <div className="text-[13px] font-medium">Webhooks</div>
        <div className="mt-0.5 text-xs text-muted">
          POST a JSON payload when cards change. Events: card.created, card.updated, card.moved, card.completed, card.archived, card.deleted, comment.added. Use * for all or card.* for a group.
        </div>
        <div className="mt-3 space-y-1.5">
          {hooks.map((h) => (
            <div key={h.id} className="flex items-center gap-2 rounded-md border border-line px-2.5 py-1.5">
              <Toggle checked={h.enabled} onChange={async (v) => { await s.run(() => api.saveWebhook(h.id, h.url, h.events, v)); load(); }} />
              <div className="min-w-0 flex-1">
                <div className="truncate text-[12.5px]">{h.url}</div>
                <div className="truncate text-[11px] text-subtle">{h.events}{h.lastStatus && ` · last: ${h.lastStatus.split(" · ")[0]}`}</div>
              </div>
              <IconButton icon={Send} label="Send test ping" size={13} className="h-7 w-7" onClick={async () => { await s.run(() => api.testWebhook(h.id)); s.notify("Ping sent"); setTimeout(load, 1500); }} />
              <IconButton icon={Trash2} label="Delete webhook" size={13} className="h-7 w-7" onClick={async () => { await s.run(() => api.deleteWebhook(h.id)); load(); }} />
            </div>
          ))}
        </div>
        <div className="mt-2 flex gap-2">
          <Input value={url} placeholder="https://example.com/hook" onChange={(e) => setUrl(e.target.value)} />
          <Input value={events} className="w-40" onChange={(e) => setEvents(e.target.value)} title="Comma-separated events" />
          <Button size="sm" icon={Plus} onClick={add} disabled={!url.trim()}>Add</Button>
        </div>
      </div>
      <div className="py-3.5">
        <div className="flex items-center gap-4">
          <div className="flex-1">
            <div className="text-[13px] font-medium">Local REST API</div>
            <div className="mt-0.5 text-xs text-muted">Serve a JSON API on 127.0.0.1 for scripts and tools on this computer.</div>
          </div>
          {api_ && (
            <Toggle
              checked={api_.running}
              onChange={async (v) => {
                const st = await s.run(() => api.setApiEnabled(v, Number(port) || undefined));
                if (st) setApi(st);
              }}
            />
          )}
        </div>
        {api_ && (
          <div className="mt-3 space-y-2 text-xs">
            <div className="flex items-center gap-2">
              <span className="w-12 text-muted">Port</span>
              <Input value={port} className="h-7 w-24" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} disabled={api_.running} />
              <span className="text-subtle">{api_.running ? `Listening on http://127.0.0.1:${api_.port}` : "Stopped"}</span>
            </div>
            <div className="flex items-center gap-2">
              <span className="w-12 text-muted">Token</span>
              <code className="min-w-0 flex-1 truncate rounded bg-app px-2 py-1 font-mono">{api_.token}</code>
              <IconButton icon={Copy} label="Copy token" size={13} className="h-7 w-7" onClick={() => navigator.clipboard.writeText(api_.token).then(() => s.notify("Token copied"))} />
              <IconButton icon={RefreshCw} label="Regenerate token" size={13} className="h-7 w-7" onClick={async () => { const st = await s.run(() => api.regenerateApiToken()); if (st) setApi(st); }} />
            </div>
            <pre className="overflow-x-auto rounded-lg border border-line bg-app p-2.5 font-mono text-[11px] leading-5 text-muted">
{`GET  /api/workspaces
GET  /api/boards
GET  /api/boards/{id}
GET  /api/search?q=text
POST /api/cards   {"listId":1,"title":"…","dueDate":"2026-12-24","priority":2}
Header: Authorization: Bearer <token>`}
            </pre>
          </div>
        )}
      </div>
    </Group>
  );
}

function DevTools() {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const go = async (fn: () => Promise<unknown>, msg: string) => {
    setBusy(true);
    const ok = await s.run(async () => (await fn(), true));
    await Promise.all([s.refreshNav(), s.refreshMembers()]);
    setBusy(false);
    if (ok) s.notify(msg);
  };
  return (
    <section id="settings-dev">
      <h2 className="mb-1 mt-8 text-[11px] font-medium uppercase tracking-wide text-subtle">Developer</h2>
      <div className="rounded-xl border border-line bg-panel px-5">
        <Row title="Mock data" desc='Creates or replaces a "Demo" workspace with sample boards, people, due dates and checklists. Only shown in dev builds.'>
          <div className="flex gap-2">
            <Button
              variant="primary"
              disabled={busy}
              onClick={() =>
                go(async () => {
                  const ws = await api.seedDemoData();
                  await s.refreshNav();
                  s.selectWorkspace(ws);
                }, "Demo data loaded")
              }
            >
              Load demo data
            </Button>
            <Button variant="ghost" disabled={busy} onClick={() => go(api.clearDemoData, "Demo data removed")}>Clear</Button>
          </div>
        </Row>
      </div>
    </section>
  );
}
