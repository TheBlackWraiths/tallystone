import { Ban, Check, Cloud, CloudOff, Copy, Globe, Link2, Loader2, LogOut, MoreHorizontal, Plus, RefreshCw, Server, Trash2, UserMinus, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type CommunityActivity, type CommunityBan, type CommunityInvite, type CommunityMember, type CommunityRole, type RemoteBoard } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, errMsg, timeAgo } from "../lib/utils";
import { Card, Dot, Page } from "./settings/kit";
import { ServerExtras } from "./ServerExtras";
import { Avatar, Button, IconButton, Input, MenuItem, MenuSeparator, Popover, Select, Toggle } from "./ui";
import { t as tr } from "../lib/i18n";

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
    <Page icon={Users} title={tr("Community")} description="Share boards with friends or a team anywhere in the world. Other boards stay private on this computer.">
      {c && <CommunityPicker />}
      {!c ? (
        <div className="shimmer h-40 rounded-2xl" />
      ) : c.connected ? (
        <Card><Connected /></Card>
      ) : (
        <NotConnected />
      )}
    </Page>
  );
}

/** Switch between the communities you're in, or join another. */
function CommunityPicker() {
  const s = useStore();
  const c = s.community!;
  const joined = c.communities.filter((x) => x.connected || x.revoked);
  const adding = !joined.some((x) => x.id === c.active);
  if (joined.length === 0) return null;
  const pick = async (id: number) => {
    const st = await s.run(() => api.communitySelect(id));
    if (st) useStore.setState({ community: st });
  };
  return (
    <div className="mb-4 flex flex-wrap items-center gap-1.5">
      {joined.map((x) => (
        <button
          key={x.id}
          onClick={() => pick(x.id)}
          className={cn(
            "flex h-8 items-center gap-2 rounded-lg border px-3 text-[13px] transition-colors",
            x.id === c.active ? "border-accent bg-accent/10 font-medium" : "border-line text-muted hover:bg-hover/40 hover:text-fg",
          )}
        >
          <span className={cn("h-1.5 w-1.5 rounded-full", x.revoked ? "bg-red-500" : x.lastError ? "bg-amber-500" : "bg-emerald-500")} />
          {x.name}
        </button>
      ))}
      {adding ? (
        <Button size="sm" variant="ghost" onClick={() => pick(joined[0].id)}>Cancel</Button>
      ) : (
        <Button
          size="sm"
          variant="ghost"
          icon={Plus}
          onClick={async () => {
            const st = await s.run(() => api.communityAdd());
            if (st) useStore.setState({ community: st });
          }}
        >
          Join another community
        </Button>
      )}
    </div>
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
      <Card title={tr("Join a community")} description="Paste the invite link someone sent you. It works from anywhere, no setup needed.">
        <div className="space-y-2 pb-4 pt-2">
          <Input value={link} placeholder="tallystone://… or https://…/join/…" onChange={(e) => setLink(e.target.value)} />
          <div className="flex gap-2">
            <Input value={name} placeholder="Your display name" className="flex-1" onChange={(e) => setName(e.target.value)} />
            <Button variant="primary" className="press" onClick={join} disabled={!link.trim() || !name.trim() || busy !== null}>
              {busy === "join" ? <><Loader2 size={14} className="animate-spin" /> Joining</> : "Join"}
            </Button>
          </div>
          <p className="text-[11px] text-subtle">If someone already uses your name there, you'll get a random one you can change in Profile.</p>
        </div>
      </Card>
      <Card
        title={tr("Start a community")}
        description="Host it right here. Friends anywhere can join with your invite link: connections are encrypted and go directly between computers, with no port forwarding or accounts."
      >
        <div className="flex gap-2 pb-4 pt-2">
          <Input value={hostName} placeholder="Community name" className="flex-1" onChange={(e) => setHostName(e.target.value)} />
          <Input value={port} className="w-24" title="Port" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} />
          <Button variant="primary" className="press" onClick={host} disabled={busy !== null || !hostName.trim()}>
            {busy === "host" ? <><Loader2 size={14} className="animate-spin" /> Starting</> : "Start hosting"}
          </Button>
        </div>
        <div className="flex items-start gap-2 border-t border-line py-3 text-[11.5px] text-muted">
          <Globe size={13} className="mt-0.5 shrink-0" />
          Keep this app open while others sync. Prefer an always-on server? Run the standalone community server on any machine (see the README).
        </div>
      </Card>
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
  const [bansKey, setBansKey] = useState(0);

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
              <Button size="sm" type="submit" disabled={!renaming.trim()}>{tr("Save")}</Button>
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
            {c.peer ? "Peer-to-peer" : c.url} · you're {c.userName || "you"} ({role})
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
        <IconButton icon={RefreshCw} label={tr("Sync now")} size={14} className="h-8 w-8" onClick={() => api.communitySyncNow().then(() => setTimeout(() => s.refreshCommunity(), 800))} />
      </div>
      {c.pending && !c.revoked ? (
        <div className="anim-drop my-2 flex items-center gap-2 rounded-lg border border-accent/40 bg-accent/10 px-3 py-2.5 text-[13px]">
          <Loader2 size={14} className="animate-spin text-accent" />
          Waiting for an admin to approve your request. Shared boards appear as soon as you're let in.
        </div>
      ) : (
        c.lastError && !c.revoked && <div className="border-b border-line py-2.5 text-xs text-amber-500">{c.lastError}</div>
      )}
      {c.revoked && (
        <div className="border-b border-line py-3 text-xs text-muted">
          The server no longer accepts this computer's access. You may have been removed. Disconnect, then join again with a new invite.
        </div>
      )}

      {c.host.running && <HostPanel />}
      {!c.revoked && <SharedBoards />}
      {!c.revoked && isAdmin && <JoinRequests />}
      {!c.revoked && isAdmin && <Invites myRole={role} />}
      {!c.revoked && (
        <Panel title={`Members (${members.length})`} icon={Users}>
          <div className="space-y-1">
            {members.map((m) => {
              const canManage = isAdmin && m.uid !== c.userUid && RANK[m.role] <= RANK[role];
              return (
                <div key={m.uid} className="flex items-center gap-2.5 rounded-md px-1 py-1">
                  <Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={26} />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[13px]">
                      {m.name} {m.uid === c.userUid && <span className="text-subtle">(you)</span>}
                    </div>
                    <div className="truncate text-[11px] text-subtle">{m.lastSeen ? `Active ${timeAgo(m.lastSeen)}` : "Never active"}{m.bio && ` · ${m.bio}`}</div>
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
                      <Popover
                        align="right"
                        width="w-52"
                        trigger={({ toggle }) => <IconButton icon={MoreHorizontal} label="Member options" size={14} className="h-7 w-7" onClick={toggle} />}
                      >
                        {(close) => (
                          <>
                            <MenuItem
                              icon={UserMinus}
                              onClick={() => {
                                close();
                                s.ask({
                                  title: `Remove ${m.name}?`,
                                  message: "They lose access to every shared board. They can rejoin if someone sends them a new invite. Their past changes stay.",
                                  action: "Remove",
                                  onConfirm: async () => {
                                    await s.run(() => api.communityRemoveMember(m.uid));
                                    loadMembers();
                                  },
                                });
                              }}
                            >
                              Remove
                            </MenuItem>
                            <MenuSeparator />
                            <MenuItem
                              icon={Ban}
                              danger
                              onClick={() => {
                                close();
                                s.ask({
                                  title: `Ban ${m.name}?`,
                                  message: "They're removed now and can't rejoin from this computer, even with a new invite. You can lift the ban later under Banned. Their past changes stay.",
                                  action: "Ban",
                                  onConfirm: async () => {
                                    await s.run(() => api.communityBanMember(m.uid));
                                    loadMembers();
                                    setBansKey((k) => k + 1);
                                  },
                                });
                              }}
                            >
                              Ban from community
                            </MenuItem>
                          </>
                        )}
                      </Popover>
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
      {!c.revoked && <ActivityFeed />}
      {!c.revoked && <ServerExtras isAdmin={isAdmin} />}
      {!c.revoked && isAdmin && <Bans key={bansKey} />}
      {!c.revoked && isAdmin && <ModLog />}
      <div className="flex justify-end gap-2 py-4">
        {!c.revoked && role !== "owner" && <Button size="sm" variant="ghost" icon={LogOut} onClick={() => disconnect(true)}>Leave community</Button>}
        <Button size="sm" icon={CloudOff} onClick={() => disconnect(false)}>{c.host.running ? "Stop hosting and disconnect" : "Disconnect"}</Button>
      </div>
    </>
  );
}

const VERB: Record<string, string> = { board: "updated board", list: "updated list", card: "updated", comment: "commented", attachment: "attached" };

function ActivityFeed() {
  const s = useStore();
  const [items, setItems] = useState<CommunityActivity[] | null>(null);
  const [online, setOnline] = useState(true);
  const load = () => api.communityActivity().then((a) => { setItems(a); setOnline(true); }).catch(() => setOnline(false));
  useEffect(() => {
    load();
    const t = window.setInterval(load, 20_000);
    return () => window.clearInterval(t);
  }, []);
  const here = s.presence;
  if (!online && items === null) return null;
  return (
    <Card title={tr("Activity")} description="What's happening on shared boards, and who's online right now.">
      {here.length > 0 && (
        <div className="mb-3 flex flex-wrap gap-2">
          {here.map((p) => (
            <span key={p.uid} className="inline-flex items-center gap-1.5 rounded-full border border-line px-2 py-0.5 text-xs">
              <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
              {p.name}
              {p.boardId && <span className="text-subtle">· {s.boards.find((b) => b.id === p.boardId)?.name ?? "a board"}</span>}
            </span>
          ))}
        </div>
      )}
      <div className="max-h-80 space-y-0.5 overflow-y-auto pb-3">
        {items === null && <div className="shimmer h-16 rounded-lg" />}
        {items?.length === 0 && <p className="py-4 text-center text-[13px] text-muted">No shared activity yet.</p>}
        {items?.map((a, i) => (
          <div key={i} className="flex items-baseline gap-2 rounded-md px-2 py-1.5 text-[13px] hover:bg-hover/40">
            <span className="font-medium">{a.by ?? "Someone"}</span>
            <span className="min-w-0 flex-1 truncate text-muted">
              {a.deleted ? "removed" : a.kind === "card" && a.completed ? "completed" : VERB[a.kind] ?? "changed"}{" "}
              {a.title && <span className="text-fg">{a.kind === "comment" ? `“${a.title}”` : a.title}</span>}
              {a.kind !== "board" && <span className="text-subtle"> · {a.board}</span>}
            </span>
            <span className="shrink-0 text-[11px] text-subtle">{timeAgo(a.at)}</span>
          </div>
        ))}
      </div>
    </Card>
  );
}

function JoinRequests() {
  const s = useStore();
  const [require, setRequire] = useState<boolean | null>(null);
  const [pending, setPending] = useState<CommunityMember[]>([]);
  const load = () => {
    api.communitySettings().then((r) => setRequire(r.requireApproval)).catch(() => setRequire(null));
    api.communityPending().then(setPending).catch(() => {});
  };
  useEffect(() => {
    load();
    const t = window.setInterval(load, 15_000);
    return () => window.clearInterval(t);
  }, []);
  if (require === null) return null;
  const review = async (m: CommunityMember, approve: boolean) => {
    const ok = await s.run(() => api.communityReviewJoin(m.uid, approve).then(() => true));
    if (ok) {
      s.notify(approve ? `${m.name} can now join` : `Request from ${m.name} declined`);
      load();
    }
  };
  return (
    <Card title={tr("Join requests")} description="Ask an admin to approve everyone who uses an invite before they can see shared boards.">
      <label className="flex items-center gap-3 pb-3">
        <Toggle checked={require} onChange={async (v) => { const r = await s.run(() => api.communitySetApproval(v)); if (r) setRequire(r.requireApproval); }} />
        <span className="text-[13px]">Require approval for new members</span>
      </label>
      {pending.length > 0 && (
        <div className="stagger space-y-1.5 pb-3">
          {pending.map((m) => (
            <div key={m.uid} className="flex items-center gap-3 rounded-lg border border-accent/40 bg-accent/5 px-3 py-2">
              <Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={26} />
              <div className="min-w-0 flex-1">
                <div className="truncate text-[13px] font-medium">{m.name}</div>
                <div className="text-xs text-muted">wants to join as {m.role} · {timeAgo(m.createdAt)}</div>
              </div>
              <Button size="sm" variant="primary" icon={Check} onClick={() => review(m, true)}>Approve</Button>
              <Button size="sm" variant="ghost" onClick={() => review(m, false)}>Decline</Button>
            </div>
          ))}
        </div>
      )}
    </Card>
  );
}

function ModLog() {
  const [log, setLog] = useState<Awaited<ReturnType<typeof api.communityModlog>> | null>(null);
  useEffect(() => {
    api.communityModlog().then(setLog).catch(() => setLog([]));
  }, []);
  return (
    <Card title={tr("Moderation log")} description="Every role change, removal, ban, invite and access change, with who did it.">
      <div className="max-h-72 space-y-0.5 overflow-y-auto pb-3">
        {log === null && <div className="shimmer h-12 rounded-lg" />}
        {log?.length === 0 && <p className="py-3 text-center text-[13px] text-muted">Nothing logged yet.</p>}
        {log?.map((e) => (
          <div key={e.id} className="flex items-baseline gap-2 rounded-md px-2 py-1.5 text-[13px] hover:bg-hover/40">
            <span className="font-medium">{e.actor}</span>
            <span className="min-w-0 flex-1 truncate text-muted">
              {e.action} {e.target && <span className="text-fg">{e.target}</span>} {e.details && <span className="text-subtle">({e.details})</span>}
            </span>
            <span className="shrink-0 text-[11px] text-subtle">{timeAgo(e.at)}</span>
          </div>
        ))}
      </div>
    </Card>
  );
}

function Bans() {
  const s = useStore();
  const [bans, setBans] = useState<CommunityBan[] | null>(null);
  const load = () => api.communityBans().then(setBans).catch(() => setBans([]));
  useEffect(() => {
    load();
  }, []);
  if (!bans?.length) return null;
  return (
    <Panel title={`Banned (${bans.length})`} icon={Ban} desc="These people can't rejoin, even with a new invite.">
      <div className="space-y-1">
        {bans.map((b) => (
          <div key={b.id} className="anim-rise flex items-center gap-2.5 rounded-md px-1 py-1">
            <span className="flex h-6 w-6 items-center justify-center rounded-full bg-rose-500/10 text-rose-400"><Ban size={12} /></span>
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13px]">{b.name}</div>
              <div className="text-[11px] text-subtle">
                Banned {timeAgo(b.createdAt)}{b.bannedBy && ` by ${b.bannedBy}`}
                {!b.enforced && " · their app was too old to block, so they could rejoin"}
              </div>
            </div>
            <Button
              size="sm"
              variant="ghost"
              onClick={() =>
                s.ask({
                  title: `Unban ${b.name}?`,
                  message: "They'll be able to join again if someone sends them an invite.",
                  action: "Unban",
                  onConfirm: async () => {
                    await s.run(() => api.communityUnban(b.id));
                    load();
                  },
                })
              }
            >
              Unban
            </Button>
          </div>
        ))}
      </div>
    </Panel>
  );
}

function HostPanel() {
  const s = useStore();
  const h = s.community!.host;
  const [pub, setPub] = useState(h.publicUrl ?? "");
  const [reach, setReach] = useState<boolean | null>(null);
  const [advanced, setAdvanced] = useState(!!h.publicUrl);
  useEffect(() => {
    if (!h.publicId) return;
    let live = true;
    api.communityHostReachable().then((r) => live && setReach(r)).catch(() => live && setReach(false));
    return () => {
      live = false;
    };
  }, [h.publicId]);
  return (
    <Panel
      title="Hosting on this computer"
      icon={Server}
      desc="Runs while this app is open and starts again with it. Keep this computer on so others can sync."
    >
      <div className="mb-3 flex items-center gap-2.5 rounded-lg border border-line bg-app px-3 py-2.5 text-xs">
        {h.publicId ? (
          reach === null ? (
            <><Loader2 size={13} className="animate-spin text-muted" /> Checking that friends can reach you…</>
          ) : reach ? (
            <><Dot tone="ok" pulse /> <span><span className="font-medium">Reachable from anywhere.</span> <span className="text-muted">Invite links work over the internet, end-to-end encrypted.</span></span></>
          ) : (
            <><Dot tone="warn" /> <span><span className="font-medium">Only your local network for now.</span> <span className="text-muted">The relay network couldn't be reached. Check your internet connection.</span></span></>
          )
        ) : (
          <><Dot tone="warn" /> <span className="text-muted">Public hosting didn't start. People on your network can still join.</span></>
        )}
      </div>
      <button className="mb-2 text-xs text-muted hover:text-fg" onClick={() => setAdvanced(!advanced)}>{advanced ? "Hide" : "Show"} advanced addresses</button>
      {advanced && <div className="anim-drop space-y-2 text-xs">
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
        <div className="text-subtle">Only needed if you also put the server behind your own domain. Leave empty to use peer-to-peer invite links.</div>
      </div>}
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
    <Panel title={tr("Invite people")} icon={Link2} desc="Send the link to anyone you want to join. They paste it in Settings → Community.">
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
          <IconButton icon={Copy} label={tr("Copy invite link")} size={13} className="h-7 w-7" onClick={() => copy(created, s.notify, "Invite link copied")} />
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
