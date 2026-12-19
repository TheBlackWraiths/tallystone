const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const win = window.__TAURI__.window.getCurrentWindow();
const $ = (id) => document.getElementById(id);
let step = 0, info = null, busy = false;

function go(n) {
  document.querySelectorAll(".page").forEach((p) => {
    const s = Number(p.dataset.step);
    p.classList.toggle("on", s === n);
    p.classList.toggle("left", s < n);
  });
  document.querySelectorAll("#steps li").forEach((li, i) => {
    li.classList.toggle("on", i === n);
    li.classList.toggle("done", i < n);
    li.querySelector(".n").innerHTML = i < n ? '<svg width="10" height="10" fill="none" stroke="currentColor" stroke-width="2"><path d="M2 5.2l2 2L8 3"/></svg>' : String(i + 1);
  });
  step = n;
}

document.querySelectorAll(".opt").forEach((o) => o.addEventListener("click", () => o.classList.toggle("checked")));
$("min").onclick = () => win.minimize();
$("close").onclick = () => { if (!busy) win.close(); };
$("go1").onclick = () => go(1);
$("back1").onclick = () => go(0);
$("back2").onclick = () => go(1);
$("finish").onclick = () => win.close();
$("browse").onclick = async () => {
  const picked = await window.__TAURI__.dialog.open({ directory: true, defaultPath: $("dir").value });
  if (picked) $("dir").value = picked.replace(/[\\/]+$/, "") + (/tallystone$/i.test(picked) ? "" : "\\Tallystone");
};

function setProgress(pct, text) {
  $("bar").style.width = Math.max(2, pct * 100) + "%";
  $("pct").textContent = Math.round(pct * 100) + "%";
  if (text && $("step-text").textContent !== text) $("step-text").textContent = text;
}
listen("progress", (e) => setProgress(e.payload.pct, e.payload.step));

async function install() {
  busy = true;
  $("err-box").innerHTML = "";
  $("err-actions").style.display = "none";
  $("inst-title").textContent = info.installed ? "Updating Tallystone" : "Installing Tallystone";
  setProgress(0.02, "Preparing files");
  go(2);
  try {
    await invoke("install", { dir: $("dir").value, desktop: $("o-desktop").classList.contains("checked") });
    setProgress(1, "Done");
    await new Promise((r) => setTimeout(r, 450));
    go(3);
    confetti();
    if ($("o-launch").classList.contains("checked")) setTimeout(() => invoke("launch", { dir: $("dir").value }).then(() => setTimeout(() => win.close(), 1600)).catch(showErr), 900);
  } catch (e) {
    showErr(e);
  } finally {
    busy = false;
  }
}
function showErr(e) {
  $("inst-title").textContent = "Something went wrong";
  $("err-box").innerHTML = "";
  const d = document.createElement("div");
  d.className = "err";
  d.textContent = String(e);
  $("err-box").appendChild(d);
  $("err-actions").style.display = "flex";
}
$("go2").onclick = install;
$("retry").onclick = install;
$("open").onclick = () => invoke("launch", { dir: $("dir").value }).then(() => win.close()).catch(showErr);

function confetti() {
  const box = $("confetti");
  const colors = ["#f5f5f5", "#10b981", "#38bdf8", "#a78bfa", "#fbbf24", "#fb7185"];
  for (let i = 0; i < 46; i++) {
    const c = document.createElement("i");
    c.style.left = Math.random() * 100 + "%";
    c.style.background = colors[i % colors.length];
    c.style.animationDuration = 1.4 + Math.random() * 1.4 + "s";
    c.style.animationDelay = Math.random() * 0.4 + "s";
    box.appendChild(c);
  }
  setTimeout(() => (box.innerHTML = ""), 3400);
}

invoke("info").then((i) => {
  info = i;
  $("ver").textContent = "Version " + i.version;
  $("dir").value = i.defaultDir;
  $("size").textContent = `Setup size ${i.sizeMb} MB.`;
  if (i.installed) {
    $("hello").textContent = "Update Tallystone";
    $("go2").textContent = "Update";
  }
});
go(0);
