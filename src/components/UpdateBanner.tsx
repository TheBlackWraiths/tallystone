import { AlertTriangle, ArrowDownToLine, Check, Loader2, RotateCw, Sparkles, X } from "lucide-react";
import { useUpdater } from "../lib/updater";
import { cn } from "../lib/utils";
import { openSettingsPage } from "./SettingsView";
import { Button, IconButton } from "./ui";
import { t as tr } from "../lib/i18n";

const mb = (bytes: number) => `${(bytes / 1_048_576).toFixed(1)} MB`;

/** The update's progress bar: fills while downloading, sweeps while installing. */
export function UpdateProgress({ big }: { big?: boolean }) {
  const u = useUpdater();
  const installing = u.phase === "installing";
  const pct = Math.round(u.progress * 100);
  return (
    <div>
      <div
        className={cn("update-track relative overflow-hidden rounded-full", big ? "h-2.5" : "h-1.5")}
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={installing ? undefined : pct}
        aria-label={installing ? "Installing" : "Downloading"}
      >
        {installing ? (
          <div className="update-sweep absolute inset-y-0 w-1/3 rounded-full" />
        ) : (
          <div className="update-fill h-full rounded-full transition-[width] duration-300 ease-out" style={{ width: `${Math.max(3, pct)}%` }} />
        )}
      </div>
      <div className={cn("mt-2 flex justify-between tabular-nums text-muted", big ? "text-xs" : "text-[11px]")}>
        <span>
          {installing
            ? "Installing…"
            : u.total
              ? `${mb(u.received)} of ${mb(u.total)}`
              : u.received
                ? `${mb(u.received)} downloaded`
                : "Starting the download…"}
        </span>
        {!installing && <span className="font-medium text-fg">{pct}%</span>}
      </div>
    </div>
  );
}

const STEPS = ["Download", "Install", "Reopen"];

/** Full-window screen while an update installs (found when the app opened, or "Update now"). */
export function UpdateOverlay() {
  const u = useUpdater();
  if (!u.overlay || (u.phase !== "downloading" && u.phase !== "installing" && u.phase !== "available")) return null;
  const step = u.phase === "installing" ? 1 : 0;
  const notes = u.notes
    .split("\n")
    .map((l) => l.replace(/^\s*[-*]\s*/, "").trim())
    .filter((l) => l && !/^\*\*install|already have tallystone|also attached/i.test(l))
    .slice(0, 4);
  return (
    <div className="anim-fade fixed inset-0 z-[90] flex items-center justify-center bg-app/80 p-6 backdrop-blur-md" role="dialog" aria-modal="true" aria-label="Updating Tallystone">
      <div className="anim-scale w-full max-w-[440px] overflow-hidden rounded-3xl border border-line-strong bg-panel shadow-2xl shadow-black/50">
        <div className="update-glow relative px-8 pb-6 pt-9 text-center">
          <div className={cn("update-icon relative mx-auto mb-5 flex h-16 w-16 items-center justify-center rounded-2xl bg-card", u.phase === "downloading" && "update-icon-busy")}>
            <img src="/icon.png" alt="" className="h-11 w-11" onError={(e) => (e.currentTarget.style.display = "none")} />
          </div>
          <h2 className="text-lg font-semibold tracking-tight">{u.phase === "installing" ? "Installing the update" : "Updating Tallystone"}</h2>
          <p className="mt-1 text-[13px] text-muted">
            {u.version && <span className="tabular-nums">{u.version} → </span>}
            <span className="font-medium tabular-nums text-fg">{u.latest}</span>
          </p>
        </div>
        <div className="space-y-5 px-8 pb-7">
          <UpdateProgress big />
          <ol className="flex items-center justify-between gap-2">
            {STEPS.map((label, i) => {
              const done = i < step;
              const now = i === step;
              return (
                <li key={label} className="flex flex-1 items-center gap-2">
                  <span
                    className={cn(
                      "flex h-5 w-5 shrink-0 items-center justify-center rounded-full border text-[10px] transition-colors",
                      done ? "border-transparent bg-accent text-accent-fg" : now ? "border-accent text-accent" : "border-line-strong text-subtle",
                    )}
                  >
                    {done ? <Check size={11} strokeWidth={3} /> : now ? <Loader2 size={11} className="animate-spin" /> : i + 1}
                  </span>
                  <span className={cn("text-xs", now ? "font-medium text-fg" : done ? "text-muted" : "text-subtle")}>{label}</span>
                  {i < STEPS.length - 1 && <span className={cn("h-px flex-1", done ? "bg-accent/60" : "bg-line")} />}
                </li>
              );
            })}
          </ol>
          {notes.length > 0 && (
            <div className="rounded-xl border border-line bg-app/60 px-4 py-3">
              <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wide text-subtle">
                <Sparkles size={12} /> What's new
              </div>
              <ul className="space-y-1 text-[12.5px] leading-5 text-muted">
                {notes.map((n) => (
                  <li key={n} className="flex gap-2">
                    <span className="mt-2 h-1 w-1 shrink-0 rounded-full bg-accent" />
                    <span className="min-w-0">{n}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}
          <div className="flex items-center justify-between gap-3">
            <p className="text-[11.5px] leading-5 text-subtle">
              {u.phase === "installing" ? "Tallystone closes for a few seconds and opens again by itself." : "Your boards stay exactly as they are."}
            </p>
            {u.phase !== "installing" && (
              <Button size="sm" variant="ghost" onClick={u.later}>
                Not now
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

/** Corner card: offers an update found while the app runs, or a restart for one downloaded in the background. */
export function UpdateBanner() {
  const u = useUpdater();
  const failed = u.phase === "error" && !!u.latest && u.dismissed !== u.latest;
  const show = !u.overlay && ((u.phase === "available" && u.dismissed !== u.latest) || u.phase === "downloading" || u.phase === "ready" || failed);
  if (!show) return null;
  return (
    <div className="anim-slide fixed bottom-5 right-5 z-[55] w-80 overflow-hidden rounded-2xl border border-line-strong bg-panel shadow-2xl shadow-black/40">
      <div className="flex items-start gap-3 p-4">
        <div className={cn("anim-pop flex h-9 w-9 shrink-0 items-center justify-center rounded-xl", failed ? "bg-amber-500/15 text-amber-500" : "bg-accent/15 text-accent")}>
          {failed ? <AlertTriangle size={17} /> : u.phase === "ready" ? <Check size={17} /> : <Sparkles size={17} />}
        </div>
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold">
            {failed ? "Update didn't install" : u.phase === "ready" ? `Tallystone ${u.latest} is ready` : `Tallystone ${u.latest} is available`}
          </div>
          <div className="mt-0.5 text-xs text-muted">
            {failed
              ? u.error
              : u.phase === "ready"
                ? "Restart to finish. It takes a few seconds and your boards stay as they are."
                : u.phase === "downloading"
                  ? "Downloading in the background."
                  : `You have ${u.version}. Updates install in place, no reinstall needed.`}
          </div>
        </div>
        {(u.phase === "available" || failed) && <IconButton icon={X} label={tr("Later")} size={13} className="-mr-1 -mt-1 h-7 w-7" onClick={u.dismiss} />}
      </div>
      {u.phase === "downloading" && (
        <div className="px-4 pb-4">
          <UpdateProgress />
        </div>
      )}
      {u.phase !== "downloading" && (
        <div className="flex justify-end gap-2 border-t border-line bg-app/40 px-4 py-2.5">
          {u.phase === "available" && (
            <>
              <Button size="sm" variant="ghost" onClick={() => openSettingsPage("updates")}>
                What's new
              </Button>
              <Button size="sm" variant="primary" icon={ArrowDownToLine} className="press" onClick={u.install}>{tr("Update now")}</Button>
            </>
          )}
          {failed && <Button size="sm" variant="primary" icon={RotateCw} className="press" onClick={u.install}>Try again</Button>}
          {u.phase === "ready" && <Button size="sm" variant="primary" icon={RotateCw} className="press" onClick={u.restart}>{tr("Restart now")}</Button>}
        </div>
      )}
    </div>
  );
}
