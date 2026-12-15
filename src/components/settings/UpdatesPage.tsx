import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowDownToLine, Bug, Check, Compass, ExternalLink, Loader2, MessageCircleQuestion, RefreshCw, RotateCw, Sparkles } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { useStore } from "../../lib/store";
import { startTour } from "../Tour";
import { useUpdater } from "../../lib/updater";
import { timeAgo } from "../../lib/utils";
import { Button, Toggle } from "../ui";
import { BoolSetting, Card, Dot, Page, Row } from "./kit";
import { t as tr } from "../../lib/i18n";

const REPO = "https://github.com/TheBlackWraiths/tallystone";

function HelpCard() {
  const s = useStore();
  const [crash, setCrash] = useState<boolean | null>(null);
  useEffect(() => {
    api.getCrashReports().then(setCrash).catch(() => setCrash(false));
  }, []);
  return (
    <Card title="Help">
      <Row icon={Compass} title="Take the tour" desc="A one-minute walk through the sidebar, boards, views and search.">
        <Button size="sm" onClick={startTour}>{tr("Take the tour")}</Button>
      </Row>
      <Row icon={MessageCircleQuestion} title="Questions and bug reports" desc="Ask, report a bug or suggest an idea on the project's issue tracker.">
        <Button size="sm" variant="ghost" icon={ExternalLink} onClick={() => openUrl(`${REPO}/issues`)}>Open issues</Button>
      </Row>
      <Row icon={Bug} title={tr("Crash reports")} desc="If Tallystone crashes, send the details to your first community's admins the next time it starts. Nothing is sent anywhere else.">
        {crash !== null && <Toggle checked={crash} onChange={async (v) => { await s.run(() => api.setCrashReports(v)); setCrash(v); }} />}
      </Row>
    </Card>
  );
}

export function UpdatesPage() {
  const u = useUpdater();
  useEffect(() => {
    if (u.phase === "idle") u.check(true);
  }, []);
  return (
    <Page icon={Sparkles} title={tr("Help & about")} description="Updates, a quick tour of the app, and ways to report problems.">
      <Card padded>
        <div className="flex items-center gap-4">
          <img src="/icon.png" alt="" className="anim-pop h-14 w-14 rounded-2xl" onError={(e) => (e.currentTarget.style.display = "none")} />
          <div className="min-w-0 flex-1">
            <div className="text-lg font-semibold tracking-tight">Tallystone</div>
            <div className="text-xs text-muted">Version {u.version || "…"} · GPL-3.0 · local-first boards</div>
          </div>
          <Button size="sm" variant="ghost" icon={ExternalLink} onClick={() => openUrl(REPO)}>Source</Button>
        </div>
        <div key={u.phase} className="anim-rise mt-5 rounded-xl border border-line bg-app p-4">
          {u.phase === "checking" && (
            <div className="flex items-center gap-2.5 text-[13px]"><Loader2 size={15} className="animate-spin" /> Checking for updates…</div>
          )}
          {(u.phase === "current" || u.phase === "idle") && (
            <div className="flex items-center gap-2.5 text-[13px]">
              <span className="anim-pop flex h-6 w-6 items-center justify-center rounded-full bg-emerald-500/15 text-emerald-500"><Check size={14} /></span>
              <span className="flex-1">You're on the latest version.</span>
              <Button size="sm" icon={RefreshCw} onClick={() => u.check(true)}>Check again</Button>
            </div>
          )}
          {u.phase === "error" && (
            <div className="flex items-center gap-2.5 text-[13px]">
              <Dot tone="warn" />
              <span className="flex-1 text-muted">{u.error}</span>
              <Button size="sm" icon={RefreshCw} onClick={() => u.check(true)}>Try again</Button>
            </div>
          )}
          {u.phase === "available" && (
            <div>
              <div className="flex items-center gap-2.5">
                <span className="flex-1 text-[13px] font-semibold">Version {u.latest} is ready to install</span>
                <Button variant="primary" icon={ArrowDownToLine} className="press" onClick={u.install}>{tr("Update now")}</Button>
              </div>
              {u.notes && <div className="mt-3 max-h-60 overflow-y-auto whitespace-pre-wrap border-t border-line pt-3 text-xs leading-5 text-muted">{u.notes}</div>}
            </div>
          )}
          {u.phase === "downloading" && (
            <div>
              <div className="mb-2 flex justify-between text-[13px]"><span>Downloading {u.latest}…</span><span className="text-muted">{Math.round(u.progress * 100)}%</span></div>
              <div className="h-2 overflow-hidden rounded-full bg-hover">
                <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${Math.max(3, u.progress * 100)}%` }} />
              </div>
            </div>
          )}
          {u.phase === "ready" && (
            <div className="flex items-center gap-2.5 text-[13px]">
              <span className="anim-pop flex h-6 w-6 items-center justify-center rounded-full bg-emerald-500/15 text-emerald-500"><Check size={14} /></span>
              <span className="flex-1">Installed. Restart to start using {u.latest}.</span>
              <Button variant="primary" icon={RotateCw} className="press" onClick={u.restart}>{tr("Restart")}</Button>
            </div>
          )}
        </div>
        {u.lastChecked && <div className="mt-2 text-right text-[11px] text-subtle">Last checked {timeAgo(u.lastChecked)}</div>}
      </Card>
      <Card>
        <Row title="Check for updates automatically" desc="Look for new versions at startup and every few hours. You're always asked before anything installs.">
          <BoolSetting k="autoUpdate" />
        </Row>
      </Card>
      <HelpCard />
      <p className="px-1 text-[11px] leading-5 text-subtle">
        Updates are signed. Tallystone only installs files signed by the project's release key, so a tampered download is rejected.
      </p>
    </Page>
  );
}
