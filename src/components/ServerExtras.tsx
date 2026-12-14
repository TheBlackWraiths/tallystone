import { CalendarDays, Copy, GitPullRequest, Mail, MessageSquare, Smartphone, Trash2, Webhook } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type RemoteBoard } from "../lib/api";
import { useStore } from "../lib/store";
import { timeAgo } from "../lib/utils";
import { Card } from "./settings/kit";
import { Button, IconButton, Input, Select, Toggle } from "./ui";
import { t as tr } from "../lib/i18n";

/** Server features that need the community server reachable at a web address. */
export function ServerExtras({ isAdmin }: { isAdmin: boolean }) {
  const s = useStore();
  const c = s.community!;
  const [supported, setSupported] = useState<boolean | null>(null);
  useEffect(() => {
    // Older servers don't have these routes.
    api.communityExtra("GET", "/api/v1/me").then((r: { email?: string }) => setSupported(r.email !== undefined)).catch(() => setSupported(false));
  }, [c.active]);
  if (c.peer || supported === false) return null;
  if (supported === null) return null;
  return (
    <>
      <PersonalExtras />
      {isAdmin && <Integrations />}
      {isAdmin && <EmailSettings />}
      {isAdmin && <CrashReports />}
    </>
  );
}

function Row({ icon: Icon, title, desc, children }: { icon: typeof Mail; title: string; desc: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-3 border-b border-line py-3 last:border-0">
      <Icon size={16} className="shrink-0 text-muted" />
      <div className="min-w-[12rem] flex-1">
        <div className="text-[13px] font-medium">{title}</div>
        <div className="text-xs text-muted">{desc}</div>
      </div>
      <div className="flex items-center gap-2">{children}</div>
    </div>
  );
}

function PersonalExtras() {
  const s = useStore();
  const [email, setEmail] = useState<string | null>(null);
  const [crash, setCrash] = useState(false);
  useEffect(() => {
    api.communityExtra("GET", "/api/v1/me").then((r: { email: string }) => setEmail(r.email ?? ""));
    api.getCrashReports().then(setCrash);
  }, []);
  const copy = (text: string, what: string) => navigator.clipboard.writeText(text).then(() => s.notify(what));
  return (
    <Card title={tr("Your extras")} description="These work when your community server has a public web address.">
      <Row icon={CalendarDays} title="Calendar feed" desc="Due dates from shared boards in Google Calendar, Outlook or Apple Calendar. Making a new link turns off the old one.">
        <Button
          size="sm"
          icon={Copy}
          onClick={async () => {
            const r = await s.run(() => api.communityExtra<{ url: string }>("POST", "/api/v1/me/feed", {}));
            if (r) copy(r.url, "Calendar link copied. Add it as a calendar subscription.");
          }}
        >
          Copy calendar link
        </Button>
      </Row>
      <Row icon={Smartphone} title="On your phone" desc="A simple page to see shared boards, tick cards off and add new ones. The link signs in as you, so keep it to yourself.">
        <Button
          size="sm"
          icon={Copy}
          onClick={async () => {
            const link = await s.run(() => api.communityMobileLink());
            if (link) copy(link, "Phone link copied. Open it in your phone's browser.");
          }}
        >
          Copy phone link
        </Button>
      </Row>
      <Row icon={Mail} title="Daily email" desc="Cards assigned to you that are due, and what changed. Leave empty to stop.">
        {email !== null && (
          <form
            className="flex items-center gap-2"
            onSubmit={async (e) => {
              e.preventDefault();
              const ok = await s.run(() => api.communityExtra("PATCH", "/api/v1/me", { email }).then(() => true));
              if (ok) s.notify(email ? "Email saved" : "Daily email turned off");
            }}
          >
            <Input value={email} onChange={(e) => setEmail(e.target.value)} placeholder="you@example.com" className="h-8 w-52" />
            <Button size="sm" type="submit">{tr("Save")}</Button>
          </form>
        )}
      </Row>
      <Row icon={MessageSquare} title={tr("Crash reports")} desc="If Tallystone crashes, send the details to this community's admins next time it starts.">
        <Toggle checked={crash} onChange={async (v) => { await s.run(() => api.setCrashReports(v)); setCrash(v); }} />
      </Row>
    </Card>
  );
}

interface Hook { id: number; kind: "incoming" | "github"; name: string; boardUid: string; listUid: string; doneListUid: string; by: string | null; createdAt: number }

function BoardListPicker({ boards, board, setBoard, list, setList, allowFirst }: {
  boards: RemoteBoard[]; board: string; setBoard: (v: string) => void; list: string; setList: (v: string) => void; allowFirst: string;
}) {
  const [lists, setLists] = useState<{ uid: string; name: string }[]>([]);
  useEffect(() => {
    if (board) api.boardListUids(board).then(setLists).catch(() => setLists([]));
  }, [board]);
  return (
    <>
      <Select value={board} onChange={(e) => (setBoard(e.target.value), setList(""))} className="h-8">
        <option value="">Board…</option>
        {boards.map((b) => <option key={b.uid} value={b.uid}>{b.name}</option>)}
      </Select>
      <Select value={list} onChange={(e) => setList(e.target.value)} className="h-8" disabled={!board}>
        <option value="">{allowFirst}</option>
        {lists.map((l) => <option key={l.uid} value={l.uid}>{l.name}</option>)}
      </Select>
    </>
  );
}

function Integrations() {
  const s = useStore();
  const url = s.community?.url?.replace(/\/$/, "") ?? "";
  const [hooks, setHooks] = useState<Hook[]>([]);
  const [boards, setBoards] = useState<RemoteBoard[]>([]);
  const [kind, setKind] = useState<"incoming" | "github">("incoming");
  const [name, setName] = useState("");
  const [board, setBoard] = useState("");
  const [list, setList] = useState("");
  const [made, setMade] = useState<{ url: string; secret: string; kind: string } | null>(null);
  const [discord, setDiscord] = useState({ discordPublicKey: "", discordBoard: "", discordList: "" });
  const [appId, setAppId] = useState("");
  const [bot, setBot] = useState("");
  const load = () => api.communityExtra<{ hooks: Hook[] }>("GET", "/api/v1/hooks").then((r) => setHooks(r.hooks)).catch(() => {});
  useEffect(() => {
    load();
    api.communityRemoteBoards().then(setBoards).catch(() => {});
    api.communityExtra<typeof discord>("GET", "/api/v1/extras").then((r) => setDiscord({ discordPublicKey: r.discordPublicKey, discordBoard: r.discordBoard, discordList: r.discordList }));
  }, []);
  const boardName = (uid: string) => boards.find((b) => b.uid === uid)?.name ?? "a removed board";
  const copy = (text: string) => navigator.clipboard.writeText(text).then(() => s.notify("Copied"));
  return (
    <Card title={tr("Integrations")} description="Let other tools add cards. Your server must be reachable from the internet for these.">
      <div className="space-y-2 pb-3">
        <div className="flex flex-wrap items-center gap-2">
          <Select value={kind} onChange={(e) => setKind(e.target.value as "incoming" | "github")} className="h-8">
            <option value="incoming">Incoming webhook</option>
            <option value="github">GitHub pull requests</option>
          </Select>
          <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="Name (optional)" className="h-8 w-40" />
          <BoardListPicker boards={boards} board={board} setBoard={setBoard} list={list} setList={setList} allowFirst={kind === "github" ? "Move merged to… (optional)" : "First list"} />
          <Button
            size="sm"
            variant="primary"
            icon={kind === "github" ? GitPullRequest : Webhook}
            disabled={!board}
            onClick={async () => {
              const body = kind === "github" ? { kind, name, boardUid: board, doneListUid: list } : { kind, name, boardUid: board, listUid: list };
              const r = await s.run(() => api.communityExtra<{ url: string; secret: string }>("POST", "/api/v1/hooks", body));
              if (r) {
                setMade({ ...r, kind });
                setName("");
                load();
              }
            }}
          >
            Create
          </Button>
        </div>
        {made && (
          <div className="anim-drop space-y-1.5 rounded-lg border border-accent/40 bg-accent/5 p-3 text-xs">
            <div className="font-medium">Copy this now. It won't be shown again.</div>
            <div className="flex items-center gap-2"><code className="min-w-0 flex-1 truncate rounded bg-card px-2 py-1">{made.url}</code><IconButton icon={Copy} label={tr("Copy URL")} onClick={() => copy(made.url)} /></div>
            {made.kind === "github" ? (
              <p className="text-muted">
                In your GitHub repository: Settings → Webhooks → Add webhook. Paste the URL, set content type to <b>application/json</b>, use <b>{made.secret}</b> as the secret, and pick <b>Pull requests</b>.
                Put a card's code (shown in the card, like TS-1a2b3c4d) in a pull request's title, description or branch to link it.
              </p>
            ) : (
              <p className="text-muted">POST JSON like <code>{`{"title": "…", "description": "…"}`}</code> to this URL. Slack/Discord-style <code>{`{"text": "…"}`}</code> works too.</p>
            )}
          </div>
        )}
        {hooks.map((h) => (
          <div key={h.id} className="flex items-center gap-2 rounded-md px-2 py-1.5 text-[13px] hover:bg-hover/40">
            {h.kind === "github" ? <GitPullRequest size={14} className="text-muted" /> : <Webhook size={14} className="text-muted" />}
            <span className="min-w-0 flex-1 truncate">
              {h.name || (h.kind === "github" ? "GitHub" : "Webhook")} <span className="text-muted">→ {boardName(h.boardUid)}{h.by ? ` · by ${h.by}` : ""} · {timeAgo(h.createdAt)}</span>
            </span>
            <IconButton icon={Trash2} label={tr("Remove")} onClick={async () => { await s.run(() => api.communityExtra("DELETE", `/api/v1/hooks/${h.id}`)); load(); }} />
          </div>
        ))}
      </div>
      <div className="space-y-2 border-t border-line py-3">
        <div className="flex items-center gap-2 text-[13px] font-medium"><MessageSquare size={15} className="text-muted" /> Discord</div>
        <p className="text-xs text-muted">
          Create an application at discord.com/developers, set its <b>Interactions Endpoint URL</b> to <code className="select-all">{url}/discord</code>, then paste its public key below.
          Members can use <b>/tally add</b> and <b>/tally list</b>.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Input value={discord.discordPublicKey} onChange={(e) => setDiscord({ ...discord, discordPublicKey: e.target.value })} placeholder="Public key" className="h-8 w-72" />
          <BoardListPicker boards={boards} board={discord.discordBoard} setBoard={(v) => setDiscord((d) => ({ ...d, discordBoard: v }))} list={discord.discordList} setList={(v) => setDiscord((d) => ({ ...d, discordList: v }))} allowFirst="First list" />
          <Button size="sm" onClick={async () => { const r = await s.run(() => api.communityExtra("PATCH", "/api/v1/extras", discord)); if (r) s.notify("Discord settings saved"); }}>Save</Button>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Input value={appId} onChange={(e) => setAppId(e.target.value)} placeholder="Application ID" className="h-8 w-48" />
          <Input type="password" value={bot} onChange={(e) => setBot(e.target.value)} placeholder="Bot token (used once, not saved)" className="h-8 w-64" />
          <Button size="sm" disabled={!appId || !bot} onClick={async () => { const ok = await s.run(() => api.discordRegister(appId, bot).then(() => true)); if (ok) { setBot(""); s.notify("/tally command added to Discord"); } }}>Add /tally command</Button>
        </div>
      </div>
    </Card>
  );
}

function EmailSettings() {
  const s = useStore();
  const [v, setV] = useState<Record<string, string | boolean> | null>(null);
  const [pass, setPass] = useState("");
  useEffect(() => {
    api.communityExtra("GET", "/api/v1/extras").then(setV).catch(() => {});
  }, []);
  if (!v) return null;
  const field = (k: string, placeholder: string, w = "w-48") => (
    <Input value={String(v[k] ?? "")} onChange={(e) => setV({ ...v, [k]: e.target.value })} placeholder={placeholder} className={`h-8 ${w}`} />
  );
  return (
    <Card title={tr("Email digest")} description="The server emails each member who added an address once a day. Uses your own mail provider's SMTP settings.">
      <div className="flex flex-wrap items-center gap-2 pb-3">
        {field("smtpHost", "smtp.example.com")}
        {field("smtpPort", "587", "w-20")}
        {field("smtpUser", "Username")}
        <Input type="password" value={pass} onChange={(e) => setPass(e.target.value)} placeholder={v.smtpPassSet ? "Password (saved)" : "Password"} className="h-8 w-40" />
        {field("smtpFrom", "From: Team <bot@example.com>", "w-64")}
        <Select value={String(v.digestHour ?? "")} onChange={(e) => setV({ ...v, digestHour: e.target.value })} className="h-8">
          <option value="">Don't send</option>
          {Array.from({ length: 24 }, (_, h) => <option key={h} value={String(h)}>{String(h).padStart(2, "0")}:00 UTC</option>)}
        </Select>
        <Button
          size="sm"
          onClick={async () => {
            const { smtpPassSet: _ignored, ...rest } = v;
            const r = await s.run(() => api.communityExtra("PATCH", "/api/v1/extras", { ...rest, smtpPass: pass }));
            if (r) { setV(r); setPass(""); s.notify("Email settings saved"); }
          }}
        >
          Save
        </Button>
        <Button size="sm" variant="ghost" onClick={async () => { const r = await s.run(() => api.communityExtra<{ to: string }>("POST", "/api/v1/extras/test-email", {})); if (r) s.notify(`Test email sent to ${r.to}`); }}>Send test</Button>
      </div>
    </Card>
  );
}

function CrashReports() {
  const [list, setList] = useState<{ id: number; user: string; version: string; os: string; message: string; at: number }[] | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  useEffect(() => {
    api.communityExtra<{ crashes: NonNullable<typeof list> }>("GET", "/api/v1/crashes").then((r) => setList(r.crashes)).catch(() => setList([]));
  }, []);
  if (!list?.length) return null;
  return (
    <Card title={tr("Crash reports")} description="Sent by members who turned on crash reports.">
      <div className="max-h-72 space-y-1 overflow-y-auto pb-3">
        {list.map((r) => (
          <div key={r.id} className="rounded-md px-2 py-1.5 text-[13px] hover:bg-hover/40">
            <button className="flex w-full items-baseline gap-2 text-left" onClick={() => setOpen(open === r.id ? null : r.id)}>
              <span className="font-medium">{r.user}</span>
              <span className="min-w-0 flex-1 truncate text-muted">{r.message.split("\n")[0]}</span>
              <span className="shrink-0 text-[11px] text-subtle">v{r.version} · {r.os} · {timeAgo(r.at)}</span>
            </button>
            {open === r.id && <pre className="anim-drop mt-1.5 max-h-60 overflow-auto whitespace-pre-wrap rounded bg-card p-2 text-[11px] text-muted">{r.message}</pre>}
          </div>
        ))}
      </div>
    </Card>
  );
}
