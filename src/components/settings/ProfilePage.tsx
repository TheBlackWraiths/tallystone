import { Camera, Check, Pencil, Plus, Sparkles, Trash2, User, Users } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type Member } from "../../lib/api";
import { useStore } from "../../lib/store";
import { cn, swatch, SWATCH_NAMES } from "../../lib/utils";
import { Avatar, Button, IconButton, Input, Select, Textarea } from "../ui";
import { Card, Page } from "./kit";
import { t as tr } from "../../lib/i18n";

/** Center-crop and shrink an image file to a small square data URL. */
async function toAvatar(file: File): Promise<string> {
  const url = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((res, rej) => {
      const i = new Image();
      i.onload = () => res(i);
      i.onerror = () => rej(new Error("That file isn't an image we can read"));
      i.src = url;
    });
    const size = 192;
    const c = document.createElement("canvas");
    c.width = size;
    c.height = size;
    const ctx = c.getContext("2d")!;
    const side = Math.min(img.width, img.height);
    ctx.drawImage(img, (img.width - side) / 2, (img.height - side) / 2, side, side, 0, 0, size, size);
    for (const q of [0.86, 0.7, 0.5]) {
      const out = c.toDataURL("image/webp", q);
      if (out.length < 280 * 1024) return out;
    }
    throw new Error("That image is too large");
  } finally {
    URL.revokeObjectURL(url);
  }
}

function ColorPicker({ value, onChange }: { value: string; onChange: (c: string) => void }) {
  return (
    <div className="flex flex-wrap gap-1.5">
      {SWATCH_NAMES.map((c) => (
        <button key={c} title={c} onClick={() => onChange(c)} className={cn("press flex h-7 w-7 items-center justify-center rounded-full border-2 transition-transform hover:scale-110", swatch(c), value === c ? "border-fg" : "border-transparent")}>
          {value === c && <Check size={12} className="anim-pop text-white" />}
        </button>
      ))}
    </div>
  );
}

function MyProfile() {
  const s = useStore();
  const me = s.members.find((m) => m.id === s.currentMemberId);
  const [name, setName] = useState(me?.name ?? "");
  const [bio, setBio] = useState(me?.bio ?? "");
  const [color, setColor] = useState(me?.color ?? "sky");
  const [avatar, setAvatar] = useState(me?.avatar ?? "");
  const [saved, setSaved] = useState(false);
  const [shake, setShake] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  useEffect(() => {
    setName(me?.name ?? "");
    setBio(me?.bio ?? "");
    setColor(me?.color ?? "sky");
    setAvatar(me?.avatar ?? "");
  }, [me?.id]);
  if (!me) return null;
  const dirty = name !== me.name || bio !== me.bio || color !== me.color || avatar !== me.avatar;
  const save = async () => {
    if (!name.trim()) {
      setShake(true);
      setTimeout(() => setShake(false), 450);
      return;
    }
    const ok = await s.run(() => api.saveProfile(name.trim(), color, avatar, bio).then(() => true));
    if (ok) {
      await s.refreshMembers();
      s.reloadBoard();
      setSaved(true);
      setTimeout(() => setSaved(false), 1800);
    }
  };
  const pick = async (f: File | undefined) => {
    if (!f) return;
    try {
      setAvatar(await toAvatar(f));
    } catch (e) {
      s.notify(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <Card padded>
      <div className="flex gap-6">
        <div className="flex flex-col items-center gap-2">
          <button
            onClick={() => file.current?.click()}
            className="lift group relative rounded-full"
            title="Change picture"
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => {
              e.preventDefault();
              pick(e.dataTransfer.files[0]);
            }}
          >
            <Avatar key={avatar} name={name || "?"} color={color} src={avatar || undefined} size={96} className="anim-pop ring-4" />
            <span className="absolute inset-0 flex items-center justify-center rounded-full bg-black/50 text-white opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
              <Camera size={20} />
            </span>
          </button>
          <input ref={file} type="file" accept="image/*" className="hidden" onChange={(e) => pick(e.target.files?.[0])} />
          {avatar ? (
            <button className="text-xs text-muted hover:text-fg" onClick={() => setAvatar("")}>Remove picture</button>
          ) : (
            <span className="text-[11px] text-subtle">Click or drop an image</span>
          )}
        </div>
        <div className="min-w-0 flex-1 space-y-3">
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-muted">Name</span>
            <Input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} className={cn(shake && "anim-shake border-rose-500/60")} placeholder="Your name" />
          </label>
          <label className="block">
            <span className="mb-1 flex justify-between text-xs font-medium text-muted">
              About you <span className="font-normal text-subtle">{bio.length}/160</span>
            </span>
            <Textarea value={bio} maxLength={160} rows={2} onChange={(e) => setBio(e.target.value)} placeholder="What you work on, your timezone, anything helpful" />
          </label>
          <div>
            <span className="mb-1.5 block text-xs font-medium text-muted">Color {avatar && <span className="font-normal text-subtle">(shown when there's no picture)</span>}</span>
            <ColorPicker value={color} onChange={setColor} />
          </div>
          <div className="flex items-center justify-end gap-2 pt-1">
            {dirty && <Button size="sm" variant="ghost" onClick={() => { setName(me.name); setBio(me.bio); setColor(me.color); setAvatar(me.avatar); }}>Discard</Button>}
            <Button variant="primary" className="press min-w-24" onClick={save} disabled={!dirty && !saved}>
              {saved ? <span className="anim-pop flex items-center gap-1"><Check size={14} /> Saved</span> : "Save profile"}
            </Button>
          </div>
        </div>
      </div>
    </Card>
  );
}

function CommunityIdentity() {
  const s = useStore();
  const c = s.community;
  const [name, setName] = useState(c?.userName ?? "");
  const [editing, setEditing] = useState(false);
  useEffect(() => setName(c?.userName ?? ""), [c?.userName]);
  if (!c?.connected || c.revoked) return null;
  const save = async () => {
    const ok = await s.run(() => api.communitySetName(name).then(() => true));
    if (ok) {
      setEditing(false);
      await s.refreshCommunity();
      s.notify("Community name updated");
    }
  };
  const warn = c.renamed
    ? `Someone in ${c.communityName} already uses your name, so you were given "${c.userName}". Pick a name you like below.`
    : c.nameTaken
      ? `"${c.nameTaken}" is already used in ${c.communityName}, so members still see you as "${c.userName}".`
      : null;
  return (
    <Card title={`In ${c.communityName ?? "your community"}`} description="Your picture, color and bio sync automatically. Names are unique within a community.">
      {warn && (
        <div className="anim-rise mt-2 flex gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-600 light:text-amber-700">
          <Sparkles size={14} className="mt-0.5 shrink-0" />
          {warn}
        </div>
      )}
      <div className="flex items-center gap-3 py-3.5">
        <span className="text-[13px] text-muted">Members see you as</span>
        {editing ? (
          <form className="flex flex-1 gap-2" onSubmit={(e) => { e.preventDefault(); save(); }}>
            <Input autoFocus value={name} maxLength={40} onChange={(e) => setName(e.target.value)} className="h-8 flex-1" />
            <Button size="sm" variant="primary" type="submit" disabled={!name.trim()}>{tr("Save")}</Button>
            <Button size="sm" variant="ghost" onClick={() => { setEditing(false); setName(c.userName ?? ""); }}>Cancel</Button>
          </form>
        ) : (
          <>
            <span className="text-[13px] font-semibold">{c.userName}</span>
            <Button size="sm" variant="ghost" icon={Pencil} onClick={() => setEditing(true)}>Change</Button>
          </>
        )}
      </div>
    </Card>
  );
}

function LocalProfiles() {
  const s = useStore();
  const [edit, setEdit] = useState<Member | "new" | null>(null);
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [color, setColor] = useState("sky");
  const others = s.members.filter((m) => !m.community || m.id === s.currentMemberId);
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
    <Card
      title="People on this computer"
      description="Local profiles for assigning cards when people share this computer. Community members appear automatically."
      actions={
        <Select value={s.currentMemberId ?? 0} onChange={(e) => switchTo(Number(e.target.value))} className="h-7 w-40 text-xs" title="Profile you're acting as">
          {others.map((m) => <option key={m.id} value={m.id}>Acting as {m.name}</option>)}
        </Select>
      }
    >
      <div className="stagger space-y-0.5 py-2">
        {others.map((m) => (
          <div key={m.id} className="group flex items-center gap-3 rounded-lg px-1.5 py-1.5 hover:bg-hover/50">
            <Avatar name={m.name} color={m.color} src={m.avatar || undefined} size={28} />
            <div className="min-w-0 flex-1">
              <div className="text-[13px]">{m.name}{m.id === s.currentMemberId && <span className="ml-1.5 text-xs text-subtle">(you)</span>}</div>
              {m.email && <div className="text-xs text-muted">{m.email}</div>}
            </div>
            {m.id !== s.currentMemberId && (
              <>
                <IconButton icon={Pencil} label={tr("Edit profile")} size={13} className="h-7 w-7 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" onClick={() => start(m)} />
                <IconButton
                  icon={Trash2}
                  label="Delete profile"
                  size={13}
                  className="h-7 w-7 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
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
              </>
            )}
          </div>
        ))}
      </div>
      {edit ? (
        <div className="anim-rise mb-4 space-y-2 rounded-xl border border-line-strong p-3">
          <div className="flex gap-2">
            <Input autoFocus value={name} placeholder="Name" onChange={(e) => setName(e.target.value)} />
            <Input value={email} placeholder="Email (optional)" onChange={(e) => setEmail(e.target.value)} />
          </div>
          <div className="flex items-center gap-2">
            <ColorPicker value={color} onChange={setColor} />
            <div className="flex-1" />
            <Button size="sm" variant="ghost" onClick={() => setEdit(null)}>Cancel</Button>
            <Button size="sm" variant="primary" onClick={save} disabled={!name.trim()}>{tr("Save")}</Button>
          </div>
        </div>
      ) : (
        <div className="pb-4">
          <Button size="sm" icon={Plus} onClick={() => start("new")}>Add person</Button>
        </div>
      )}
    </Card>
  );
}

export function ProfilePage() {
  return (
    <Page icon={User} title={tr("Profile")} description="How you appear on cards, comments and in communities you join.">
      <MyProfile />
      <CommunityIdentity />
      <LocalProfiles />
    </Page>
  );
}

export { Users as ProfilesIcon };
