import { CalendarDays, Copy, GitPullRequest, Mail, MessageSquare, Smartphone, Trash2, Webhook } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type RemoteBoard } from "../lib/api";
import { useStore } from "../lib/store";
import { timeAgo } from "../lib/utils";
import { Card, Empty, Item, Row } from "./settings/kit";
import { Button, IconButton, Input, Select } from "./ui";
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
  if (supported === null && !c.peer) return <div className="shimmer h-32 rounded-2xl" />;
  if (c.peer || supported === false)
    return (
      <Card title="Extras" description="Calendar feeds, a phone page, daily emails, webhooks, GitHub links and a Discord command.">
        <Empty>
          {c.peer
            ? "These need a community server with a public web address (a domain or a forwarded port). Peer-to-peer communities don't have one."
            : "This community's server is too old for extras. Ask the owner to update it."}
        </Empty>
      </Card>
    );
  return (
    <>
      <PersonalExtras />
      {isAdmin && <Integrations />}
      {isAdmin && <EmailSettings />}
      {isAdmin && <CrashReports />}
    </>
  );
}

function PersonalExtras() {
  const s = useStore();
  const [email, setEmail] = useState<string | null>(null);
  useEffect(() => {
    api.communityExtra("GET", "/api/v1/me").then((r: { email: string }) => setEmail(r.email ?? ""));
  }, []);
  const copy = (text: string, what: string) => navigator.clipboard.writeText(text).then(() => s.notify(what), () => s.notify("Couldn't copy to the clipboard"));
  return (
    <Card title={tr("Your extras")} description="Personal links for you. They work because this community's server has a public web address.">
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
            if (link) copy(link, "Phone link copied. Open it in your phone's browser within 10 minutes; it works once.");
          }}
        >
          Copy phone link
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={async () => {
            if (await s.run(() => api.communityExtra("DELETE", "/api/v1/me/phone"))) s.notify("Your phones were signed out");
          }}
        >
          Sign out phones
        </Button>
      </Row>
      <Row icon={Mail} title="Daily email" desc="Cards assigned to you that are due, and what changed. Leave empty to stop. An admin has to set up email first.">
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
  const copy = (text: string) => navigator.clipboard.writeText(text).then(() => s.notify("Copied"), () => s.notify("Couldn't copy to the clipboard"));
  return (
    <Card title={tr("Integrations")} description="Let other tools add cards to shared boards. Only admins see this.">
      <Row icon={Webhook} title="Webhooks and GitHub" desc="Incoming webhooks add a card for every message. GitHub links pull requests to cards by their code and moves them when merged." stack>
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
        {hooks.length > 0 && (
          <div>
            {hooks.map((h) => (
              <Item
                key={h.id}
                lead={h.kind === "github" ? <GitPullRequest size={15} className="shrink-0 text-muted" /> : <Webhook size={15} className="shrink-0 text-muted" />}
                title={h.name || (h.kind === "github" ? "GitHub" : "Webhook")}
                meta={`Adds to ${boardName(h.boardUid)}${h.by ? ` · by ${h.by}` : ""} · ${timeAgo(h.createdAt)}`}
              >
                <IconButton icon={Trash2} label={tr("Remove")} onClick={async () => { await s.run(() => api.communityExtra("DELETE", `/api/v1/hooks/${h.id}`)); load(); }} />
              </Item>
            ))}
          </div>
        )}
      </Row>
      <Row
        icon={MessageSquare}
        title="Discord /tally command"
        desc={<>Create an application at discord.com/developers, set its Interactions Endpoint URL to <code className="select-all text-fg">{url}/discord</code>, then paste its public key. Members can use /tally add and /tally list.</>}
        stack
      >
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
      </Row>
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
  const field = (k: string, label: string, placeholder: string) => (
    <label className="space-y-1">
      <span className="text-[11.5px] text-muted">{label}</span>
      <Input value={String(v[k] ?? "")} onChange={(e) => setV({ ...v, [k]: e.target.value })} placeholder={placeholder} className="h-8 w-full" />
    </label>
  );
  return (
    <Card title={tr("Email digest")} description="The server emails each member who added an address once a day, using your own mail provider's SMTP settings. Only admins see this.">
      <div className="grid grid-cols-2 gap-3 py-3">
        {field("smtpHost", "SMTP server", "smtp.example.com")}
        {field("smtpPort", "Port", "587")}
        {field("smtpUser", "Username", "you@example.com")}
        <label className="space-y-1">
          <span className="text-[11.5px] text-muted">Password</span>
          <Input type="password" value={pass} onChange={(e) => setPass(e.target.value)} placeholder={v.smtpPassSet ? "Saved (type to change)" : "Password"} className="h-8 w-full" />
        </label>
        {field("smtpFrom", "From", "Team <bot@example.com>")}
        <label className="space-y-1">
          <span className="text-[11.5px] text-muted">Send every day at</span>
          <Select value={String(v.digestHour ?? "")} onChange={(e) => setV({ ...v, digestHour: e.target.value })} className="h-8 w-full">
            <option value="">Don't send</option>
            {Array.from({ length: 24 }, (_, h) => <option key={h} value={String(h)}>{String(h).padStart(2, "0")}:00 UTC</option>)}
          </Select>
        </label>
      </div>
      <div className="flex justify-end gap-2 border-t border-line py-3">
        <Button
          size="sm"
          onClick={async () => {
            const { smtpPassSet: _ignored, ...rest } = v;
            const r = await s.run(() => api.communityExtra("PATCH", "/api/v1/extras", { ...rest, smtpPass: pass }));
            if (r) {
              setV(r);
              setPass("");
              s.notify(v.smtpPassSet && !r.smtpPassSet ? "Saved. Enter the password again for the new mail server" : "Email settings saved");
            }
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
    <Card title={tr("Crash reports")} description="Sent by members who turned on crash reports (Settings → Help & about). Only admins see this.">
      <div className="max-h-72 space-y-1 overflow-y-auto py-2">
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
