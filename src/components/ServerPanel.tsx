import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Archive, Bot, ChevronRight, Copy, Database, Download, Globe, HardDrive, KeyRound, Loader2, Monitor, Plug, Power, RefreshCw, RotateCcw, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, errMsg, formatSize, timeAgo } from "../lib/utils";
import { Card, Dot, Empty, Item, Notice, Row } from "./settings/kit";
import { Button, IconButton, Input, Toggle } from "./ui";
import { locale } from "../lib/i18n";

interface Backup { name: string; bytes: number; at: number; auto: boolean }
interface ServerInfo {
  name: string;
  version: string;
  standalone: boolean;
  startedAt: number;
  listenPort: number;
  autoUpdateFlagOff: boolean;
  dataDir: string;
  storage: { database: number; files: number; backups: number };
  stats: { members: number; pending: number; boards: number; cards: number; comments: number; invites: number };
  config: { autoUpdate: boolean; peer: boolean; ipLookup: boolean; port: number | null; publicUrl: string | null; requireApproval: boolean; autoBackup: boolean; keepBackups: number; storageLimitGb?: number };
  update: { state: "checking" | "current" | "installed" | "error"; current: string; latest: string | null; error: string | null; checkedAt: number } | null;
  backups: Backup[];
  lastBackupAt: number | null;
  restartNeeded?: boolean;
}

const get = () => api.communityExtra<ServerInfo>("GET", "/api/v1/server");

/** Owner-only panel for the community server itself. */
export function ServerPanel() {
  const s = useStore();
  const [info, setInfo] = useState<ServerInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [restartNeeded, setRestartNeeded] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const load = () => get().then((i) => { setInfo(i); setError(null); }).catch((e) => setError(String(e)));
  useEffect(() => {
    load();
    const t = window.setInterval(load, 10_000);
    return () => window.clearInterval(t);
  }, [s.community?.active]);

  const patch = async (body: Record<string, unknown>, msg?: string) => {
    const r = await s.run(() => api.communityExtra<ServerInfo>("PATCH", "/api/v1/server", body));
    if (r) {
      setInfo(r);
      if (r.restartNeeded) setRestartNeeded(true);
      if (msg) s.notify(msg);
    }
  };
  const restart = async () => {
    const ok = await s.run(() => api.communityExtra("POST", "/api/v1/server/restart", {}).then(() => true));
    if (!ok) return;
    setRestarting(true);
    setRestartNeeded(false);
    // Wait for it to come back.
    for (let i = 0; i < 30; i++) {
      await new Promise((r) => setTimeout(r, 1500));
      try {
        setInfo(await get());
        break;
      } catch {
        /* still restarting */
      }
    }
    setRestarting(false);
    s.notify("Server restarted");
  };

  if (error && !info)
    return (
      <Card title="Server">
        <Empty>{/not found|404/i.test(error) ? "This server is too old for the owner panel. Update it to version 0.3 or newer." : error}</Empty>
      </Card>
    );
  if (!info) return <div className="shimmer h-40 rounded-2xl" />;
  return (
    <>
      {(restartNeeded || restarting) && (
        <Notice tone={restarting ? "info" : "warn"} icon={restarting ? Loader2 : Power} action={!restarting && <Button size="sm" onClick={restart}>Restart now</Button>}>
          {restarting ? "Restarting the server…" : "Restart the server to use the new connection settings."}
        </Notice>
      )}
      <ServerCard info={info} patch={patch} restart={restart} reload={load} />
      {info.standalone && <ConnectionCard info={info} patch={patch} />}
      <BackupsCard info={info} patch={patch} reload={load} />
      <ApiCard />
      <DataCard info={info} patch={patch} reload={setInfo} />
    </>
  );
}

function ServerCard({ info, patch, restart, reload }: { info: ServerInfo; patch: (b: Record<string, unknown>, m?: string) => void; restart: () => void; reload: () => void }) {
  const s = useStore();
  const [name, setName] = useState(info.name);
  const u = info.update;
  const updateText = !info.standalone
    ? "Updates together with the Tallystone app that hosts it."
    : !u
      ? info.config.autoUpdate ? "Checks for new versions a minute after starting, then every 6 hours." : "Automatic updates are off."
      : u.state === "checking"
        ? "Checking for updates…"
        : u.state === "current"
          ? `Up to date · checked ${timeAgo(u.checkedAt)}`
          : u.state === "installed"
            ? `Version ${u.latest} installed · restarting`
            : `Couldn't update: ${u.error}`;
  return (
    <Card title="Server" description={`Only you, the owner, see this. ${info.standalone ? "Running as a standalone server" : "Hosted from a Tallystone app"} since ${timeAgo(info.startedAt * 1000)}.`}>
      <Row title="Community name" desc="Shown to everyone who joins.">
        <Input value={name} className="h-8 w-48" onChange={(e) => setName(e.target.value)} />
        <Button size="sm" disabled={!name.trim() || name === info.name} onClick={() => patch({ name }, "Community renamed")}>Save</Button>
      </Row>
      <Row title={`Version ${info.version}`} desc={updateText}>
        {info.standalone && (
          <Button
            size="sm"
            icon={u?.state === "checking" ? Loader2 : RefreshCw}
            disabled={u?.state === "checking"}
            onClick={async () => {
              const ok = await s.run(() => api.communityExtra("POST", "/api/v1/server/update-check", {}).then(() => true));
              if (ok) setTimeout(reload, 2500);
            }}
          >
            Check now
          </Button>
        )}
      </Row>
      {info.standalone && (
        <>
          <Row
            title="Install updates automatically"
            desc={info.autoUpdateFlagOff
              ? "Turned off by the --no-auto-update option the server was started with."
              : "New versions are downloaded from the project's releases and installed only if they're signed with the release key. The server restarts by itself afterwards (a few seconds)."}
          >
            <Toggle checked={info.config.autoUpdate && !info.autoUpdateFlagOff} disabled={info.autoUpdateFlagOff} onChange={(v) => patch({ autoUpdate: v })} />
          </Row>
          <Row title="Restart server" desc="Members reconnect on their own within a few seconds.">
            <Button size="sm" icon={Power} onClick={restart}>Restart</Button>
          </Row>
        </>
      )}
    </Card>
  );
}

function ConnectionCard({ info, patch }: { info: ServerInfo; patch: (b: Record<string, unknown>, m?: string) => void }) {
  const current = info.config.port ?? info.listenPort;
  const [port, setPort] = useState(String(current));
  const [url, setUrl] = useState(info.config.publicUrl ?? "");
  return (
    <Card title="Connections" description="How people reach the server. Changes apply after a restart.">
      <Row title="Peer-to-peer links" desc="tallystone:// invite links that work from anywhere, with no port forwarding.">
        <Toggle checked={info.config.peer} onChange={(v) => patch({ peer: v })} />
      </Row>
      <Row
        title="Port"
        desc={`Listening on ${info.listenPort}. Used by web links and people on your network; forward it on your router to use web links from outside. A --port or --bind option on the command line wins over this.`}
      >
        <Input value={port} className="h-8 w-24" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} />
        <Button size="sm" disabled={!port || Number(port) === current} onClick={() => patch({ port: Number(port) })}>Save</Button>
      </Row>
      <Row title="Public address" desc="Your own domain, if the server is behind one. Leave empty to use this network's public IP.">
        <Input value={url} placeholder="https://boards.example.com" className="h-8 w-56" onChange={(e) => setUrl(e.target.value)} />
        <Button size="sm" disabled={url === (info.config.publicUrl ?? "")} onClick={() => patch({ publicUrl: url })}>Save</Button>
      </Row>
      <Row title="Look up the public IP" desc="Asks api.ipify.org for this network's address to build web links. That service only sees the address the request comes from.">
        <Toggle checked={info.config.ipLookup} onChange={(v) => patch({ ipLookup: v })} />
      </Row>
    </Card>
  );
}

function BackupsCard({ info, patch, reload }: { info: ServerInfo; patch: (b: Record<string, unknown>, m?: string) => void; reload: () => void }) {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const [keep, setKeep] = useState(String(info.config.keepBackups));
  return (
    <Card
      title="Backups"
      description={info.lastBackupAt ? `Last backup ${timeAgo(info.lastBackupAt)}. Backups are kept on the server, in its data folder.` : "Backups are kept on the server, in its data folder."}
      actions={
        <Button
          size="sm"
          icon={busy ? Loader2 : Archive}
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            const r = await s.run(() => api.communityExtra<{ name: string }>("POST", "/api/v1/server/backups", {}));
            setBusy(false);
            if (r) {
              s.notify("Backup made");
              reload();
            }
          }}
        >
          Back up now
        </Button>
      }
    >
      <Row title="Daily automatic backup" desc="A copy of the whole community once a day.">
        <Toggle checked={info.config.autoBackup} onChange={(v) => patch({ autoBackup: v })} />
      </Row>
      <Row title="Automatic backups to keep" desc="Older ones are deleted. Backups you make yourself are always kept.">
        <Input value={keep} className="h-8 w-16" onChange={(e) => setKeep(e.target.value.replace(/\D/g, ""))} />
        <Button size="sm" disabled={!keep || Number(keep) === info.config.keepBackups} onClick={() => patch({ keepBackups: Number(keep) }, "Saved")}>Save</Button>
      </Row>
      {info.backups.length === 0 && <Empty>No backups yet.</Empty>}
      {info.backups.map((b) => (
        <Item
          key={b.name}
          lead={<Archive size={15} className="shrink-0 text-muted" />}
          title={new Date(b.at).toLocaleString(locale())}
          meta={`${b.auto ? "Automatic" : "Manual"} · ${formatSize(b.bytes)}`}
        >
          <IconButton
            icon={Download}
            label="Download"
            size={14}
            className="h-7 w-7"
            onClick={async () => {
              const path = await saveDialog({ defaultPath: b.name, filters: [{ name: "Database", extensions: ["db"] }] });
              if (path && (await s.run(() => api.communityServerDownload("backup", path, b.name).then(() => true)))) s.notify(`Saved to ${path}`);
            }}
          />
          <IconButton
            icon={RotateCcw}
            label="Restore"
            size={14}
            className="h-7 w-7"
            onClick={() =>
              s.ask({
                title: "Restore this backup?",
                always: true,
                message: `The community goes back to how it was on ${new Date(b.at).toLocaleString(locale())}. Changes made on the server since then are undone; members keep any newer copies on their own computers. The current state is saved as a backup first, so you can undo this.`,
                action: "Restore",
                onConfirm: async () => {
                  const r = await s.run(() => api.communityExtra<ServerInfo>("POST", `/api/v1/server/backups/${b.name}/restore`, {}));
                  if (r) {
                    reload();
                    s.notify("Backup restored");
                  }
                },
              })
            }
          />
          <IconButton
            icon={Trash2}
            label="Delete"
            size={14}
            className="h-7 w-7"
            onClick={() =>
              s.ask({
                title: "Delete this backup?",
                message: "It's removed from the server for good.",
                action: "Delete",
                onConfirm: async () => {
                  await s.run(() => api.communityExtra("DELETE", `/api/v1/server/backups/${b.name}`));
                  reload();
                },
              })
            }
          />
        </Item>
      ))}
    </Card>
  );
}

function DataCard({ info, patch, reload }: { info: ServerInfo; patch: (b: Record<string, unknown>, m?: string) => void; reload: (i: ServerInfo) => void }) {
  const s = useStore();
  const [limit, setLimit] = useState(String(info.config.storageLimitGb ?? ""));
  const st = info.stats;
  const stat = (label: string, n: number) => (
    <div className="rounded-xl border border-line bg-app px-3 py-2.5">
      <div className="text-lg font-semibold tabular-nums">{n.toLocaleString(locale())}</div>
      <div className="text-[11.5px] text-muted">{label}</div>
    </div>
  );
  return (
    <Card title="Data" description="What's stored on the server.">
      <div className="grid grid-cols-3 gap-2 py-3">
        {stat("Members", st.members)}
        {stat("Shared boards", st.boards)}
        {stat("Cards", st.cards)}
        {stat("Comments", st.comments)}
        {stat("Active invites", st.invites)}
        {stat("Waiting to join", st.pending)}
      </div>
      {info.config.storageLimitGb !== undefined && (
        <Row title="Storage limit" desc="For the database and shared files, in GB. One member can use up to a quarter of it for files.">
          <Input value={limit} className="h-8 w-20" onChange={(e) => setLimit(e.target.value.replace(/\D/g, ""))} />
          <Button size="sm" disabled={!Number(limit) || Number(limit) === info.config.storageLimitGb} onClick={() => patch({ storageLimitGb: Number(limit) }, "Saved")}>Save</Button>
        </Row>
      )}
      <Row icon={HardDrive} title="Storage" desc={`Database ${formatSize(info.storage.database)} · attachments ${formatSize(info.storage.files)} · backups ${formatSize(info.storage.backups)}`}>
        <Button
          size="sm"
          variant="ghost"
          onClick={async () => {
            const r = await s.run(() => api.communityExtra<ServerInfo>("POST", "/api/v1/server/compact", {}));
            if (r) {
              reload(r);
              s.notify("Database compacted");
            }
          }}
        >
          Compact
        </Button>
      </Row>
      <Row icon={Database} title="Data folder" desc={<span className="select-all font-mono">{info.dataDir}</span>} />
      <Row title="Export everything" desc="Members, shared boards and every card, list and comment as one JSON file. Access tokens aren't included.">
        <Button
          size="sm"
          icon={Download}
          onClick={async () => {
            const path = await saveDialog({ defaultPath: `${info.name.replace(/[^\w-]+/g, "-")}-export.json`, filters: [{ name: "JSON", extensions: ["json"] }] });
            if (path && (await s.run(() => api.communityServerDownload("export", path).then(() => true)))) s.notify(`Exported to ${path}`);
          }}
        >
          Export
        </Button>
      </Row>
      <div className="flex items-center gap-1.5 py-3 text-[11.5px] text-subtle">
        <Dot tone="ok" /> Every member's app also keeps a full copy of each shared board.
      </div>
    </Card>
  );
}

interface ApiKey { id: number; name: string; hint: string; access: "read" | "write"; createdAt: number; lastUsedAt: number | null; createdBy: string | null }
interface ApiInfo { keys: ApiKey[]; address: { url: string; reach: "internet" | "network" | "computer"; peerId?: string | null; localPort?: number } }

const REACH = {
  internet: "Works from anywhere.",
  network: "Works from computers on the server's network. To use it from anywhere, set a public address with HTTPS.",
  computer: "Only works on the computer running the server. Set a public address to use it from elsewhere.",
};

const SERVER_DOWNLOAD = "https://github.com/TheBlackWraiths/tallystone/releases/latest";
type Lang = "curl" | "powershell" | "python" | "javascript";
const LANGS: [Lang, string][] = [["curl", "curl"], ["powershell", "PowerShell"], ["python", "Python"], ["javascript", "JavaScript"]];

/** Ready-to-run examples: list the boards, then add a card to the first one. */
function examples(url: string): Record<Lang, string> {
  return {
    curl: `curl ${url}/boards -H "Authorization: Bearer YOUR_KEY"

curl -X POST ${url}/boards/BOARD_ID/cards -H "Authorization: Bearer YOUR_KEY" -H "Content-Type: application/json" -d "{\\"title\\": \\"Check the backups\\", \\"dueDate\\": \\"2027-03-01\\"}"`,
    powershell: `$api = "${url}"
$auth = @{ Authorization = "Bearer YOUR_KEY" }

$boards = (Invoke-RestMethod "$api/boards" -Headers $auth).boards
$card = @{ title = "Check the backups"; dueDate = "2027-03-01" } | ConvertTo-Json
Invoke-RestMethod "$api/boards/$($boards[0].id)/cards" -Method Post -Headers $auth -ContentType "application/json" -Body $card`,
    python: `import requests  # pip install requests

api = "${url}"
auth = {"Authorization": "Bearer YOUR_KEY"}

boards = requests.get(f"{api}/boards", headers=auth).json()["boards"]
card = requests.post(f"{api}/boards/{boards[0]['id']}/cards", headers=auth,
                     json={"title": "Check the backups", "dueDate": "2027-03-01"})
card.raise_for_status()
print(card.json()["id"])`,
    javascript: `const api = "${url}";
const headers = { Authorization: "Bearer YOUR_KEY", "Content-Type": "application/json" };

const { boards } = await (await fetch(\`\${api}/boards\`, { headers })).json();
const res = await fetch(\`\${api}/boards/\${boards[0].id}/cards\`, {
  method: "POST", headers, body: JSON.stringify({ title: "Check the backups", dueDate: "2027-03-01" }),
});
if (!res.ok) throw new Error((await res.json()).error);`,
  };
}

const ENDPOINTS: [string, string, string][] = [
  ["GET", "/boards", "All shared boards"],
  ["GET", "/boards/{boardId}", "A board with its lists, cards and labels"],
  ["GET", "/boards/{boardId}/cards", "Cards, filtered with ?listId=, ?completed=true or false, ?q=text"],
  ["POST", "/boards/{boardId}/cards", "Add a card"],
  ["GET", "/cards/{cardId}", "A card with its checklist and comments"],
  ["PATCH", "/cards/{cardId}", "Change a card"],
  ["DELETE", "/cards/{cardId}", "Delete a card for everyone"],
  ["POST", "/cards/{cardId}/comments", "Comment on a card"],
  ["GET", "/members", "Members of the community"],
];

/** A refused request (403) explained in plain words; other errors as they are. */
const keyError = (e: unknown) =>
  /403|forbidden|owner/i.test(errMsg(e)) ? "Only the community owner can create or revoke API keys." : errMsg(e);

/** Keys for the server API, and how to use it. Only the owner sees this. */
function ApiCard() {
  const s = useStore();
  // API keys act on every shared board, so only the owner (not admins) may make them.
  const isOwner = s.community?.role === "owner";
  const [info, setInfo] = useState<ApiInfo | null>(null);
  const [name, setName] = useState("");
  const [write, setWrite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [created, setCreated] = useState<string | null>(null);
  const [guide, setGuide] = useState(false);
  const [lang, setLang] = useState<Lang>("curl");
  const path = "/api/v1/server/api-keys";
  useEffect(() => {
    if (!isOwner) return setInfo(null);
    api.communityExtra<ApiInfo>("GET", path).then(setInfo, () => setInfo(null));
  }, [s.community?.active, isOwner]);
  const copy = (text: string, what: string) => navigator.clipboard.writeText(text).then(() => s.notify(what), () => s.notify("Couldn't copy to the clipboard"));
  if (!isOwner || !info) return null; // owners only; older servers have no API
  const url = info.address.url;
  // Older servers don't report their id; the app knows it when it connects with a tallystone:// link.
  const peerId = info.address.peerId ?? s.community?.peerId;
  // The app's own connection to this server, when it runs through this computer.
  const own = s.community?.url;
  const local = own && /^http:\/\/127\.0\.0\.1:\d+$/.test(own) && !url.startsWith(own) ? `${own}/api/ext/v1` : null;
  const connectCmd = peerId ? `tallystone-server connect ${peerId}` : null;
  const viaConnect = "http://127.0.0.1:7480/api/ext/v1";
  // What AI apps need to start the server program themselves; a key just made is filled in.
  const mcpConfig = peerId
    ? JSON.stringify({ mcpServers: { tallystone: { command: "tallystone-server", args: ["mcp", peerId], env: { TALLYSTONE_API_KEY: created ?? "YOUR_KEY" } } } }, null, 2)
    : null;
  const create = async () => {
    setBusy(true);
    const r = await api
      .communityExtra<{ key: string; keys: ApiKey[] }>("POST", path, { name: name.trim(), access: write ? "write" : "read" })
      .catch((e) => void s.notify(keyError(e)));
    setBusy(false);
    if (r) {
      setInfo({ ...info, keys: r.keys });
      setCreated(r.key);
      setName("");
    }
  };
  const revoke = (k: ApiKey) =>
    s.ask({
      title: `Revoke "${k.name}"?`,
      message: "Anything using this key stops working right away. This can't be undone, but you can make a new key.",
      action: "Revoke",
      onConfirm: async () => {
        const r = await api.communityExtra<{ keys: ApiKey[] }>("DELETE", `${path}/${k.id}`).catch((e) => void s.notify(keyError(e)));
        if (r) setInfo({ ...info, keys: r.keys });
      },
    });
  const code = (text: string, what: string) => (
    <div className="flex items-start gap-2">
      <code className="min-w-0 flex-1 whitespace-pre-wrap break-all rounded-lg bg-app px-2.5 py-1.5 font-mono text-[11.5px] leading-5">{text}</code>
      <IconButton icon={Copy} label={`Copy ${what}`} className="h-7 w-7 shrink-0" size={13} onClick={() => copy(text, `Copied ${what}`)} />
    </div>
  );
  return (
    <Card title="API" description="Let scripts and other tools read this community's shared boards, and with write access add and change cards. Keys only work on this server.">
      <Row icon={Plug} title="API address" desc={REACH[info.address.reach]} stack>
        {code(url, "the address")}
      </Row>
      {connectCmd && (
        <Row icon={Globe} title="From anywhere, no port forwarding" desc={<>Run this on the computer with your tool, using the <button type="button" className="text-accent underline-offset-2 hover:underline" onClick={() => openUrl(SERVER_DOWNLOAD).catch(() => {})}>Tallystone server program</button> (Windows, Linux or macOS). It connects to this server peer-to-peer and encrypted, the same way as tallystone:// invite links, and serves the API at <code className="font-mono">{viaConnect}</code> while it runs.</>} stack>
          {code(connectCmd, "the command")}
        </Row>
      )}
      {mcpConfig && (
        <Row icon={Bot} title="AI apps (MCP), no port forwarding" desc={<>Let Claude, Cursor and other AI apps use the shared boards. Put the <button type="button" className="text-accent underline-offset-2 hover:underline" onClick={() => openUrl(SERVER_DOWNLOAD).catch(() => {})}>Tallystone server program</button> on the computer with the AI app, add this to the app's MCP settings, and set <code className="font-mono">command</code> to where you saved the program. It connects peer-to-peer and encrypted. A read-only key lets the AI look but not change anything.</>} stack>
          {code(mcpConfig, "the MCP settings")}
        </Row>
      )}
      {local && (
        <Row icon={Monitor} title="On this computer" desc="Through the Tallystone app's own connection, while the app is open. The address stays the same." stack>
          {code(local, "the address")}
        </Row>
      )}
      {created && (
        <div className="border-b border-line py-3.5">
          <Notice tone="warn" icon={KeyRound} action={<Button size="sm" variant="ghost" onClick={() => setCreated(null)}>Done</Button>}>
            Copy this key now. It won't be shown again; if it's lost, revoke it and make a new one.
          </Notice>
          <div className="mt-2">{code(created, "the key")}</div>
        </div>
      )}
      <Row title="New key" desc="Name it after what will use it. Read keys can only look; write keys can also add, change and delete cards.">
        <Input value={name} placeholder="Backup script" className="h-8 w-40" maxLength={60} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && name.trim() && create()} />
        <select value={write ? "write" : "read"} onChange={(e) => setWrite(e.target.value === "write")} className="h-8 rounded-lg border border-line-strong bg-app px-2 text-[12.5px] outline-none">
          <option value="read">Read only</option>
          <option value="write">Read and write</option>
        </select>
        <Button size="sm" disabled={!name.trim() || busy} onClick={create}>{busy ? <Loader2 size={13} className="animate-spin" /> : "Create"}</Button>
      </Row>
      {info.keys.length === 0 && <Empty>No API keys yet.</Empty>}
      {info.keys.map((k) => (
        <Item
          key={k.id}
          lead={<KeyRound size={15} className="text-muted" />}
          title={<>{k.name} <span className="ml-1 rounded bg-hover px-1.5 py-0.5 text-[10.5px] font-normal text-muted">{k.access === "write" ? "Read and write" : "Read only"}</span></>}
          meta={<><span className="font-mono">{k.hint}…</span> · made {timeAgo(k.createdAt)}{k.createdBy && ` by ${k.createdBy}`} · {k.lastUsedAt ? `last used ${timeAgo(k.lastUsedAt)}` : "never used"}</>}
        >
          <IconButton icon={Trash2} label={`Revoke ${k.name}`} className="h-7 w-7" size={14} onClick={() => revoke(k)} />
        </Item>
      ))}
      <div className="border-t border-line py-3">
        <button type="button" onClick={() => setGuide(!guide)} className="flex items-center gap-1.5 text-[12.5px] font-medium text-muted hover:text-fg" aria-expanded={guide}>
          <ChevronRight size={14} className={cn("transition-transform", guide && "rotate-90")} /> How to use the API
        </button>
        {guide && (
          <div className="mt-3 space-y-4 text-xs leading-5 text-muted">
            <div className="space-y-1.5">
              <p><b className="text-fg">Sign in</b> by sending the key with every request, in the header <code className="font-mono">Authorization: Bearer YOUR_KEY</code>. Requests and answers are JSON, so any language that can make web requests works, and so do web pages. Keep keys secret like passwords, and use an https:// address when the server is on the internet.</p>
              <p>Listing the boards and adding a card{connectCmd ? <> (with the connect command running, use <code className="font-mono">{viaConnect}</code> instead)</> : null}:</p>
              <div className="flex gap-1">
                {LANGS.map(([id, label]) => (
                  <button key={id} type="button" onClick={() => setLang(id)} className={cn("rounded-md px-2 py-1 text-[11.5px]", lang === id ? "bg-hover font-medium text-fg" : "hover:text-fg")}>{label}</button>
                ))}
              </div>
              {code(examples(url)[lang], "the example")}
            </div>
            <div className="space-y-1.5">
              <p><b className="text-fg">Generate a client</b> for your language, or explore the API in tools like Postman or Insomnia, from its OpenAPI description (no key needed):</p>
              {code(`${url}/openapi.json`, "the address")}
            </div>
            <div>
              <p className="mb-1.5"><b className="text-fg">Addresses</b>, after <code className="font-mono">{url}</code>:</p>
              <table className="w-full text-left">
                <tbody>
                  {ENDPOINTS.map(([m, p, d]) => (
                    <tr key={m + p} className="border-t border-line align-top">
                      <td className="w-14 py-1.5 font-mono font-semibold text-fg">{m}</td>
                      <td className="py-1.5 pr-3 font-mono text-fg">{p}</td>
                      <td className="py-1.5">{d}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="space-y-1.5">
              <p><b className="text-fg">Adding and changing cards.</b> Send any of these fields: <code className="font-mono">title</code>, <code className="font-mono">description</code>, <code className="font-mono">listId</code>, <code className="font-mono">dueDate</code> and <code className="font-mono">startDate</code> (like <code className="font-mono">"2027-03-01"</code>, or <code className="font-mono">null</code> to clear), <code className="font-mono">priority</code> (0 none to 4 urgent), <code className="font-mono">completed</code>, <code className="font-mono">archived</code> and <code className="font-mono">labels</code> (label names or ids). A new card needs a title and goes in the first list unless you give a <code className="font-mono">listId</code>.</p>
            </div>
            <p><b className="text-fg">Good to know.</b> Ids come from the answers, starting with <code className="font-mono">/boards</code>. Changes show up for members right away, and the community's activity list shows them under the key's name. A key can make 240 requests a minute; past that the answer is 429. Errors come back with a short message in <code className="font-mono">error</code>.</p>
          </div>
        )}
      </div>
    </Card>
  );
}
