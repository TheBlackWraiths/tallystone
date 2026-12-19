// Sets Tallystone's version everywhere it's written down.
//
//   node scripts/version.mjs                 prints the current version
//   node scripts/version.mjs 0.3.0           sets it
//   node scripts/version.mjs next v0.2.5     prints the version after release v0.2.5:
//                                            the next patch, unless the files already
//                                            say something newer (a bump made by hand)
//   node scripts/version.mjs next v0.2.5 minor   or the next minor / major
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..");
const file = (p) => path.join(root, p);
const read = (p) => fs.readFileSync(file(p), "utf8");
const current = () => JSON.parse(read("src-tauri/tauri.conf.json")).version;

const parse = (v) => {
  const m = /^v?(\d+)\.(\d+)\.(\d+)$/.exec(String(v).trim());
  if (!m) throw new Error(`"${v}" isn't a version like 1.2.3`);
  return m.slice(1).map(Number);
};
const newer = (a, b) => {
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
};

function next(lastTag, kind = "patch") {
  const now = current();
  if (!lastTag) return now;
  if (newer(now, lastTag)) return now;
  const [major, minor, patch] = parse(lastTag);
  if (kind === "major") return `${major + 1}.0.0`;
  if (kind === "minor") return `${major}.${minor + 1}.0`;
  if (kind === "patch") return `${major}.${minor}.${patch + 1}`;
  throw new Error(`Unknown kind "${kind}": use patch, minor or major`);
}

function set(version) {
  parse(version);
  const edit = (p, fn) => {
    const before = read(p);
    const after = fn(before);
    if (after === before && !before.includes(version)) throw new Error(`Couldn't set the version in ${p}`);
    fs.writeFileSync(file(p), after);
  };
  // JSON files keep their formatting: only the value changes.
  const jsonVersion = (text) => text.replace(/("version":\s*")[^"]+(")/, `$1${version}$2`);
  for (const p of ["package.json", "src-tauri/tauri.conf.json", "installer/tauri.conf.json"]) edit(p, jsonVersion);
  // package-lock.json: the top level and the root package.
  edit("package-lock.json", (t) => jsonVersion(t).replace(/("packages":\s*\{\s*"":\s*\{[^}]*?"version":\s*")[^"]+(")/, `$1${version}$2`));
  // Cargo.toml: the [package] version is the first version line.
  for (const p of ["src-tauri/Cargo.toml", "server/Cargo.toml", "installer/Cargo.toml"]) edit(p, (t) => t.replace(/^version = "[^"]+"/m, `version = "${version}"`));
  // Cargo.lock: our own packages only.
  const ours = ["tallystone", "tallystone-server", "tallystone-installer"];
  for (const p of ["src-tauri/Cargo.lock", "server/Cargo.lock", "installer/Cargo.lock"]) {
    edit(p, (t) => t.replace(/(name = "([^"]+)"\r?\nversion = ")[^"]+(")/g, (all, head, name, tail) => (ours.includes(name) ? `${head}${version}${tail}` : all)));
  }
}

const [cmd, ...args] = process.argv.slice(2);
if (!cmd) console.log(current());
else if (cmd === "next") console.log(next(args[0], args[1]));
else {
  set(cmd);
  console.log(`Version ${cmd}`);
}
