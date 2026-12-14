// Builds the app, then the custom setup wizard that wraps its installer.
// Usage: npm run installer   (output in ./Installers)
// Env: SKIP_APP_BUILD=1 reuses an existing app build. RELEASE_TAG and
// GITHUB_REPOSITORY set the download URL written to latest.json.
import { execSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..");
const run = (cmd, cwd = root, env = {}) => execSync(cmd, { cwd, stdio: "inherit", env: { ...process.env, ...env } });
const conf = JSON.parse(fs.readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"));
const version = conf.version;

// Updater artifacts must be signed. Use the local key if no key is in the environment.
const env = {};
const keyFile = path.join(os.homedir(), ".tauri", "tallystone-updater.key");
if (!process.env.TAURI_SIGNING_PRIVATE_KEY && fs.existsSync(keyFile)) {
  env.TAURI_SIGNING_PRIVATE_KEY = fs.readFileSync(keyFile, "utf8");
  env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "";
}
const signed = !!(process.env.TAURI_SIGNING_PRIVATE_KEY || env.TAURI_SIGNING_PRIVATE_KEY);
if (!signed) console.warn("\n! No signing key found: building without update files. Installed copies won't auto-update to this build.\n");
// The JSON override is passed through a file to avoid shell quoting issues.
const noUpdater = path.join(os.tmpdir(), "tallystone-no-updater.json");
fs.writeFileSync(noUpdater, JSON.stringify({ bundle: { createUpdaterArtifacts: false } }));
console.time("app build");
if (!process.env.SKIP_APP_BUILD) run(signed ? "npx tauri build" : `npx tauri build --config "${noUpdater}"`, root, env);

console.timeEnd("app build");
const nsisDir = path.join(root, "src-tauri/target/release/bundle/nsis");
const setup = fs.readdirSync(nsisDir).find((f) => f.endsWith(`${version}_x64-setup.exe`));
if (!setup) throw new Error(`No NSIS installer for ${version} in ${nsisDir}`);
fs.mkdirSync(path.join(root, "installer/payload"), { recursive: true });
fs.copyFileSync(path.join(nsisDir, setup), path.join(root, "installer/payload/setup.exe"));

// Keep the wizard's version in step with the app.
const cargo = path.join(root, "installer/Cargo.toml");
fs.writeFileSync(cargo, fs.readFileSync(cargo, "utf8").replace(/^version = ".*"$/m, `version = "${version}"`));
const iconf = path.join(root, "installer/tauri.conf.json");
const ic = JSON.parse(fs.readFileSync(iconf, "utf8"));
ic.version = version;
fs.writeFileSync(iconf, JSON.stringify(ic, null, 2) + "\n");

// Share the app's build folder so Tauri and its dependencies compile only once.
const target = path.join(root, "src-tauri/target");
console.time("setup wizard build");
run("cargo build --release", path.join(root, "installer"), { CARGO_TARGET_DIR: target });
console.timeEnd("setup wizard build");

const out = path.join(root, "Installers");
fs.mkdirSync(out, { recursive: true });
const wizard = path.join(out, `Tallystone_${version}_Setup.exe`);
fs.copyFileSync(path.join(target, "release/tallystone-setup.exe"), wizard);
fs.copyFileSync(path.join(nsisDir, setup), path.join(out, setup));
const msiDir = path.join(root, "src-tauri/target/release/bundle/msi");
for (const f of fs.existsSync(msiDir) ? fs.readdirSync(msiDir) : []) if (f.includes(version) && f.endsWith(".msi")) fs.copyFileSync(path.join(msiDir, f), path.join(out, f));

// Update manifest read by installed apps (only when the installer is signed).
const sig = path.join(nsisDir, `${setup}.sig`);
const manifest = path.join(out, "latest.json");
if (signed && fs.existsSync(sig) && fs.statSync(sig).mtimeMs >= fs.statSync(path.join(nsisDir, setup)).mtimeMs) {
  const repo = process.env.GITHUB_REPOSITORY || "TheBlackWraiths/tallystone";
  const tag = process.env.RELEASE_TAG || `v${version}`;
  const latest = {
    version,
    notes: process.env.RELEASE_NOTES || `Tallystone ${version}`,
    pub_date: new Date().toISOString(),
    platforms: {
      "windows-x86_64": {
        signature: fs.readFileSync(sig, "utf8").trim(),
        url: `https://github.com/${repo}/releases/download/${tag}/${setup}`,
      },
    },
  };
  fs.writeFileSync(manifest, JSON.stringify(latest, null, 2) + "\n");
  console.log(`Update manifest: ${manifest}`);
} else if (fs.existsSync(manifest)) {
  fs.rmSync(manifest);
}
console.log(`\nSetup wizard: ${wizard}`);
