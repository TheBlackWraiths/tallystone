// Builds the app, then the custom setup wizard that wraps its installer.
// Usage: npm run installer   (output in ./Installers)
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
if (!process.env.SKIP_APP_BUILD) run("npx tauri build", root, env);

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

run("cargo build --release", path.join(root, "installer"));

const out = path.join(root, "Installers");
fs.mkdirSync(out, { recursive: true });
const wizard = path.join(out, `Tallystone_${version}_Setup.exe`);
fs.copyFileSync(path.join(root, "installer/target/release/tallystone-setup.exe"), wizard);
fs.copyFileSync(path.join(nsisDir, setup), path.join(out, setup));
const msiDir = path.join(root, "src-tauri/target/release/bundle/msi");
for (const f of fs.existsSync(msiDir) ? fs.readdirSync(msiDir) : []) if (f.includes(version) && f.endsWith(".msi")) fs.copyFileSync(path.join(msiDir, f), path.join(out, f));
console.log(`\nSetup wizard: ${wizard}`);
