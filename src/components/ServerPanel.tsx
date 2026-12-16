import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Archive, Database, Download, HardDrive, Loader2, Power, RefreshCw, RotateCcw, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { useStore } from "../lib/store";
import { formatSize, timeAgo } from "../lib/utils";
import { Card, Dot, Empty, Item, Notice, Row } from "./settings/kit";
import { Button, IconButton, Input, Toggle } from "./ui";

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
          title={new Date(b.at).toLocaleString()}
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
                message: `The community goes back to how it was on ${new Date(b.at).toLocaleString()}. Changes made on the server since then are undone; members keep any newer copies on their own computers. The current state is saved as a backup first, so you can undo this.`,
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
      <div className="text-lg font-semibold tabular-nums">{n.toLocaleString()}</div>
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
