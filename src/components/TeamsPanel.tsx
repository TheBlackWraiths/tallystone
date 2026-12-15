import { LayoutGrid, Pencil, Plus, Trash2, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type AccessRole, type CommunityMember, type CommunityTeam } from "../lib/api";
import { useStore } from "../lib/store";
import { cn, errMsg, swatch, SWATCH_NAMES } from "../lib/utils";
import { Card, Empty, Item } from "./settings/kit";
import { Avatar, Button, IconButton, Input, Modal } from "./ui";

const getTeams = () => api.communityExtra<{ teams: CommunityTeam[] }>("GET", "/api/v1/teams").then((r) => r.teams);

/** Teams for the active community, or null on servers that don't have them. */
export function useTeams() {
  const active = useStore((s) => s.community?.active);
  const [teams, setTeams] = useState<CommunityTeam[] | null>(null);
  const [supported, setSupported] = useState(true);
  const reload = () =>
    getTeams()
      .then((t) => {
        setTeams(t);
        setSupported(true);
      })
      .catch(() => {
        setTeams([]);
        setSupported(false);
      });
  useEffect(() => {
    reload();
  }, [active]);
  return { teams, setTeams, supported, reload };
}

export function TeamDot({ color, className }: { color: string; className?: string }) {
  return <span className={cn("inline-block h-2.5 w-2.5 shrink-0 rounded-full", swatch(color), className)} />;
}

/** Owners and admins: teams and boards that belong to the server. */
export function TeamsPanel() {
  const { teams, setTeams, supported, reload } = useTeams();
  const [people, setPeople] = useState<CommunityMember[]>([]);
  useEffect(() => {
    api.communityMembers().then(setPeople).catch(() => {});
  }, []);
  if (!supported)
    return (
      <Card title="Teams and server boards">
        <Empty>This server is too old for teams. Update it to version 0.2.2 or newer.</Empty>
      </Card>
    );
  return (
    <>
      <NewServerBoard teams={teams ?? []} />
      <TeamsCard teams={teams} people={people} onChange={setTeams} reload={reload} />
    </>
  );
}

function NewServerBoard({ teams }: { teams: CommunityTeam[] }) {
  const s = useStore();
  const [name, setName] = useState("");
  const [access, setAccess] = useState<"everyone" | "restricted">("everyone");
  const [roles, setRoles] = useState<Record<string, AccessRole | "none">>({});
  const [busy, setBusy] = useState(false);
  const chosen = Object.entries(roles).filter(([, r]) => r !== "none").map(([uid, role]) => ({ uid, role }));
  const create = async () => {
    setBusy(true);
    const id = await s.run(() => api.communityCreateBoard(name.trim(), access, access === "restricted" ? chosen : []));
    setBusy(false);
    if (id) {
      setName("");
      setRoles({});
      setAccess("everyone");
      await s.refreshNav();
      await s.refreshCommunity();
      s.notify(access === "everyone" ? "Board created. Everyone in the community can see it." : `Board created for ${chosen.length} ${chosen.length === 1 ? "team" : "teams"}.`);
      await s.openBoard(id);
    }
  };
  return (
    <Card title="New board on the server" description="A board that belongs to the community rather than to someone's workspace. It shows up in the community's workspace for everyone who can see it.">
      <div className="space-y-3 py-3">
        <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="Board name, e.g. Dev roadmap" onKeyDown={(e) => e.key === "Enter" && name.trim() && create()} />
        <div className="grid grid-cols-2 gap-2">
          {(["everyone", "restricted"] as const).map((a) => (
            <button
              key={a}
              type="button"
              onClick={() => setAccess(a)}
              className={cn("rounded-lg border p-3 text-left transition-colors", access === a ? "border-accent bg-accent/10" : "border-line hover:bg-hover/40")}
            >
              <div className="text-[13px] font-medium">{a === "everyone" ? "Everyone in the community" : "Only certain teams"}</div>
              <div className="mt-0.5 text-xs text-muted">{a === "everyone" ? "Members edit, viewers read." : "Nobody else sees it. Owners and admins always can."}</div>
            </button>
          ))}
        </div>
        {access === "restricted" &&
          (teams.length === 0 ? (
            <p className="anim-drop text-xs text-muted">Create a team below first, then pick it here.</p>
          ) : (
            <div className="anim-drop space-y-1">
              {teams.map((t) => (
                <TeamRoleRow key={t.uid} team={t} value={roles[t.uid] ?? "none"} onChange={(r) => setRoles((x) => ({ ...x, [t.uid]: r }))} />
              ))}
            </div>
          ))}
        <div className="flex justify-end">
          <Button variant="primary" icon={LayoutGrid} loading={busy} disabled={!name.trim() || (access === "restricted" && chosen.length === 0)} onClick={create}>
            Create board
          </Button>
        </div>
      </div>
    </Card>
  );
}

export function TeamRoleRow({ team, value, onChange, disabled }: { team: CommunityTeam; value: AccessRole | "none"; onChange: (r: AccessRole | "none") => void; disabled?: boolean }) {
  return (
    <div className="flex items-center gap-3 rounded-md px-2 py-1.5 hover:bg-hover/40">
      <TeamDot color={team.color} />
      <span className="min-w-0 flex-1 truncate text-[13px]">{team.name}</span>
      <span className="text-xs text-subtle">{team.members.length} {team.members.length === 1 ? "person" : "people"}</span>
      <select
        disabled={disabled}
        value={value}
        aria-label={`${team.name} access`}
        onChange={(e) => onChange(e.target.value as AccessRole | "none")}
        className="h-7 rounded-md border border-line-strong bg-card px-1.5 text-xs"
      >
        <option value="none">No access</option>
        <option value="viewer">Can view</option>
        <option value="editor">Can edit</option>
      </select>
    </div>
  );
}

function TeamsCard({ teams, people, onChange, reload }: { teams: CommunityTeam[] | null; people: CommunityMember[]; onChange: (t: CommunityTeam[]) => void; reload: () => void }) {
  const s = useStore();
  const [editing, setEditing] = useState<CommunityTeam | "new" | null>(null);
  const byUid = Object.fromEntries(people.map((p) => [p.uid, p]));
  return (
    <Card
      title="Teams"
      description="Group people, then limit boards to teams from a board's Share menu. Changing a team changes who sees its boards right away."
      actions={<Button size="sm" icon={Plus} onClick={() => setEditing("new")}>New team</Button>}
    >
      {teams === null && <div className="shimmer my-3 h-12 rounded-lg" />}
      {teams?.length === 0 && <Empty>No teams yet. Make one for each group, like Dev or Staff.</Empty>}
      {teams?.map((t) => (
        <Item
          key={t.uid}
          lead={<TeamDot color={t.color} className="h-3 w-3" />}
          title={t.name}
          meta={`${t.members.length} ${t.members.length === 1 ? "person" : "people"} · ${t.boards} ${t.boards === 1 ? "board" : "boards"}`}
        >
          <div className="mr-1 flex -space-x-1.5">
            {t.members.slice(0, 5).map((uid) => byUid[uid] && <Avatar key={uid} name={byUid[uid].name} color={byUid[uid].color} src={byUid[uid].avatar || undefined} size={20} title={byUid[uid].name} />)}
          </div>
          <IconButton icon={Pencil} label="Edit team" size={14} className="h-7 w-7" onClick={() => setEditing(t)} />
          <IconButton
            icon={Trash2}
            label="Delete team"
            size={14}
            className="h-7 w-7"
            onClick={() =>
              s.ask({
                title: `Delete ${t.name}?`,
                message: t.boards ? `Its people lose access to ${t.boards === 1 ? "the board" : `the ${t.boards} boards`} given to this team, unless they have access some other way.` : "Nobody loses access to anything.",
                action: "Delete",
                onConfirm: async () => {
                  const r = await s.run(() => api.communityExtra<{ teams: CommunityTeam[] }>("DELETE", `/api/v1/teams/${t.uid}`));
                  if (r) onChange(r.teams);
                },
              })
            }
          />
        </Item>
      ))}
      {editing && <TeamModal team={editing === "new" ? null : editing} people={people} onClose={() => setEditing(null)} onSaved={(t) => { onChange(t); setEditing(null); }} reload={reload} />}
    </Card>
  );
}

function TeamModal({ team, people, onClose, onSaved }: { team: CommunityTeam | null; people: CommunityMember[]; onClose: () => void; onSaved: (t: CommunityTeam[]) => void; reload: () => void }) {
  const s = useStore();
  const [name, setName] = useState(team?.name ?? "");
  const [color, setColor] = useState(team?.color ?? "sky");
  const [members, setMembers] = useState<Set<string>>(new Set(team?.members ?? []));
  const [q, setQ] = useState("");
  const [saving, setSaving] = useState(false);
  const shown = people.filter((p) => p.name.toLowerCase().includes(q.trim().toLowerCase()));
  const save = async () => {
    const body = { name: name.trim(), color, members: [...members] };
    setSaving(true);
    try {
      const r = team
        ? await api.communityExtra<{ teams: CommunityTeam[] }>("PATCH", `/api/v1/teams/${team.uid}`, body)
        : await api.communityExtra<{ teams: CommunityTeam[] }>("POST", "/api/v1/teams", body);
      s.notify(team ? "Team saved" : `Team ${body.name} created`);
      onSaved(r.teams);
    } catch (e) {
      s.notify(errMsg(e));
    }
    setSaving(false);
  };
  return (
    <Modal
      open
      onClose={onClose}
      title={team ? `Edit ${team.name}` : "New team"}
      width="max-w-md"
      footer={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" loading={saving} disabled={!name.trim()} onClick={save}>{team ? "Save" : "Create team"}</Button></>}
    >
      <div className="space-y-4 p-5">
        <div className="flex items-center gap-2">
          <Input autoFocus value={name} maxLength={40} onChange={(e) => setName(e.target.value)} placeholder="Team name, e.g. Dev team" className="flex-1" />
        </div>
        <div className="flex flex-wrap gap-1.5">
          {SWATCH_NAMES.map((c) => (
            <button
              key={c}
              type="button"
              aria-label={c}
              onClick={() => setColor(c)}
              className={cn("press h-6 w-6 rounded-full", swatch(c), color === c && "ring-2 ring-fg ring-offset-2 ring-offset-panel")}
            />
          ))}
        </div>
        <div>
          <div className="mb-1.5 flex items-center gap-2">
            <Users size={14} className="text-muted" />
            <span className="flex-1 text-[13px] font-medium">People · {members.size}</span>
            {people.length > 6 && <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Find someone" className="h-7 w-40" />}
          </div>
          <div className="max-h-64 space-y-0.5 overflow-y-auto rounded-lg border border-line p-1">
            {shown.map((p) => (
              <label key={p.uid} className="flex cursor-pointer items-center gap-3 rounded-md px-2 py-1.5 hover:bg-hover/50">
                <input
                  type="checkbox"
                  checked={members.has(p.uid)}
                  onChange={(e) => setMembers((m) => { const n = new Set(m); if (e.target.checked) n.add(p.uid); else n.delete(p.uid); return n; })}
                />
                <Avatar name={p.name} color={p.color} src={p.avatar || undefined} size={22} />
                <span className="min-w-0 flex-1 truncate text-[13px]">{p.name}</span>
                <span className="text-xs capitalize text-subtle">{p.role}</span>
              </label>
            ))}
            {shown.length === 0 && <p className="px-2 py-4 text-center text-xs text-muted">Nobody matches.</p>}
          </div>
        </div>
      </div>
    </Modal>
  );
}
