import { Check, Cloud, CloudOff, Copy, Link2, LogOut, Plus, RefreshCw, Server, Trash2, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type CommunityInvite, type CommunityMember, type CommunityRole, type RemoteBoard } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, errMsg, timeAgo } from "../lib/utils";
import { Avatar, Button, IconButton, Input, Select } from "./ui";

const ROLES: [CommunityRole, string][] = [["owner", "Owner"], ["admin", "Admin"], ["member", "Member"], ["viewer", "Viewer"]];
const RANK: Record<CommunityRole, number> = { owner: 3, admin: 2, member: 1, viewer: 0 };
const EXPIRY: [number, string][] = [[24, "1 day"], [72, "3 days"], [168, "7 days"], [0, "Never"]];

function Panel({ title, desc, children, icon: Icon }: { title: string; desc?: React.ReactNode; icon?: typeof Cloud; children: React.ReactNode }) {
  return (
    <div className="border-b border-line py-4 last:border-0">
      <div className="flex items-center gap-2 text-[13px] font-medium">
        {Icon && <Icon size={15} className="text-muted" />}
        {title}
      </div>
      {desc && <div className="mt-0.5 text-xs text-muted">{desc}</div>}
      <div className="mt-3">{children}</div>
    </div>
  );
}

function copy(text: string, notify: (m: string) => void, what = "Copied") {
  navigator.clipboard.writeText(text).then(() => notify(what));
}

export function CommunitySettings() {
  const s = useStore();
  const c = s.community;
  useEffect(() => {
    s.refreshCommunity();
    const t = window.setInterval(() => useStore.getState().refreshCommunity(), 5000);
    return () => window.clearInterval(t);
  }, []);
  return (
    <section id="settings-community" className="scroll-mt-6">
      <h2 className="mb-1 mt-8 text-[11px] font-medium uppercase tracking-wide text-subtle">Community</h2>
      <div className="rounded-xl border border-line bg-panel px-5">
        {!c ? <div className="py-4 text-xs text-muted">Loading…</div> : c.connected ? <Connected /> : <NotConnected />}
      </div>
    </section>
  );
}

function NotConnected() {
  const s = useStore();
  const me = s.members.find((m) => m.id === s.currentMemberId);
  const [link, setLink] = useState("");
  const [name, setName] = useState(me?.name && me.name !== "You" ? me.name : "");
  const [hostName, setHostName] = useState("");
  const [port, setPort] = useState("7420");
  const [busy, setBusy] = useState<"join" | "host" | null>(null);

  const join = async () => {
    setBusy("join");
    const st = await s.run(() => api.communityConnect(link, name));
    setBusy(null);
    if (st) {
      useStore.setState({ community: st });
      s.notify(`Joined ${st.communityName}`);
    }
  };
  const host = async () => {
    setBusy("host");
    const st = await s.run(() => api.communityHostStart(Number(port) || 7420, hostName));
    setBusy(null);
    if (st) {
      useStore.setState({ community: st });
      s.notify("Your community server is running");
    }
  };
  return (
    <>
      <div className="py-4 text-xs leading-5 text-muted">
        Share boards with your team or community. Everyone's app keeps shared boards in sync through a small server you control. Your other boards stay private on this computer.
      </div>
      <Panel title="Join a community" icon={Link2} desc="Paste the invite link someone sent you.">
        <div className="space-y-2">
          <Input value={link} placeholder="https://boards.example.com/join/…" onChange={(e) => setLink(e.target.value)} />
          <div className="flex gap-2">
            <Input value={name} placeholder="Your display name" className="flex-1" onChange={(e) => setName(e.target.value)} />
            <Button variant="primary" onClick={join} disabled={!link.trim() || !name.trim() || busy !== null}>
              {busy === "join" ? "Joining…" : "Join"}
            </Button>
          </div>
        </div>
      </Panel>
      <Panel
        title="Start a community"
        icon={Server}
        desc={
          <>
            Run the community server inside this app. People on your network can join right away. To reach people over the internet, forward the port or run the standalone server on a host (see the project README).
          </>
        }
      >
        <div className="flex gap-2">
          <Input value={hostName} placeholder="Community name" className="flex-1" onChange={(e) => setHostName(e.target.value)} />
          <Input value={port} className="w-24" title="Port" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} />
          <Button variant="primary" onClick={host} disabled={busy !== null || !hostName.trim()}>
            {busy === "host" ? "Starting…" : "Start hosting"}
          </Button>
        </div>
      </Panel>
    </>
  );
}

function Connected() {
  const s = useStore();
  const c = s.community!;
  const role = c.role ?? "member";
  const isAdmin = RANK[role] >= 2;
  const [members, setMembers] = useState<CommunityMember[]>([]);
  const [renaming, setRenaming] = useState<string | null>(null);

  const loadMembers = () => api.communityMembers().then(setMembers).catch(() => {});
  useEffect(() => {
    if (!c.revoked) loadMembers();
  }, [c.revoked, c.url]);

  const disconnect = (leave: boolean) =>
    s.ask({
      title: leave ? "Leave community?" : "Disconnect?",
      message: leave
        ? "You'll be removed from the community. Shared boards stay on this computer as private copies."
        : "This computer stops syncing. Shared boards stay here as private copies, and you stay a member.",
      action: leave ? "Leave" : "Disconnect",
      onConfirm: async () => {
        await s.run(() => api.communityDisconnect(leave));
        if (c.host.running) await s.run(() => api.communityHostStop());
        s.refreshCommunity();
      },
    });

  return (
    <>
      <div className="flex items-center gap-3 border-b border-line py-4">
        <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-line-strong bg-app">
          {c.revoked ? <CloudOff size={16} className="text-rose-400" /> : <Cloud size={16} />}
        </div>
        <div className="min-w-0 flex-1">
          {renaming !== null ? (
            <form
              className="flex gap-2"
              onSubmit={async (e) => {
                e.preventDefault();
                await s.run(() => api.communityRename(renaming));
                setRenaming(null);
                s.refreshCommunity();
              }}
            >
              <Input autoFocus value={renaming} className="h-7 flex-1" onChange={(e) => setRenaming(e.target.value)} />
              <Button size="sm" type="submit" disabled={!renaming.trim()}>Save</Button>
            </form>
          ) : (
            <button
              className={cn("truncate text-left text-[14px] font-semibold", role === "owner" && "hover:underline")}
              title={role === "owner" ? "Rename community" : undefined}
              onClick={() => role === "owner" && setRenaming(c.communityName ?? "")}
            >
              {c.communityName ?? "Community"}
            </button>
          )}
          <div className="truncate text-xs text-muted">
            {c.url} · signed in as {c.userName || "you"} ({role})
          </div>
        </div>
        <div className="text-right text-xs">
          {c.revoked ? (
            <span className="text-rose-400">Access revoked</span>
          ) : c.lastError ? (
            <span className="text-amber-500" title={c.lastError}>Sync issue</span>
          ) : (
            <span className="text-muted">{c.lastSync ? `Synced ${timeAgo(c.lastSync)}` : "Connecting…"}</span>
          )}
        </div>
        <IconButton icon={RefreshCw} label="Sync now" size={14} className="h-8 w-8" onClick={() => api.communitySyncNow().then(() => setTimeout(() => s.refreshCommunity(), 800))} />
      </div>
      {c.lastError && !c.revoked && <div className="border-b border-line py-2.5 text-xs text-amber-500">{c.lastError}</div>}
      {c.revoked && (
        <div className="border-b border-line py-3 text-xs text-muted">
          The server no longer accepts this computer's access. You may have been removed. Disconnect, then join again with a new invite.
        </div>
      )}

      {c.host.running && <HostPanel />}
      {!c.revoked && <SharedBoards />}
      {!c.revoked && isAdmin && <Invites myRole={role} />}
      {!c.revoked && (
        <Panel title={`Members (${members.length})`} icon={Users}>
          <div className="space-y-1">
            {members.map((m) => {
              const canManage = isAdmin && m.uid !== c.userUid && RANK[m.role] <= RANK[role];
              return (
                <div key={m.uid} className="flex items-center gap-2.5 rounded-md px-1 py-1">
                  <Avatar name={m.name} color={m.color} size={24} />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[13px]">
                      {m.name} {m.uid === c.userUid && <span className="text-subtle">(you)</span>}
                    </div>
                    <div className="text-[11px] text-subtle">{m.lastSeen ? `Active ${timeAgo(m.lastSeen)}` : "Never active"}</div>
                  </div>
                  {canManage ? (
                    <>
                      <Select
                        value={m.role}
                        className="h-7 text-xs"
                        onChange={async (e) => {
                          await s.run(() => api.communitySetRole(m.uid, e.target.value as CommunityRole));
                          loadMembers();
                        }}
                      >
                        {ROLES.filter(([r]) => RANK[r] <= RANK[role]).map(([r, l]) => <option key={r} value={r}>{l}</option>)}
                      </Select>
                      <IconButton
                        icon={Trash2}
                        label="Remove member"
                        size={13}
                        className="h-7 w-7"
                        onClick={() =>
                          s.ask({
                            title: `Remove ${m.name}?`,
                            message: "They lose access to every shared board. Their past changes stay.",
                            action: "Remove",
                            onConfirm: async () => {
                              await s.run(() => api.communityRemoveMember(m.uid));
                              loadMembers();
                            },
                          })
                        }
                      />
                    </>
                  ) : (
                    <span className="text-xs capitalize text-muted">{m.role}</span>
                  )}
                </div>
              );
            })}
          </div>
        </Panel>
      )}
      <div className="flex justify-end gap-2 py-4">
        {!c.revoked && role !== "owner" && <Button size="sm" variant="ghost" icon={LogOut} onClick={() => disconnect(true)}>Leave community</Button>}
        <Button size="sm" icon={CloudOff} onClick={() => disconnect(false)}>{c.host.running ? "Stop hosting and disconnect" : "Disconnect"}</Button>
      </div>
    </>
  );
}

function HostPanel() {
  const s = useStore();
  const h = s.community!.host;
  const [pub, setPub] = useState(h.publicUrl ?? "");
  return (
    <Panel
      title="Hosting on this computer"
      icon={Server}
      desc="The server runs while this app is open and starts again with it. Keep this computer on so others can sync."
    >
      <div className="space-y-2 text-xs">
        <div className="flex items-center gap-2">
          <span className="w-28 text-muted">Network address</span>
          <code className="min-w-0 flex-1 truncate rounded bg-app px-2 py-1 font-mono">{h.lanUrl ?? `port ${h.port}`}</code>
        </div>
        <div className="flex items-center gap-2">
          <span className="w-28 text-muted">Public address</span>
          <Input value={pub} placeholder="Optional, e.g. https://boards.example.com" className="h-7 flex-1" onChange={(e) => setPub(e.target.value)} />
          <Button
            size="sm"
            onClick={async () => {
              const ok = await s.run(() => api.communitySetPublicUrl(pub).then(() => true));
              if (ok) {
                s.notify(pub.trim() ? "Invite links will use the public address" : "Invite links will use the network address");
                s.refreshCommunity();
              }
            }}
          >
            Save
          </Button>
        </div>
        <div className="text-subtle">Set a public address if you forward the port or put the server behind a tunnel or domain. Invite links use it.</div>
      </div>
    </Panel>
  );
}

function SharedBoards() {
  const s = useStore();
  const c = s.community!;
  const [remote, setRemote] = useState<RemoteBoard[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [ws, setWs] = useState<number>(s.workspaceId ?? s.workspaces[0]?.id ?? 0);
  const load = () => api.communityRemoteBoards().then((r) => { setRemote(r); setError(null); }).catch((e) => setError(errMsg(e)));
  useEffect(() => {
    load();
  }, [c.linkedBoardIds.join(",")]);

  const shareable = s.boards.filter((b) => !b.archived && !c.linkedBoardIds.includes(b.id));
  const [pick, setPick] = useState<number>(0);

  return (
    <Panel title="Shared boards" icon={Cloud} desc="Boards on this server. Add one to keep a synced copy here, or share one of your boards.">
      {error && <div className="mb-2 text-xs text-rose-400">{error}</div>}
      <div className="space-y-1">
        {remote?.length === 0 && <div className="text-xs text-subtle">No boards are shared yet.</div>}
        {remote?.map((b) => (
          <div key={b.uid} className="flex items-center gap-2 rounded-md border border-line px-2.5 py-1.5">
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13px]">{b.name}</div>
              <div className="text-[11px] text-subtle">{b.cards} cards</div>
            </div>
            {b.localBoardId ? (
              <>
                <span className="flex items-center gap-1 text-xs text-muted"><Check size={13} /> Synced</span>
                <Button size="sm" variant="ghost" onClick={() => s.openBoard(b.localBoardId!)}>Open</Button>
              </>
            ) : (
              <Button
                size="sm"
                icon={Plus}
                disabled={!ws}
                onClick={async () => {
                  const id = await s.run(() => api.communityJoinBoard(b.uid, b.name, ws));
                  if (id) {
                    await Promise.all([s.refreshNav(), s.refreshCommunity()]);
                    s.notify(`Added "${b.name}". Cards will appear in a moment.`);
                    load();
                  }
                }}
              >
                Add
              </Button>
            )}
          </div>
        ))}
      </div>
      {remote && remote.some((b) => !b.localBoardId) && s.workspaces.length > 1 && (
        <div className="mt-2 flex items-center gap-2 text-xs text-muted">
          Add boards to
          <Select value={ws} className="h-7 text-xs" onChange={(e) => setWs(Number(e.target.value))}>
            {s.workspaces.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
          </Select>
        </div>
      )}
      {c.role !== "viewer" && shareable.length > 0 && (
        <div className="mt-3 flex gap-2">
          <Select value={pick} className="flex-1" onChange={(e) => setPick(Number(e.target.value))}>
            <option value={0}>Share one of your boards…</option>
            {shareable.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
          </Select>
          <Button
            disabled={!pick}
            onClick={async () => {
              const ok = await s.run(() => api.communityShareBoard(pick).then(() => true));
              if (ok) {
                setPick(0);
                await s.refreshCommunity();
                s.notify("Board shared. Members can add it from their Community settings.");
              }
            }}
          >
            Share
          </Button>
        </div>
      )}
    </Panel>
  );
}

function Invites({ myRole }: { myRole: CommunityRole }) {
  const s = useStore();
  const [role, setRole] = useState<CommunityRole>("member");
  const [uses, setUses] = useState("5");
  const [hours, setHours] = useState(72);
  const [created, setCreated] = useState<string | null>(null);
  const [list, setList] = useState<CommunityInvite[]>([]);
  const load = () => api.communityInvites().then(setList).catch(() => {});
  useEffect(() => {
    load();
  }, []);
  return (
    <Panel title="Invite people" icon={Link2} desc="Send the link to anyone you want to join. They paste it in Settings → Community.">
      <div className="flex flex-wrap items-center gap-2">
        <Select value={role} onChange={(e) => setRole(e.target.value as CommunityRole)}>
          {ROLES.filter(([r]) => RANK[r] <= RANK[myRole]).map(([r, l]) => <option key={r} value={r}>{l}</option>)}
        </Select>
        <Input value={uses} className="w-16" title="How many people can use this link" onChange={(e) => setUses(e.target.value.replace(/\D/g, ""))} />
        <span className="text-xs text-muted">uses, expires</span>
        <Select value={hours} onChange={(e) => setHours(Number(e.target.value))}>
          {EXPIRY.map(([h, l]) => <option key={h} value={h}>{l}</option>)}
        </Select>
        <Button
          variant="primary"
          icon={Plus}
          onClick={async () => {
            const r = await s.run(() => api.communityCreateInvite(role, Math.max(1, Number(uses) || 1), hours));
            if (r) {
              setCreated(r.link);
              copy(r.link, s.notify, "Invite link copied");
              load();
            }
          }}
        >
          Create link
        </Button>
      </div>
      {created && (
        <div className="mt-2 flex items-center gap-2">
          <code className="min-w-0 flex-1 truncate rounded bg-app px-2 py-1.5 font-mono text-xs">{created}</code>
          <IconButton icon={Copy} label="Copy invite link" size={13} className="h-7 w-7" onClick={() => copy(created, s.notify, "Invite link copied")} />
        </div>
      )}
      {list.length > 0 && (
        <div className="mt-3 space-y-1">
          <div className="text-[11px] font-medium uppercase tracking-wide text-subtle">Active invites</div>
          {list.map((i) => (
            <div key={i.id} className="flex items-center gap-2 text-xs text-muted">
              <span className="w-16 capitalize text-fg">{i.role}</span>
              <span className="flex-1">
                {i.usesLeft} use{i.usesLeft === 1 ? "" : "s"} left · {i.expiresAt ? `expires ${new Date(i.expiresAt).toLocaleString()}` : "never expires"}
              </span>
              <IconButton icon={Trash2} label="Revoke invite" size={13} className="h-6 w-6" onClick={async () => { await s.run(() => api.communityRevokeInvite(i.id)); load(); }} />
            </div>
          ))}
        </div>
      )}
    </Panel>
  );
}
