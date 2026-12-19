//! In-app updates from GitHub releases (signed; verified by the updater plugin).
//!
//! When Tallystone opens it checks for a new version and, if the setting is on,
//! installs it straight away: the download shows in the app, the installer runs
//! without a window of its own, and the app reopens by itself. Checks while the app
//! is running only offer the update, so nobody is interrupted mid-task.
import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { create } from "zustand";

type Phase = "idle" | "checking" | "current" | "available" | "downloading" | "installing" | "ready" | "error";

interface UpdaterState {
  phase: Phase;
  version: string;
  latest: string | null;
  notes: string;
  date: string | null;
  progress: number; // 0..1
  received: number; // bytes
  total: number; // bytes, 0 when unknown
  error: string | null;
  lastChecked: number | null;
  dismissed: string | null;
  /** The full-window update screen is showing. */
  overlay: boolean;
  check: (manual?: boolean) => Promise<void>;
  /** Download, install and reopen. */
  install: () => Promise<void>;
  /** Install a finished download and reopen. */
  restart: () => Promise<void>;
  /** Keep working: the download finishes quietly and a restart is offered instead. */
  later: () => void;
  dismiss: () => void;
}

let pending: Update | null = null;
let downloaded = false;
let deferred = false;

function friendly(e: unknown): string {
  const m = String(e instanceof Error ? e.message : e);
  if (/404|not found|Could not fetch a valid release JSON/i.test(m)) return "No published releases yet";
  if (/network|dns|connect|timed? ?out|error sending request/i.test(m)) return "Couldn't reach GitHub. Check your internet connection.";
  if (/signature/i.test(m)) return "The download failed its signature check and was not installed";
  return m;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export const useUpdater = create<UpdaterState>((set, get) => ({
  phase: "idle",
  version: "",
  latest: null,
  notes: "",
  date: null,
  progress: 0,
  received: 0,
  total: 0,
  error: null,
  lastChecked: null,
  dismissed: localStorage.getItem("updateDismissed"),
  overlay: false,

  check: async (manual = false) => {
    const ph = get().phase;
    if (ph === "checking" || ph === "downloading" || ph === "installing" || ph === "ready") return;
    if (!get().version) set({ version: await getVersion().catch(() => "") });
    set({ phase: "checking", error: null });
    try {
      const u = await check({ timeout: 15000 });
      pending = u;
      downloaded = false;
      if (u) set({ phase: "available", latest: u.version, notes: u.body ?? "", date: u.date ?? null, lastChecked: Date.now() });
      else set({ phase: "current", lastChecked: Date.now() });
    } catch (e) {
      // Background checks fail quietly; manual checks explain why.
      set({ phase: manual ? "error" : "idle", error: friendly(e), lastChecked: Date.now() });
    }
  },

  install: () => update(),
  restart: () => guarded(installAndReopen),

  later: () => {
    deferred = true;
    set({ overlay: false });
  },

  dismiss: () => {
    const v = get().latest;
    if (v) localStorage.setItem("updateDismissed", v);
    set({ dismissed: v });
  },
}));

const put = useUpdater.setState;

async function guarded(fn: () => Promise<void>) {
  try {
    await fn();
  } catch (e) {
    // Carry on with this version; the banner says what went wrong.
    put({ phase: "error", error: friendly(e), overlay: false });
  }
}

async function download() {
  if (!pending || downloaded) return;
  put({ phase: "downloading", progress: 0, received: 0, total: 0, error: null });
  let total = 0;
  let got = 0;
  await pending.download((ev) => {
    if (ev.event === "Started") {
      total = ev.data.contentLength ?? 0;
      put({ total });
    } else if (ev.event === "Progress") {
      got += ev.data.chunkLength;
      put({ received: got, progress: total ? Math.min(1, got / total) : 0 });
    } else if (ev.event === "Finished") put({ progress: 1 });
  });
  downloaded = true;
}

async function installAndReopen() {
  if (!pending) return;
  put({ phase: "installing", overlay: true, progress: 1 });
  // Let the screen say what's happening before the app closes for the installer.
  await sleep(900);
  // On Windows the installer takes over here: it runs without a window and opens the
  // new version when it's done, so this app ends inside install().
  await pending.install();
  await relaunch();
}

/** Download with the update screen showing, then install, unless "Not now" was chosen. */
function update() {
  return guarded(async () => {
    if (!pending) return;
    // A development copy must never install a release over the real installation.
    if (import.meta.env.DEV) throw new Error("Development builds don't install updates. Build an installer with npm run installer instead.");
    deferred = false;
    put({ overlay: true });
    await download();
    if (deferred) put({ phase: "ready" });
    else await installAndReopen();
  });
}

/**
 * Check when the app opens and install what's found; check every 6 hours while it
 * runs and only offer what's found then. `enabled`: the "install updates" setting.
 */
export function startUpdateChecks(enabled: () => boolean) {
  if (import.meta.env.DEV) return () => {};
  if (enabled()) {
    void useUpdater
      .getState()
      .check()
      .then(() => {
        if (useUpdater.getState().phase === "available") return update();
      });
  }
  const every = window.setInterval(() => enabled() && useUpdater.getState().check(), 6 * 60 * 60 * 1000);
  return () => window.clearInterval(every);
}

/** For trying the update screens in a test build: set `localStorage.debugUpdater = "1"`. */
if (localStorage.getItem("debugUpdater") === "1") {
  Object.assign(window, {
    __updaterDemo: (opts: { size?: number; ms?: number } = {}) => {
      const size = opts.size ?? 5_200_000;
      const steps = 40;
      pending = {
        version: "9.9.9",
        body: "- Faster syncing for large boards\n- A new look for updates\n- Fixes for the server API",
        download: async (cb: (e: unknown) => void) => {
          cb({ event: "Started", data: { contentLength: size } });
          for (let i = 0; i < steps; i++) {
            await sleep((opts.ms ?? 6000) / steps);
            cb({ event: "Progress", data: { chunkLength: size / steps } });
          }
          cb({ event: "Finished" });
        },
        install: () => new Promise(() => {}), // the real one ends the app here
      } as unknown as Update;
      downloaded = false;
      put({ phase: "available", latest: "9.9.9", notes: pending.body ?? "" });
      return update();
    },
    __updater: useUpdater,
  });
}
