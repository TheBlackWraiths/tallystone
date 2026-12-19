import { useEffect, useLayoutEffect, useState } from "react";
import { createPortal } from "react-dom";
import { t as tr } from "../lib/i18n";
import { useStore } from "../lib/store";
import { Button, useEscapeLayer } from "./ui";

const STEPS: { target: string; title: string; text: string }[] = [
  { target: "sidebar", title: "Welcome to Tallystone", text: "Your boards, tasks, planner and goals live here. Everything is saved on this computer." },
  { target: "new-board", title: "Make a board", text: "Start from scratch or a template. Drag cards between lists, and drag empty space to move around the board." },
  { target: "views", title: "Different views", text: "See the same board as a table, list, calendar, timeline, dashboard or workload." },
  { target: "search", title: "Find anything", text: "Press Ctrl+K to search cards and run commands. Press ? for every keyboard shortcut." },
  { target: "settings", title: "Make it yours", text: "Themes, your profile, and Community: share boards with friends or a team through a server you host yourself." },
];

export function startTour() {
  window.dispatchEvent(new Event("tallystone-tour"));
}

/** First-run walkthrough. Shows once on a fresh install; replay from Settings → Behavior. */
export function Tour() {
  const boards = useStore((s) => s.boards);
  const [step, setStep] = useState<number | null>(null);
  const [rect, setRect] = useState<DOMRect | null>(null);

  useEffect(() => {
    const go = () => setStep(0);
    window.addEventListener("tallystone-tour", go);
    return () => window.removeEventListener("tallystone-tour", go);
  }, []);
  useEffect(() => {
    // Fresh installs only: existing users can start it from settings.
    if (!localStorage.getItem("tourDone") && boards.length > 0 && boards.length <= 1) {
      const t = window.setTimeout(() => setStep(0), 800);
      return () => window.clearTimeout(t);
    }
    if (boards.length > 1 && !localStorage.getItem("tourDone")) localStorage.setItem("tourDone", "1");
  }, [boards.length]);

  // Skip steps whose target isn't on screen (e.g. views when no board is open).
  const visible = STEPS.filter((s) => document.querySelector(`[data-tour="${s.target}"]`));
  const cur = step === null ? null : visible[step];
  useLayoutEffect(() => {
    if (!cur) return;
    const measure = () => setRect(document.querySelector(`[data-tour="${cur.target}"]`)?.getBoundingClientRect() ?? null);
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [cur?.target]);
  useEffect(() => {
    if (step === null) return;
    const key = (e: KeyboardEvent) => {
      if (e.key === "ArrowRight") next();
      if (e.key === "ArrowLeft") setStep((s) => Math.max(0, (s ?? 0) - 1));
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  });
  useEscapeLayer(step !== null && !!cur, () => finish());

  if (step === null || !cur) return null;
  const finish = () => {
    localStorage.setItem("tourDone", "1");
    setStep(null);
  };
  function next() {
    if (step === null) return;
    if (step + 1 >= visible.length) finish();
    else setStep(step + 1);
  }
  const pad = 6;
  const r = rect ?? new DOMRect(window.innerWidth / 2, window.innerHeight / 2, 0, 0);
  // Put the card beside the highlight, keeping it on screen.
  const below = r.bottom + 180 < window.innerHeight;
  const right = r.width < window.innerWidth / 2 && r.right + 340 < window.innerWidth;
  const style: React.CSSProperties = right
    ? { left: r.right + 16, top: Math.min(Math.max(16, r.top), window.innerHeight - 220) }
    : { left: Math.min(Math.max(16, r.left), window.innerWidth - 336), top: below ? r.bottom + 14 : Math.max(16, r.top - 200) };
  return createPortal(
    <div className="fixed inset-0 z-[60]" role="dialog" aria-modal="true" aria-label={tr(cur.title)}>
      <div
        className="pointer-events-none absolute rounded-lg transition-all duration-300"
        style={{ left: r.left - pad, top: r.top - pad, width: r.width + pad * 2, height: r.height + pad * 2, boxShadow: "0 0 0 9999px rgb(0 0 0 / 0.55), 0 0 0 2px var(--c-accent)" }}
      />
      <div key={step} className="anim-scale absolute w-80 rounded-xl border border-line-strong bg-panel p-4 shadow-2xl" style={style}>
        <div className="text-[11px] font-medium text-subtle">{step + 1} / {visible.length}</div>
        <h2 className="mt-1 text-sm font-semibold">{tr(cur.title)}</h2>
        <p className="mt-1 text-[13px] leading-5 text-muted">{tr(cur.text)}</p>
        <div className="mt-4 flex items-center gap-2">
          <Button size="sm" variant="ghost" onClick={finish}>{tr("Skip")}</Button>
          <span className="flex-1" />
          {step > 0 && <Button size="sm" onClick={() => setStep(step - 1)}>{tr("Back")}</Button>}
          <Button size="sm" variant="primary" autoFocus onClick={next}>{step + 1 >= visible.length ? tr("Got it") : tr("Next")}</Button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
