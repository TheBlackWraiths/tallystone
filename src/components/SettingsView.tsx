import type { LucideIcon } from "lucide-react";
import { Bell, Database, FlaskConical, Globe, Keyboard, Palette, Plug, Search, SlidersHorizontal, Sparkles, Timer, User, Users } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import { useStore } from "../lib/store";
import { useUpdater } from "../lib/updater";
import { cn } from "../lib/utils";
import { CommunitySettings } from "./Community";
import { AppearancePage } from "./settings/AppearancePage";
import { BehaviorPage, DataPage, KeyboardPage, LanguagePage, NotificationsPage, ProductivityPage } from "./settings/GeneralPages";
import { Card, Page, Row } from "./settings/kit";
import { ProfilePage } from "./settings/ProfilePage";
import { UpdatesPage } from "./settings/UpdatesPage";
import { WebhooksPage } from "./settings/WebhooksPage";
import { Avatar, Button } from "./ui";
import { t as tr } from "../lib/i18n";

type PageId = "profile" | "appearance" | "language" | "behavior" | "notifications" | "productivity" | "keyboard" | "community" | "integrations" | "data" | "updates" | "dev";

interface PageDef {
  id: PageId;
  label: string;
  icon: LucideIcon;
  group: string;
  /** Extra words that find this page from the search box. */
  keywords: string;
  render: () => JSX.Element;
}

const PAGES: PageDef[] = [
  { id: "profile", label: tr("Profile"), icon: User, group: tr("You"), keywords: "name picture photo avatar pfp bio color people profiles person local community identity", render: () => <ProfilePage /> },
  { id: "appearance", label: tr("Appearance"), icon: Palette, group: tr("You"), keywords: "theme dark light custom colors accent density badges motion animation layout", render: () => <AppearancePage /> },
  { id: "language", label: tr("Language & region"), icon: Globe, group: tr("You"), keywords: "language spanish german english translate week monday sunday calendar region", render: () => <LanguagePage /> },
  { id: "notifications", label: tr("Notifications"), icon: Bell, group: tr("You"), keywords: "desktop reminders due mentions assigned alerts automation", render: () => <NotificationsPage /> },
  { id: "behavior", label: tr("Boards & cards"), icon: SlidersHorizontal, group: tr("Work"), keywords: "new card position top bottom confirm delete behavior", render: () => <BehaviorPage /> },
  { id: "productivity", label: tr("Focus & capture"), icon: Timer, group: tr("Work"), keywords: "pomodoro focus timer break quick capture add global shortcut tray productivity", render: () => <ProductivityPage /> },
  { id: "keyboard", label: tr("Keyboard"), icon: Keyboard, group: tr("Work"), keywords: "shortcuts hotkeys keys bindings", render: () => <KeyboardPage /> },
  { id: "community", label: tr("Community"), icon: Users, group: tr("Connect"), keywords: "share sync team friends invite host server join members roles workspace boards activity moderation ban approval calendar feed phone email webhook github discord", render: () => <CommunitySettings /> },
  { id: "integrations", label: tr("Integrations"), icon: Plug, group: tr("Connect"), keywords: "webhooks discord slack zapier api rest token automation digest", render: () => <WebhooksPage /> },
  { id: "data", label: tr("Data & backups"), icon: Database, group: tr("System"), keywords: "backup restore export import json folder", render: () => <DataPage /> },
  { id: "updates", label: tr("Help & about"), icon: Sparkles, group: tr("System"), keywords: "version update upgrade release about license tour help crash reports bug issues", render: () => <UpdatesPage /> },
];
if (import.meta.env.DEV) PAGES.push({ id: "dev", label: tr("Developer"), icon: FlaskConical, group: tr("System"), keywords: "demo mock data seed", render: () => <DevPage /> });

let requested: PageId | null = null;
/** Open Settings on a specific page (from anywhere in the app). */
export function openSettingsPage(id: PageId) {
  requested = id;
  useStore.getState().setView("settings");
  window.dispatchEvent(new CustomEvent("open-settings", { detail: id }));
}

let lastPage: PageId = "profile";

export function SettingsView() {
  const s = useStore();
  const updateReady = useUpdater((u) => u.phase === "available" || u.phase === "ready");
  const [page, setPage] = useState<PageId>(() => {
    const p = requested ?? lastPage;
    requested = null;
    return p;
  });
  const [q, setQ] = useState("");
  const me = s.members.find((m) => m.id === s.currentMemberId);
  useEffect(() => {
    lastPage = page;
  }, [page]);
  useEffect(() => {
    const h = (e: Event) => setPage((e as CustomEvent<PageId>).detail);
    window.addEventListener("open-settings", h);
    return () => window.removeEventListener("open-settings", h);
  }, []);
  const shown = useMemo(() => {
    const t = q.trim().toLowerCase();
    return t ? PAGES.filter((p) => `${p.label} ${p.keywords}`.toLowerCase().includes(t)) : PAGES;
  }, [q]);
  const groups = [...new Set(shown.map((p) => p.group))];
  const current = PAGES.find((p) => p.id === page) ?? PAGES[0];
  return (
    <div className="flex min-h-0 flex-1">
      <nav className="flex w-60 shrink-0 flex-col border-r border-line bg-panel/60">
        <button onClick={() => setPage("profile")} className="lift m-3 mb-2 flex items-center gap-3 rounded-xl border border-line bg-card px-3 py-2.5 text-left hover:border-line-strong">
          {me && <Avatar name={me.name} color={me.color} src={me.avatar || undefined} size={34} />}
          <div className="min-w-0">
            <div className="truncate text-[13px] font-semibold">{me?.name ?? "Profile"}</div>
            <div className="truncate text-[11px] text-muted">{s.community?.connected ? `In ${s.community.communityName}` : "Edit your profile"}</div>
          </div>
        </button>
        <div className="relative mx-3 mb-2">
          <Search size={13} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-subtle" />
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && shown[0] && setPage(shown[0].id)}
            placeholder="Search settings"
            className="h-8 w-full rounded-lg border border-line bg-app pl-8 pr-2 text-[12.5px] outline-none transition-colors focus:border-line-strong"
          />
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-3">
          {groups.map((g) => (
            <div key={g} className="mt-3 first:mt-1">
              <div className="mb-1 px-2.5 text-[10.5px] font-semibold uppercase tracking-wider text-subtle">{g}</div>
              {shown.filter((p) => p.group === g).map((p) => (
                <button
                  key={p.id}
                  onClick={() => setPage(p.id)}
                  className={cn(
                    "group relative flex h-8 w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] transition-colors",
                    page === p.id ? "bg-hover text-fg" : "text-muted hover:bg-hover/60 hover:text-fg",
                  )}
                >
                  {page === p.id && <span className="anim-pop absolute left-1 top-1/2 h-4 w-[3px] -translate-y-1/2 rounded-full bg-accent" />}
                  <p.icon size={15} strokeWidth={1.8} className="transition-transform group-hover:scale-110" />
                  <span className="flex-1">{p.label}</span>
                  {p.id === "updates" && updateReady && <span className="anim-pulse h-2 w-2 rounded-full bg-accent" />}
                  {p.id === "community" && s.community?.connected && <CommunityNavMark />}
                </button>
              ))}
            </div>
          ))}
          {!shown.length && <div className="px-2.5 py-6 text-center text-xs text-subtle">No settings match "{q}"</div>}
        </div>
      </nav>
      <div className="min-h-0 flex-1 overflow-y-auto [scrollbar-gutter:stable]">
        <div key={current.id}>{current.render()}</div>
      </div>
    </div>
  );
}

function DevPage() {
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
    <Page icon={FlaskConical} title={tr("Developer")} description="Only shown in development builds.">
      <Card>
        <Row title="Mock data" desc='Creates or replaces a "Demo" workspace with sample boards, people, due dates and checklists.'>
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
      </Card>
    </Page>
  );
}

/** Next to Community in the settings list: join requests waiting, or how syncing is going. */
function CommunityNavMark() {
  const c = useStore((s) => s.community);
  if (!c) return null;
  const requests = c.communities.reduce((n, x) => n + (x.pendingRequests ?? 0), 0);
  if (requests > 0) {
    return (
      <span key={requests} title={`${requests} join ${requests === 1 ? "request" : "requests"} waiting`} className="anim-pop flex h-4 min-w-4 items-center justify-center rounded-full bg-accent px-1 text-[10px] font-semibold text-accent-fg">
        {requests}
      </span>
    );
  }
  const tone = c.revoked ? "bg-rose-500" : c.pending ? "bg-sky-500 anim-pulse" : c.lastError ? "bg-amber-500" : "bg-emerald-500";
  return <span className={cn("h-1.5 w-1.5 rounded-full", tone)} title={c.pending ? "Waiting for approval" : undefined} />;
}
