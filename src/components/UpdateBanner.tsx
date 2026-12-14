import { ArrowDownToLine, RotateCw, Sparkles, X } from "lucide-react";
import { useUpdater } from "../lib/updater";
import { openSettingsPage } from "./SettingsView";
import { Button, IconButton } from "./ui";
import { t as tr } from "../lib/i18n";

/** Floating card offering a new version; shows progress and a restart button. */
export function UpdateBanner() {
  const u = useUpdater();
  const show = (u.phase === "available" && u.dismissed !== u.latest) || u.phase === "downloading" || u.phase === "ready";
  if (!show) return null;
  return (
    <div className="anim-slide fixed bottom-5 right-5 z-[55] w-80 overflow-hidden rounded-2xl border border-line-strong bg-panel shadow-2xl shadow-black/40">
      <div className="flex items-start gap-3 p-4">
        <div className="anim-pop flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-accent/15 text-accent">
          <Sparkles size={17} />
        </div>
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold">
            {u.phase === "ready" ? "Update ready" : `Tallystone ${u.latest} is available`}
          </div>
          <div className="mt-0.5 text-xs text-muted">
            {u.phase === "ready"
              ? "Restart to finish. Your boards stay exactly as they are."
              : u.phase === "downloading"
                ? `Downloading… ${Math.round(u.progress * 100)}%`
                : `You have ${u.version}. Updates install in place, no reinstall needed.`}
          </div>
        </div>
        {u.phase === "available" && <IconButton icon={X} label={tr("Later")} size={13} className="-mr-1 -mt-1 h-7 w-7" onClick={u.dismiss} />}
      </div>
      {u.phase === "downloading" && (
        <div className="mx-4 mb-4 h-1.5 overflow-hidden rounded-full bg-hover">
          <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${Math.max(4, u.progress * 100)}%` }} />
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
          {u.phase === "ready" && <Button size="sm" variant="primary" icon={RotateCw} className="press" onClick={u.restart}>{tr("Restart now")}</Button>}
        </div>
      )}
    </div>
  );
}
