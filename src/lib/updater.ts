//! In-app updates from GitHub releases (signed; verified by the updater plugin).
import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { create } from "zustand";

type Phase = "idle" | "checking" | "current" | "available" | "downloading" | "ready" | "error";

interface UpdaterState {
  phase: Phase;
  version: string;
  latest: string | null;
  notes: string;
  date: string | null;
  progress: number; // 0..1
  error: string | null;
  lastChecked: number | null;
  dismissed: string | null;
  check: (manual?: boolean) => Promise<void>;
  install: () => Promise<void>;
  restart: () => Promise<void>;
  dismiss: () => void;
}

let pending: Update | null = null;

function friendly(e: unknown): string {
  const m = String(e instanceof Error ? e.message : e);
  if (/404|not found|Could not fetch a valid release JSON/i.test(m)) return "No published releases yet";
  if (/network|dns|connect|timed? ?out|error sending request/i.test(m)) return "Couldn't reach GitHub. Check your internet connection.";
  if (/signature/i.test(m)) return "The download failed its signature check and was not installed";
  return m;
}

export const useUpdater = create<UpdaterState>((set, get) => ({
  phase: "idle",
  version: "",
  latest: null,
  notes: "",
  date: null,
  progress: 0,
  error: null,
  lastChecked: null,
  dismissed: localStorage.getItem("updateDismissed"),

  check: async (manual = false) => {
    const ph = get().phase;
    if (ph === "checking" || ph === "downloading" || ph === "ready") return;
    if (!get().version) set({ version: await getVersion().catch(() => "") });
    set({ phase: "checking", error: null });
    try {
      const u = await check({ timeout: 15000 });
      pending = u;
      if (u) set({ phase: "available", latest: u.version, notes: u.body ?? "", date: u.date ?? null, lastChecked: Date.now() });
      else set({ phase: "current", lastChecked: Date.now() });
    } catch (e) {
      // Background checks fail quietly; manual checks explain why.
      set({ phase: manual ? "error" : "idle", error: friendly(e), lastChecked: Date.now() });
    }
  },

  install: async () => {
    if (!pending) return;
    // A development copy must never install a release over the real installation.
    if (import.meta.env.DEV) {
      set({ phase: "error", error: "Development builds don't install updates. Build an installer with npm run installer instead." });
      return;
    }
    set({ phase: "downloading", progress: 0, error: null });
    let total = 0;
    let got = 0;
    try {
      await pending.downloadAndInstall((ev) => {
        if (ev.event === "Started") total = ev.data.contentLength ?? 0;
        else if (ev.event === "Progress") {
          got += ev.data.chunkLength;
          set({ progress: total ? Math.min(1, got / total) : 0 });
        } else if (ev.event === "Finished") set({ progress: 1 });
      });
      set({ phase: "ready" });
    } catch (e) {
      set({ phase: "error", error: friendly(e) });
    }
  },

  restart: async () => {
    await relaunch();
  },

  dismiss: () => {
    const v = get().latest;
    if (v) localStorage.setItem("updateDismissed", v);
    set({ dismissed: v });
  },
}));

/** Check shortly after launch and every 6 hours while running. */
export function startUpdateChecks(enabled: () => boolean) {
  if (import.meta.env.DEV) return () => {};
  const run = () => enabled() && useUpdater.getState().check();
  const first = window.setTimeout(run, 8000);
  const every = window.setInterval(run, 6 * 60 * 60 * 1000);
  return () => {
    window.clearTimeout(first);
    window.clearInterval(every);
  };
}
