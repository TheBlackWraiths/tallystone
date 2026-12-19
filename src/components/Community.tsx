import { openUrl } from "@tauri-apps/plugin-opener";
import { Ban, Check, Cloud, CloudOff, Copy, Download, Layers, Link2, Loader2, LogOut, MoreHorizontal, Plus, RefreshCw, Server, Share2, Trash2, UserMinus, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type CommunityActivity, type CommunityBan, type CommunityInvite, type CommunityMember, type CommunityRole, type RemoteBoard } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, errMsg, isExposed, timeAgo } from "../lib/utils";
import { Card, Dot, Empty, Item, Notice, Page, Row, Tabs } from "./settings/kit";
import { ServerExtras } from "./ServerExtras";
import { ServerPanel } from "./ServerPanel";
import { TeamsPanel } from "./TeamsPanel";
import { Avatar, Button, IconButton, Input, MenuItem, MenuSeparator, Popover, Select, Toggle } from "./ui";
import { t as tr, locale } from "../lib/i18n";

const ROLES: [CommunityRole, string][] = [["owner", "Owner"], ["admin", "Admin"], ["member", "Member"], ["viewer", "Viewer"]];
const RANK: Record<CommunityRole, number> = { owner: 3, admin: 2, member: 1, viewer: 0 };
const EXPIRY: [number, string][] = [[24, "1 day"], [72, "3 days"], [168, "7 days"], [0, "Never"]];
const RELEASES = "https://github.com/TheBlackWraiths/tallystone/releases/latest";

export type Tab = "boards" | "members" | "activity" | "extras" | "server";
let lastTab: Tab = "boards";
/** Open the Community page on a given tab next time (e.g. Members for join requests). */
export function communityTabRequest(t: Tab) {
  lastTab = t;
}

function copy(text: string, notify: (m: string) => void, what = "Copied") {
  navigator.clipboard.writeText(text).then(
    () => notify(tr(what)),
    () => notify(tr("Couldn't copy to the clipboard")),
  );
}

/** Opt-in: let devices on the local network reach in-app hosting (it listens on this computer only by default). */
function LanToggle() {
  const notify = useStore((s) => s.notify);
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    api.getSettings().then((r) => setOn(r.hostLan === "1" || r.hostLan === "true")).catch(() => setOn(false));
  }, []);
  if (on === null) return null;
  return (
    <label className="mt-2 flex items-center gap-2 text-[12.5px]">
      <Toggle
        checked={on}
        label={tr("Also allow devices on my local network")}
        onChange={(v) => {
          setOn(v);
          api.setSetting("hostLan", v ? "1" : "0").then(
            () => notify(tr("Saved. This takes effect the next time hosting starts.")),
            (e) => {
              setOn(!v);
              notify(errMsg(e));
            },
          );
        }}
      />
      <span>
        {tr("Also allow devices on my local network")}
        <span className="block text-[11px] text-subtle">{tr("Off: only peer-to-peer invite links work. Takes effect the next time hosting starts.")}</span>
      </span>
    </label>
  );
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
    <Page icon={Users} title={tr("Community")} description="Share workspaces and boards with friends or a team anywhere. Everything else stays private on this computer.">
      {c && <CommunityPicker />}
      {!c ? <div className="shimmer h-40 rounded-2xl" /> : c.connected ? <Connected /> : <NotConnected />}
    </Page>
  );
}

/** Switch between the communities you're in, or join another. */
function CommunityPicker() {
  const s = useStore();
  const c = s.community!;
  const joined = c.communities.filter((x) => x.connected || x.revoked);
  const adding = !joined.some((x) => x.id === c.active);
  // With a single community the status card says it all; "Join another" is in its menu.
  if (joined.length === 0 || (joined.length === 1 && !adding)) return null;
  const pick = async (id: number) => {
    const st = await s.run(() => api.communitySelect(id));
    if (st) useStore.setState({ community: st });
  };
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {joined.map((x) => (
        <button
          key={x.id}
          onClick={() => pick(x.id)}
          className={cn(
            "flex h-8 items-center gap-2 rounded-lg border px-3 text-[13px] transition-colors",
            x.id === c.active ? "border-accent bg-accent/10 font-medium" : "border-line text-muted hover:bg-hover/40 hover:text-fg",
          )}
        >
          {x.pending ? <Loader2 size={11} className="animate-spin text-sky-400" /> : <Dot tone={x.revoked ? "bad" : x.lastError ? "warn" : "ok"} />}
          {x.name}
          {!!x.pendingRequests && <span className="anim-pop rounded-full bg-accent px-1.5 text-[10px] font-semibold text-accent-fg">{x.pendingRequests}</span>}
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
          Join another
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
    if (isExposed(link)) {
      useStore.getState().set({
        confirm: {
          title: "This link isn't encrypted",
          message: "It starts with http://, so others on the way can read what you send, including your sign-in. Ask for an https:// or tallystone:// link if you can.",
          action: "Join anyway",
          onConfirm: doJoin,
        },
      });
      return;
    }
    await doJoin();
  };
  const doJoin = async () => {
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
      <Card title={tr("Join a community")} description="Paste the invite link someone sent you. It works from anywhere, no setup needed." padded>
        <div className="space-y-2">
          <Input value={link} placeholder="tallystone://… or https://…/join/…" onChange={(e) => setLink(e.target.value)} />
          <div className="flex gap-2">
            <Input value={name} placeholder="Your display name" className="flex-1" onChange={(e) => setName(e.target.value)} />
            <Button variant="primary" className="press" onClick={join} disabled={!link.trim() || !name.trim() || busy !== null}>
              {busy === "join" ? <><Loader2 size={14} className="animate-spin" /> Joining</> : "Join"}
            </Button>
          </div>
          <p className="text-[11.5px] text-subtle">If someone there already uses your name, you'll get a random one you can change in Profile.</p>
        </div>
      </Card>
      <Card title={tr("Start a community")} description="Host it from this app. Friends anywhere join with your invite link; connections are encrypted and need no port forwarding." padded>
        <div className="flex gap-2">
          <Input value={hostName} placeholder="Community name" className="flex-1" onChange={(e) => setHostName(e.target.value)} />
          <Input value={port} className="w-24" title="Port" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} />
          <Button variant="primary" className="press" onClick={host} disabled={busy !== null || !hostName.trim()}>
            {busy === "host" ? <><Loader2 size={14} className="animate-spin" /> Starting</> : "Start hosting"}
          </Button>
        </div>
        <p className="mt-2 text-[11.5px] text-subtle">Others can only sync while this app is open.</p>
        <LanToggle />
      </Card>
      <Card>
        <Row
          icon={Server}
          title="Want it always on?"
          desc="Run the free community server on any PC or VPS. On Windows, double-click it to install: it runs in the tray, starts with Windows, and copies invite links for you."
        >
          <Button size="sm" icon={Download} onClick={() => openUrl(RELEASES).catch(() => {})}>Get the server</Button>
        </Row>
      </Card>
    </>
  );
}

function Connected() {
  const s = useStore();
  const c = s.community!;
  const role = c.role ?? "member";
  const isAdmin = RANK[role] >= 2;
  const isOwner = role === "owner";
  const [tab, setTabState] = useState<Tab>(lastTab === "server" && RANK[role] < 2 ? "boards" : lastTab);
  const setTab = (t: Tab) => {
    lastTab = t;
    setTabState(t);
  };
  const [pending, setPending] = useState<CommunityMember[]>([]);
  useEffect(() => {
    if (!isAdmin || c.revoked) return;
    const load = () => api.communityPending().then(setPending).catch(() => {});
    load();
    // Newer servers send join requests with every sync (instant); this catches older ones.
    const t = window.setInterval(load, 15_000);
    return () => window.clearInterval(t);
  }, [isAdmin, c.revoked, c.active, c.pendingRequests]);

  return (
    <>
      <StatusCard />
      {c.host.running && <HostPanel />}
      {!c.revoked && !c.pending && (
        <>
          <Tabs<Tab>
            value={tab}
            onChange={setTab}
            tabs={[
              { id: "boards", label: "Boards" },
              { id: "members", label: "Members", badge: pending.length },
              { id: "activity", label: "Activity" },
              { id: "extras", label: "Extras" },
              ...(RANK[role] >= 2 ? [{ id: "server" as Tab, label: isOwner ? "Server" : "Teams & boards" }] : []),
            ]}
          />
          <div key={tab} className="stagger space-y-5">
            {tab === "boards" && <BoardsTab />}
            {tab === "members" && <MembersTab pending={pending} reloadPending={() => api.communityPending().then(setPending).catch(() => {})} />}
            {tab === "activity" && (
              <>
                <ActivityFeed />
                {isAdmin && <ModLog />}
              </>
            )}
            {tab === "extras" && <ServerExtras isAdmin={isAdmin} />}
            {tab === "server" && RANK[role] >= 2 && (
              <>
                <TeamsPanel />
                {isOwner && <ServerPanel />}
              </>
            )}
          </div>
        </>
      )}
    </>
  );
}

/** Name, connection health and the leave/disconnect actions. */
function StatusCard() {
  const s = useStore();
  const c = s.community!;
  const role = c.role ?? "member";
  const [renaming, setRenaming] = useState<string | null>(null);
  const [syncing, setSyncing] = useState(false);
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
    <Card padded>
      <div className="flex items-center gap-3">
        <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-line-strong bg-app">
          {c.revoked ? <CloudOff size={17} className="text-rose-400" /> : <Cloud size={17} />}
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
              <Button size="sm" variant="ghost" onClick={() => setRenaming(null)}>Cancel</Button>
            </form>
          ) : (
            <div className="truncate text-[15px] font-semibold">{c.communityName ?? "Community"}</div>
          )}
          <div className="truncate text-xs text-muted">
            You're {c.userName || "you"} · <span className="capitalize">{role}</span> · {c.peer ? "peer-to-peer" : c.url}
          </div>
        </div>
        <div className="flex items-center gap-1.5 text-xs">
          {c.revoked ? (
            <span className="text-rose-400">Access revoked</span>
          ) : c.pending ? (
            <span className="flex items-center gap-1.5 text-sky-400"><Loader2 size={12} className="animate-spin" /> Waiting for approval</span>
          ) : c.lastError ? (
            <span className="flex items-center gap-1.5 text-amber-500" title={c.lastError}><Dot tone="warn" /> Sync issue</span>
          ) : (
            <span className="flex items-center gap-1.5 text-muted"><Dot tone={c.lastSync ? "ok" : "idle"} pulse={!c.lastSync} /> {c.lastSync ? `Synced ${timeAgo(c.lastSync)}` : "Connecting…"}</span>
          )}
        </div>
        <IconButton
          icon={RefreshCw}
          label={tr("Sync now")}
          size={14}
          className="h-8 w-8"
          spinning={syncing}
          disabled={syncing}
          onClick={() => {
            setSyncing(true);
            api.communitySyncNow().then(() => setTimeout(() => (s.refreshCommunity(), setSyncing(false)), 800), () => setSyncing(false));
          }}
        />
        <Popover align="right" width="w-56" trigger={({ toggle }) => <IconButton icon={MoreHorizontal} label="Community options" size={15} className="h-8 w-8" onClick={toggle} />}>
          {(close) => (
            <>
              <MenuItem
                icon={Plus}
                onClick={async () => {
                  close();
                  const st = await s.run(() => api.communityAdd());
                  if (st) useStore.setState({ community: st });
                }}
              >
                Join another community
              </MenuItem>
              <MenuSeparator />
              {role === "owner" && !c.revoked && (
                <MenuItem
                  onClick={() => {
                    close();
                    setRenaming(c.communityName ?? "");
                  }}
                >
                  Rename community
                </MenuItem>
              )}
              <MenuItem
                icon={CloudOff}
                onClick={() => {
                  close();
                  disconnect(false);
                }}
              >
                {c.host.running ? "Stop hosting and disconnect" : "Disconnect this computer"}
              </MenuItem>
              {!c.revoked && role !== "owner" && (
                <>
                  <MenuSeparator />
                  <MenuItem
                    icon={LogOut}
                    danger
                    onClick={() => {
                      close();
                      disconnect(true);
                    }}
                  >
                    Leave community
                  </MenuItem>
                </>
              )}
            </>
          )}
        </Popover>
      </div>
      {!c.peer && !!c.url && isExposed(c.url) && (
        <div className="mt-4">
          <Notice tone="warn">The connection to this community isn't encrypted (http://), so others on the way can read it. Ask the owner to set up HTTPS.</Notice>
        </div>
      )}
      {(c.pending || c.lastError || c.revoked) && (
        <div className="mt-4">
          {c.revoked ? (
            <Notice tone="bad" icon={CloudOff}>The server no longer accepts this computer. You may have been removed. Disconnect, then join again with a new invite.</Notice>
          ) : c.pending ? (
            <Notice icon={Loader2}>Waiting for an admin to approve your request. Shared boards appear as soon as you're let in.</Notice>
          ) : (
            <Notice tone="warn">{c.lastError}</Notice>
          )}
        </div>
      )}
    </Card>
  );
}

function BoardsTab() {
  const s = useStore();
  const c = s.community!;
  const canShare = c.role !== "viewer";
  const mine = c.communities.find((x) => x.id === c.active);
  const sharedWs = mine?.sharedWorkspaceIds ?? [];
  // Workspaces you could share: your own, not shared anywhere yet.
  const allShared = c.communities.flatMap((x) => x.sharedWorkspaceIds);
  const shareableWs = s.workspaces.filter((w) => w.community == null && !allShared.includes(w.id));
  const shareableBoards = s.boards.filter((b) => !b.archived && !c.linkedBoardIds.includes(b.id));
  const [pickWs, setPickWs] = useState(0);
  const [pickBoard, setPickBoard] = useState(0);
  return (
    <>
      {canShare && (
        <Card title="Share with the community" description="A shared workspace sends every board in it, including ones you add later. You can also share a single board.">
          <Row icon={Layers} title="Share a workspace" desc={shareableWs.length ? "Members see it as its own workspace." : "All your workspaces are shared already."}>
            <Select value={pickWs} className="h-8 w-44" disabled={!shareableWs.length} onChange={(e) => setPickWs(Number(e.target.value))}>
              <option value={0}>Choose…</option>
              {shareableWs.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
            </Select>
            <Button
              size="sm"
              icon={Share2}
              disabled={!pickWs}
              onClick={async () => {
                const ok = await s.run(() => api.communityShareWorkspace(pickWs).then(() => true));
                if (ok) {
                  setPickWs(0);
                  await s.refreshCommunity();
                  s.notify("Workspace shared");
                }
              }}
            >
              Share
            </Button>
          </Row>
          <Row icon={Share2} title="Share one board" desc="Members see it under its workspace's name; the workspace's other boards stay private.">
            <Select value={pickBoard} className="h-8 w-44" disabled={!shareableBoards.length} onChange={(e) => setPickBoard(Number(e.target.value))}>
              <option value={0}>Choose…</option>
              {shareableBoards.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
            </Select>
            <Button
              size="sm"
              icon={Share2}
              disabled={!pickBoard}
              onClick={async () => {
                const ok = await s.run(() => api.communityShareBoard(pickBoard).then(() => true));
                if (ok) {
                  setPickBoard(0);
                  await s.refreshCommunity();
                  s.notify("Board shared");
                }
              }}
            >
              Share
            </Button>
          </Row>
          {sharedWs.map((id) => {
            const w = s.workspaces.find((x) => x.id === id);
            if (!w) return null;
            const count = s.boards.filter((b) => b.workspaceId === id && !b.archived).length;
            return (
              <Item
                key={id}
                lead={<Layers size={16} className="shrink-0 text-muted" />}
                title={w.name}
                meta={`Whole workspace shared · ${count} board${count === 1 ? "" : "s"}`}
              >
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() =>
                    s.ask({
                      title: "Stop sharing workspace",
                      message: `This computer stops syncing its boards with ${c.communityName ?? "the community"}, and boards you add later stay private. Members keep the copies they already have.`,
                      action: "Stop sharing",
                      onConfirm: async () => {
                        await s.run(() => api.communityUnshareWorkspace(id, true));
                        await s.refreshCommunity();
                      },
                    })
                  }
                >
                  Stop sharing
                </Button>
              </Item>
            );
          })}
        </Card>
      )}
      <ServerBoards />
    </>
  );
}

/** Every board on the server: add ones you don't have yet. */
function ServerBoards() {
  const s = useStore();
  const c = s.community!;
  const [remote, setRemote] = useState<RemoteBoard[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [ws, setWs] = useState<number>(s.workspaceId ?? s.workspaces[0]?.id ?? 0);
  const load = () => api.communityRemoteBoards().then((r) => { setRemote(r); setError(null); }).catch((e) => setError(errMsg(e)));
  useEffect(() => {
    load();
  }, [c.linkedBoardIds.join(","), c.active]);
  const missing = remote?.some((b) => !b.localBoardId);
  return (
    <Card
      title="On this server"
      description="New shared boards are added automatically. Boards you stopped syncing can be added back here."
      actions={
        missing && s.workspaces.length > 1 ? (
          <Select value={ws} className="h-7 text-xs" title="Workspace to add boards to" onChange={(e) => setWs(Number(e.target.value))}>
            {s.workspaces.map((w) => <option key={w.id} value={w.id}>Add to {w.name}</option>)}
          </Select>
        ) : undefined
      }
    >
      {error && <Notice tone="bad">{error}</Notice>}
      {remote === null && !error && <div className="shimmer my-3 h-12 rounded-lg" />}
      {remote?.length === 0 && <Empty>No boards are shared yet.</Empty>}
      {remote?.map((b) => (
        <Item key={b.uid} lead={<Cloud size={16} className="shrink-0 text-muted" />} title={b.name} meta={`${b.cards} card${b.cards === 1 ? "" : "s"}`}>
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
        </Item>
      ))}
    </Card>
  );
}

function MembersTab({ pending, reloadPending }: { pending: CommunityMember[]; reloadPending: () => void }) {
  const s = useStore();
  const c = s.community!;
  const role = c.role ?? "member";
  const isAdmin = RANK[role] >= 2;
  const [members, setMembers] = useState<CommunityMember[] | null>(null);
  const [bansKey, setBansKey] = useState(0);
  const [saving, setSaving] = useState<string | null>(null);
  const loadMembers = () => api.communityMembers().then(setMembers).catch(() => setMembers((m) => m ?? []));
  // Reload when someone is let in or the community syncs (joins, role changes elsewhere).
  useEffect(() => {
    loadMembers();
  }, [c.active, pending.length, c.lastSync]);
  return (
    <>
      {isAdmin && <JoinRequests pending={pending} reload={reloadPending} />}
      {isAdmin && <Invites myRole={role} />}
      <Card title={members ? `Members (${members.length})` : "Members"}>
        {members === null && <div className="shimmer my-3 h-12 rounded-lg" />}
        {members?.map((m) => {
          const canManage = isAdmin && m.uid !== c.userUid && RANK[m.role] <= RANK[role];
          return (
            <Item
              key={m.uid}
              lead={<Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={28} />}
              title={<>{m.name} {m.uid === c.userUid && <span className="text-subtle">(you)</span>}</>}
              meta={<>{m.lastSeen ? `Active ${timeAgo(m.lastSeen)}` : "Never active"}{m.bio && ` · ${m.bio}`}</>}
            >
              {canManage ? (
                <>
                  {saving === m.uid && <Loader2 size={13} className="animate-spin text-muted" />}
                  <Select
                    value={m.role}
                    className="h-7 text-xs"
                    disabled={saving === m.uid}
                    onChange={async (e) => {
                      const role = e.target.value as CommunityRole;
                      setSaving(m.uid);
                      // Show the new role right away; the reload confirms it.
                      setMembers((list) => list?.map((x) => (x.uid === m.uid ? { ...x, role } : x)) ?? list);
                      const ok = await s.run(() => api.communitySetRole(m.uid, role).then(() => true));
                      if (ok) s.notify(`${m.name} is now ${ROLES.find(([r]) => r === role)?.[1].toLowerCase() ?? role}`);
                      await loadMembers();
                      setSaving(null);
                    }}
                  >
                    {ROLES.filter(([r]) => RANK[r] <= RANK[role]).map(([r, l]) => <option key={r} value={r}>{l}</option>)}
                  </Select>
                  <Popover align="right" width="w-52" trigger={({ toggle }) => <IconButton icon={MoreHorizontal} label="Member options" size={14} className="h-7 w-7" onClick={toggle} />}>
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
                              message: "They're removed now and can't rejoin from this computer, even with a new invite. The invite link they joined with stops working for everyone. You can lift the ban later. Their past changes stay.",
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
            </Item>
          );
        })}
      </Card>
      {isAdmin && <Bans key={bansKey} />}
    </>
  );
}

function JoinRequests({ pending, reload }: { pending: CommunityMember[]; reload: () => void }) {
  const s = useStore();
  // undefined while loading; null when the server doesn't support approvals.
  const [require, setRequire] = useState<boolean | null | undefined>(undefined);
  const [busy, setBusy] = useState<string | null>(null);
  const [toggling, setToggling] = useState(false);
  useEffect(() => {
    api.communitySettings().then((r) => setRequire(r.requireApproval)).catch(() => setRequire(null));
  }, []);
  if (require === undefined) return <div className="shimmer h-20 rounded-2xl" />;
  if (require === null) return null;
  const review = async (m: CommunityMember, approve: boolean) => {
    setBusy(`${m.uid}:${approve}`);
    const ok = await s.run(() => api.communityReviewJoin(m.uid, approve).then(() => true));
    setBusy(null);
    if (ok) {
      s.notify(approve ? `${m.name} can now join` : `Request from ${m.name} declined`);
      reload();
    }
  };
  return (
    <Card title={tr("Join requests")}>
      <Row title="Require approval for new members" desc="Everyone who uses an invite waits until an admin lets them in.">
        {toggling && <Loader2 size={14} className="animate-spin text-muted" />}
        <Toggle
          checked={require}
          disabled={toggling}
          onChange={async (v) => {
            setToggling(true);
            const r = await s.run(() => api.communitySetApproval(v));
            setToggling(false);
            if (r) setRequire(r.requireApproval);
          }}
        />
      </Row>
      {pending.map((m) => (
        <Item
          key={m.uid}
          tone="accent"
          lead={<Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={28} />}
          title={<span className="font-medium">{m.name}</span>}
          meta={`Wants to join as ${m.role} · ${timeAgo(m.createdAt)}`}
        >
          <Button size="sm" variant="primary" icon={Check} loading={busy === `${m.uid}:true`} disabled={!!busy} onClick={() => review(m, true)}>Approve</Button>
          <Button size="sm" variant="ghost" loading={busy === `${m.uid}:false`} disabled={!!busy} onClick={() => review(m, false)}>Decline</Button>
        </Item>
      ))}
    </Card>
  );
}

function Invites({ myRole }: { myRole: CommunityRole }) {
  const s = useStore();
  const [role, setRole] = useState<CommunityRole>("member");
  const [uses, setUses] = useState("5");
  const [hours, setHours] = useState(72);
  const [created, setCreated] = useState<string | null>(null);
  const [list, setList] = useState<CommunityInvite[] | null>(null);
  const [creating, setCreating] = useState(false);
  const [revoking, setRevoking] = useState<number | null>(null);
  const load = () => api.communityInvites().then(setList).catch(() => setList((l) => l ?? []));
  useEffect(() => {
    load();
  }, []);
  return (
    <Card title={tr("Invite people")} description="Make a link and send it to anyone you want to join. They paste it in Settings → Community.">
      <Row title="New invite link" stack>
        <div className="flex flex-wrap items-center gap-2">
          <Select value={role} className="h-8" onChange={(e) => setRole(e.target.value as CommunityRole)}>
            {ROLES.filter(([r]) => RANK[r] <= RANK[myRole]).map(([r, l]) => <option key={r} value={r}>{l}</option>)}
          </Select>
          <Input value={uses} className="h-8 w-16" title="How many people can use this link" onChange={(e) => setUses(e.target.value.replace(/\D/g, ""))} />
          <span className="text-xs text-muted">uses, expires in</span>
          <Select value={hours} className="h-8" onChange={(e) => setHours(Number(e.target.value))}>
            {EXPIRY.map(([h, l]) => <option key={h} value={h}>{l}</option>)}
          </Select>
          <Button
            size="sm"
            variant="primary"
            icon={Link2}
            loading={creating}
            onClick={async () => {
              setCreating(true);
              const r = await s.run(() => api.communityCreateInvite(role, Math.max(1, Number(uses) || 1), hours));
              setCreating(false);
              if (r) {
                setCreated(r.link);
                copy(r.link, s.notify, "Invite link copied");
                load();
              }
            }}
          >
            Create and copy
          </Button>
        </div>
        {created && (
          <div className="flex items-center gap-2">
            <code className="min-w-0 flex-1 truncate rounded-lg bg-app px-2.5 py-1.5 font-mono text-xs">{created}</code>
            <IconButton icon={Copy} label={tr("Copy invite link")} size={13} className="h-7 w-7" onClick={() => copy(created, s.notify, "Invite link copied")} />
          </div>
        )}
      </Row>
      {list === null && <div className="shimmer my-2 h-11 rounded-lg" />}
      {list?.map((i) => (
        <Item
          key={i.id}
          lead={<Link2 size={15} className="shrink-0 text-muted" />}
          title={<span className="capitalize">{i.role} invite</span>}
          meta={`${i.usesLeft} use${i.usesLeft === 1 ? "" : "s"} left · ${i.expiresAt ? `expires ${new Date(i.expiresAt).toLocaleString(locale())}` : "never expires"}`}
        >
          <IconButton
            icon={revoking === i.id ? Loader2 : Trash2}
            spinning={revoking === i.id}
            disabled={revoking === i.id}
            label="Revoke invite"
            size={13}
            className="h-7 w-7"
            onClick={async () => {
              setRevoking(i.id);
              await s.run(() => api.communityRevokeInvite(i.id));
              await load();
              setRevoking(null);
            }}
          />
        </Item>
      ))}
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
    <Card title={`Banned (${bans.length})`} description="These people can't rejoin, even with a new invite.">
      {bans.map((b) => (
        <Item
          key={b.id}
          lead={<span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-rose-500/10 text-rose-400"><Ban size={13} /></span>}
          title={b.name}
          meta={<>Banned {timeAgo(b.createdAt)}{b.bannedBy && ` by ${b.bannedBy}`}{!b.enforced && " · their app was too old to block, so they could rejoin"}</>}
        >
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
        </Item>
      ))}
    </Card>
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
  return (
    <Card title={tr("Activity")} description="What's happening on shared boards, and who's online right now.">
      {here.length > 0 && (
        <div className="flex flex-wrap gap-2 border-b border-line py-3">
          {here.map((p) => (
            <span key={p.uid} className="inline-flex items-center gap-1.5 rounded-full border border-line px-2 py-0.5 text-xs">
              <Dot tone="ok" />
              {p.name}
              {p.boardId && <span className="text-subtle">· {s.boards.find((b) => b.id === p.boardId)?.name ?? "a board"}</span>}
            </span>
          ))}
        </div>
      )}
      <div className="max-h-96 overflow-y-auto py-2">
        {!online && items === null && <Empty>The activity feed needs a newer community server.</Empty>}
        {online && items === null && <div className="shimmer h-16 rounded-lg" />}
        {items?.length === 0 && <Empty>No shared activity yet.</Empty>}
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

function ModLog() {
  const [log, setLog] = useState<Awaited<ReturnType<typeof api.communityModlog>> | null>(null);
  useEffect(() => {
    api.communityModlog().then(setLog).catch(() => setLog([]));
  }, []);
  return (
    <Card title={tr("Moderation log")} description="Every role change, removal, ban, invite and access change, with who did it. Only admins see this.">
      <div className="max-h-80 overflow-y-auto py-2">
        {log === null && <div className="shimmer h-12 rounded-lg" />}
        {log?.length === 0 && <Empty>Nothing logged yet.</Empty>}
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
    <Card
      title="Hosting on this computer"
      description="Runs while this app is open and starts again with it. Keep this computer on so others can sync."
      actions={<Button size="sm" variant="ghost" onClick={() => setAdvanced(!advanced)}>{advanced ? "Hide addresses" : "Addresses"}</Button>}
    >
      <div className="py-3">
        <div className="mb-2"><LanToggle /></div>
        {h.publicId ? (
          reach === null ? (
            <Notice icon={Loader2}>Checking that friends can reach you…</Notice>
          ) : reach ? (
            <Notice><span className="font-medium">Reachable from anywhere.</span> <span className="text-muted">Invite links work over the internet, end-to-end encrypted.</span></Notice>
          ) : (
            <Notice tone="warn"><span className="font-medium">Only your local network for now.</span> <span className="text-muted">The relay network couldn't be reached. Check your internet connection.</span></Notice>
          )
        ) : (
          <Notice tone="warn">Public hosting didn't start. People on your network can still join.</Notice>
        )}
      </div>
      {advanced && (
        <>
          <Row title="Network address" desc="For people on the same network.">
            <code className="max-w-[260px] truncate rounded bg-app px-2 py-1 font-mono text-xs">{h.lanUrl ?? `port ${h.port}`}</code>
          </Row>
          <Row title="Public address" desc="Only if you also put the server behind your own domain. Leave empty to use peer-to-peer invite links.">
            <Input value={pub} placeholder="https://boards.example.com" className="h-8 w-56" onChange={(e) => setPub(e.target.value)} />
            <Button
              size="sm"
              onClick={async () => {
                const ok = await s.run(() => api.communitySetPublicUrl(pub).then(() => true));
                if (ok) {
                  s.notify(pub.trim() ? "Invite links will use the public address" : "Invite links will use peer-to-peer links");
                  s.refreshCommunity();
                }
              }}
            >
              {tr("Save")}
            </Button>
          </Row>
        </>
      )}
    </Card>
  );
}
