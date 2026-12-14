// Ten instance inspector concepts sharing one Overworld Foundry instance and one set of actions.
const $ = (s, r = document) => r.querySelector(s),
  $$ = (s, r = document) => [...r.querySelectorAll(s)];
const qs = new URLSearchParams(location.search),
  root = document.documentElement,
  app = $("#app"),
  modal = $("dialog");
const layout = Math.min(10, Math.max(1, parseInt(qs.get("layout")) || 1));
const NAMES = ["Blast Rail", "Conveyor", "Control Room", "Blueprint", "Hotbar", "Night Shift", "Ingot Deck", "Gantry Sheet", "Crucible", "Time Card"];
root.dataset.palette = qs.get("palette") || "industrialis-dark";
document.title = NAMES[layout - 1];
parent.postMessage({ layout: Number(layout), name: document.title }, "*");
addEventListener("message", (e) => {
  if (e.source === parent && e.data?.palette) {
    root.dataset.palette = e.data.palette;
    paint();
  }
});

// ---- shared instance state and actions (same sample as Astra) ----
let title = "Overworld Foundry",
  version = "2.9.0",
  ram = 6144,
  java = 21,
  favorite = false,
  auto = true,
  running = false,
  tab = "Info",
  started = 0;
let lastTab = tab,
  drill = false,
  sheetUp = false,
  punch = "",
  timer;
const tabs = ["Info", "Settings", "Logs", "Files", "Add-ons", "Backups"];
const backups = ["Yesterday, 21:42", "Sunday, 16:09"],
  mods = [
    ["JourneyMap", true],
    ["VisualProspecting", true],
    ["BetterQuesting", true],
    ["Dynamic Surroundings", false],
  ];
const files = {
  mods: ["JourneyMap.jar", "BetterQuesting.jar"],
  config: ["GregTech.cfg", "GTNH.cfg"],
  saves: ["Overworld", "Creative Test"],
  logs: ["latest.log", "debug.log"],
};
let logs = ["[21:39:12] World saved", "[21:39:13] Stopping integrated server", "[21:39:16] Game exited normally"];
const chatter = [
  "Loaded 312 GregTech recipes",
  "Chunk batch generated",
  "Autosave complete",
  "EBF multiblock formed",
  "Steam turbine online",
  "Quest synced: Tier 2",
  "Ticking 4,812 tile entities",
];
const glyphs = {
  history: "M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l3 2",
  close: "M5 5l14 14M5 19 19 5",
  play: "M6 3v18l15-9z",
  stop: "M5 5h14v14H5z",
  tune: "M3 7h5m4 0h9M3 17h10m4 0h4M8 5h4v4H8zm5 10h4v4h-4z",
  up: "M12 21V3M5 10l7-7 7 7",
  star: "m12 2 3 6 7 1-5 5 1 7-6-3-6 3 1-7-5-5 7-1z",
  folder: "M2 5h8l2 3h10v12H2z",
  back: "M20 12H4m6-6-6 6 6 6",
  next: "M9 5l7 7-7 7",
  prev: "M15 5l-7 7 7 7",
  info: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zm0 9v6m0-10v.5",
  gear: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2M5 19l2-2M17 7l2-2",
  logs: "M3 4h18v16H3zM6 9l3 3-3 3m6 0h5",
  cube: "M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5M12 12v10",
};
const secIcon = ["info", "gear", "logs", "folder", "cube", "history"];
const icon = (k) => `<svg class="i" aria-hidden="true" viewBox="0 0 24 24"><path d="${glyphs[k]}"/></svg>`;
const btn = (text, fn, cls = "") => `<button class="${cls}" onclick="${fn}">${text}</button>`;
const row = (label, sub = "", act = "") => `<div class="row"><div><strong>${label}</strong>${sub ? "<small>" + sub + "</small>" : ""}</div>${act}</div>`;
const check = (v, fn, label) => `<input type="checkbox" aria-label="${label}" ${v ? "checked" : ""} onchange="${fn}">`;
const esc = (s) => s.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
const now = () => new Date().toTimeString().slice(0, 8);
const elapsed = () => new Date(running ? Date.now() - started : 0).toISOString().slice(11, 19);
const latest = () => version === "2.9.3";
const enabled = () => mods.filter((m) => m[1]).length;
const summary = (k) =>
  ({
    Info: running ? "Running · " + elapsed() : "GTNH " + version + " · 142 h",
    Settings: "Java " + java + " · " + ram + " MB",
    Logs: running ? "Live console" : logs.length + " lines",
    Files: "4 folders · 6.4 GB",
    "Add-ons": enabled() + " of " + mods.length + " enabled",
    Backups: backups.length + " snapshots",
  })[k];
function toast(m) {
  clearTimeout(timer);
  $("#toast").textContent = m;
  $("#toast").hidden = false;
  timer = setTimeout(() => ($("#toast").hidden = true), 2200);
}
function pop(h, body) {
  $("h2").textContent = h;
  $("dialog section").innerHTML = body;
  if (!modal.open) modal.showModal();
}
function done(m) {
  modal.close();
  draw();
  toast(m);
}
function go(k) {
  tab = k;
  if (layout === 9) drill = true;
  draw();
}
function closePanel() {
  parent.postMessage("close-panel", "*");
}
function toggleFav() {
  favorite = !favorite;
  draw();
  toast(favorite ? "Added to favorites" : "Removed from favorites");
}
function launch() {
  running = !running;
  if (running) started = Date.now();
  punch = (running ? "IN " : "OUT ") + now().slice(0, 5);
  logs.push("[" + now() + "] " + (running ? "Started GTNH " + version + " on Java " + java : "Game exited normally"));
  if (!running && auto) backups.unshift("On exit · just now");
  draw();
  toast(running ? "Game running" : auto ? "Game stopped and backed up" : "Game stopped");
}
function backupNow() {
  backups.unshift("Manual · just now");
  draw();
  toast("Backup created");
}
function folder(k) {
  pop(k, files[k].map((f) => row(f, "/" + k + "/")).join(""));
}
function restore(i) {
  if (running) return toast("Stop the game before restoring");
  pop("Restore snapshot?", "<p>" + backups[i] + " will replace your current saves.</p>" + btn("Restore", "done('Snapshot restored')", "primary"));
}
function updatePack() {
  if (latest()) return pop("GTNH 2.9.3", "<p>This instance uses the latest stable release.</p>");
  if (running) return toast("Stop the game before updating");
  pop(
    "Update to 2.9.3?",
    "<p>A snapshot of version " +
      version +
      " will be saved before installing the update.</p>" +
      btn("Back up and update", "backups.unshift('Before update · '+version);version='2.9.3';done('Updated to 2.9.3')", "primary"),
  );
}
function manage() {
  pop(
    "Manage instance",
    row("Instance name", esc(title), btn("Rename", "rename()")) +
      row("Modpack", "GTNH " + version, btn("Versions", "modal.close();updatePack()")) +
      row("Java and memory", "Java " + java + " · " + ram + " MB", btn("Configure", "modal.close();go('Settings')")) +
      row("Local snapshots", backups.length + " saved", btn("Backups", "modal.close();go('Backups')")),
  );
}
function rename() {
  pop(
    "Rename instance",
    '<form onsubmit="event.preventDefault();const v=this.elements.label.value.trim();if(v){title=v;done(\'Instance renamed\')}"><input aria-label="Instance name" name="label" required maxlength="36" value="' +
      esc(title) +
      '"><button class="primary">Save name</button></form>',
  );
}
modal.addEventListener("click", (e) => {
  if (e.target === modal) {
    const r = modal.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) modal.close();
  }
});

// ---- the six sections, shared by every layout ----
const bars = [18, 37, 0, 56, 72, 29, 42, 90, 31, 0, 55, 100, 84, 62];
function section(t) {
  switch (t) {
    case "Info":
      return `<div class="stats"><div><small>${running ? "This session" : "Time played"}</small><strong ${running ? "data-clock" : ""}>${running ? elapsed() : "142 h"}</strong><span class="bars" title="Last 14 days">${bars.map((v) => `<i style="height:${Math.max(v, 6)}%"></i>`).join("")}</span></div><div><small>Disk usage</small><strong>6.4 GB</strong><span class="split" title="Mods 2.4 GB · Saves 1.9 GB · Other 2.1 GB"></span></div></div>
  <div class="notice">${icon("up")}<div><strong>${latest() ? "Up to date" : "GTNH 2.9.3 available"}</strong><small>${latest() ? "Latest stable release" : "Installed " + version}</small></div>${btn(latest() ? "Details" : "Update", "updatePack()")}</div>
  <div class="meta"><div><small>Last played</small><b>${running ? "Now" : logs.length > 3 ? "Just now" : "Yesterday"}</b></div><div><small>Memory</small><b data-ram>${ram} MB</b></div><div><small>Runtime</small><b>Java ${java}</b></div></div>
  ${btn(icon("history") + "<span>Last backup · " + (backups[0] || "none") + "</span>" + icon("next"), "go('Backups')", "link")}`;
    case "Settings":
      return (
        row(
          "Memory limit",
          `<span data-ram>${ram} MB</span>`,
          `<input type="range" aria-label="Memory in MB" min="2048" max="16384" step="512" value="${ram}" oninput="ram=+this.value;$$('[data-ram]').forEach(e=>e.textContent=ram+' MB')">`,
        ) +
        row(
          "Java runtime",
          "Applies on next launch",
          `<select aria-label="Java runtime" onchange="java=+this.value;toast('Java '+java+' selected')">${[17, 21, 25].map((n) => `<option value="${n}" ${n === java ? "selected" : ""}>Java ${n}</option>`).join("")}</select>`,
        ) +
        row("Back up on exit", "Keep a local snapshot", check(auto, "auto=this.checked", "Back up on exit"))
      );
    case "Logs":
      return (
        row(running ? "Live console" : "Last session", running ? "Streaming output" : "Game console", btn("Clear", "logs=[];draw()")) +
        `<pre data-log>${logs.slice(-12).join("\n") || "No output yet"}</pre>`
      );
    case "Files":
      return Object.keys(files)
        .map((k) => row(icon("folder") + k, files[k].length + " items", btn("Open", `folder('${k}')`)))
        .join("");
    case "Add-ons":
      return mods.map(([m, on], i) => row(m, on ? "Enabled" : "Disabled", check(on, `mods[${i}][1]=this.checked;draw()`, m))).join("");
    case "Backups":
      return (
        row("Local snapshots", backups.length + " available", btn("Back up now", "backupNow()", "primary")) +
        backups.map((k, i) => row(k, "", btn("Restore", `restore(${i})`))).join("")
      );
  }
  return "";
}

// ---- building blocks ----
const P = {
  tabs: (cls = "", withIcon = false) =>
    `<nav class="${cls}" aria-label="Instance sections">${tabs.map((k, i) => `<button aria-current="${k === tab}" onclick="go('${k}')">${withIcon ? icon(secIcon[i]) : ""}<span>${k}</span></button>`).join("")}</nav>`,
  play: () =>
    `<button class="play ${running ? "busy" : ""}" onclick="launch()">${icon(running ? "stop" : "play")}<span>${running ? "Stop game" : "Launch"}</span></button>`,
  manage: () => `<button class="manage" onclick="manage()" aria-label="Manage instance">${icon("tune")}<span>Manage</span></button>`,
  tools: () =>
    `<div class="tools"><button aria-label="Favorite" aria-pressed="${favorite}" onclick="toggleFav()">${icon("star")}</button><button aria-label="Close panel" onclick="closePanel()">${icon("close")}</button></div>`,
  ed: () => `<span class="ed">GT New Horizons ${version}</span>`,
  h1: () => `<h1>${esc(title)}</h1>`,
  pill: () => `<span class="pill ${running ? "on" : ""}"><i></i>${running ? "Running" : "Ready"}</span>`,
  art: (scene, w, h, cls = "") =>
    `<canvas class="art ${scene.includes(":") ? "mono" : ""} ${cls}" data-scene="${scene}" width="${w}" height="${h}" aria-hidden="true"></canvas>`,
  sprite: (i) => `<canvas class="sprite" data-sprite="${i}" width="10" height="10" aria-hidden="true"></canvas>`,
  body: (e) => `<div class="sect ${e}">${section(tab)}</div>`,
};
const metals = ["#e6b34a", "#8d99a8", "#c8703c", "#a8803a", "#c7ccd2", "#76727a"];

const V = {
  1: (
    e,
  ) => `<aside>${P.art("tower", 64, 160)}<div class="heat"><i style="--h:${running ? 1 : 0.22}"></i></div><b>${running ? "Tapping" : "Banked"} · BF-1</b></aside>
  <div class="col"><header>${P.tools()}${P.ed()}${P.h1()}${P.pill()}</header>${P.tabs("grid")}<main>${P.body(e)}</main><footer>${P.manage()}${P.play()}</footer></div>`,
  2: (e) => `<header class="banner">${P.art("skyline", 240, 90)}${P.tools()}${P.ed()}${P.h1()}</header>
  <div class="belt"><button class="step" aria-label="Previous section" onclick="step(-1)">${icon("prev")}</button><div class="track">${tabs.map((k, i) => `<button aria-current="${k === tab}" onclick="go('${k}')">${P.sprite(i)}<span>${k}</span></button>`).join("")}</div><button class="step r" aria-label="Next section" onclick="step(1)">${icon("next")}</button>${P.art("belt", 240, 6, "tread")}</div>
  <main>${P.body(e)}</main><footer>${P.manage()}${P.play()}</footer>`,
  3: (e) => `<header class="plate">${P.h1()}${P.ed()}${P.tools()}</header>
  <div class="crt"><div class="screen">${P.art("skyline:crt", 200, 56)}<div class="prompt">&gt; ${tab.toUpperCase()}<span class="caret">_</span><em>${running ? "RUN " + "<b data-clock>" + elapsed() + "</b>" : "IDLE"}</em></div>${P.body(e)}</div></div>
  <div class="bank">${tabs.map((k) => `<button class="sw" aria-pressed="${k === tab}" onclick="go('${k}')"><i class="led"></i><span class="slot"><i></i></span><small>${k}</small></button>`).join("")}</div>
  <footer>${P.manage()}<button class="ignite" role="switch" aria-checked="${running}" onclick="launch()"><span class="key"></span><b>Ignition</b><em>${running ? "Run" : "Off"}</em></button></footer>`,
  4: (
    e,
  ) => `<div class="sheet"><div class="draw">${P.art("skyline:blue", 220, 74)}<span class="leader">BF-1 · Java ${java} · <span data-ram>${ram} MB</span></span><span class="dim">6.4 GB on disk</span></div>
  <main>${P.body(e)}</main>
  <div class="tb"><div class="c name"><small>Project</small>${P.h1()}</div><div class="c">${P.tools()}</div>
  <div class="c"><small>Drawing</small><b>${tab}</b></div><div class="c"><small>Rev</small><b>${version}</b></div><div class="c"><small>Sheet</small><b>${tabs.indexOf(tab) + 1} / 6</b></div><div class="c"><small>Status</small><b>${running ? "Live" : "Ready"}</b></div>
  <div class="act">${P.manage()}${P.play()}</div></div></div>${P.tabs("sheettabs")}`,
  5: (e) => `<header class="banner">${P.art("skyline", 240, 84)}${P.tools()}${P.ed()}${P.h1()}</header>
  <main><div class="tip ${e}"><h3>${tab}</h3><small class="lore">${summary(tab)}</small>${section(tab)}</div></main>
  <div class="hud"><nav class="hotbar" aria-label="Instance sections">${tabs.map((k, i) => `<button class="slot" aria-current="${k === tab}" aria-label="${k}" title="${k} (${i + 1})" onclick="go('${k}')">${P.sprite(i)}<kbd>${i + 1}</kbd></button>`).join("")}</nav><div class="actions">${P.manage()}${P.play()}</div></div>`,
  6: (
    e,
  ) => `<header class="banner">${P.art("night", 240, 80)}${P.tools()}<span class="shift">${running ? "On shift · <b data-clock>" + elapsed() + "</b>" : "Night shift · idle"}</span>${P.h1()}${P.ed()}</header>
  <main>${tabs.map((k, i) => `<section class="fold ${k === tab ? "open" : ""}"><button class="fh" aria-expanded="${k === tab}" onclick="go('${k}')"><span class="n">0${i + 1}</span>${icon(secIcon[i])}<b>${k}</b><small>${summary(k)}</small></button>${k === tab ? `<div class="fb ${e}">${section(k)}</div>` : ""}</section>`).join("")}</main>
  <footer>${P.manage()}${P.play()}</footer>`,
  7: (e) => {
    const i = tabs.indexOf(tab),
      rest = tabs.filter((k) => k !== tab);
    return `<header>${P.art("ingots", 48, 40, "badge")}<div>${P.ed()}${P.h1()}</div>${P.tools()}</header>
  <main class="deck"><div class="spines">${rest.map((k, j) => `<button class="spine" style="--m:${metals[tabs.indexOf(k)]};--d:${rest.length - j}" onclick="go('${k}')"><b>${k}</b><small>${summary(k)}</small></button>`).join("")}</div>
  <div class="front ${e}" style="--m:${metals[i]}"><div class="fh">${icon(secIcon[i])}<b>${tab}</b><small>${summary(tab)}</small></div><div class="fbody">${section(tab)}</div></div></main>
  <footer>${P.manage()}${P.play()}</footer>`;
  },
  8: (e) => `${P.art("skyline", 150, 180, "bg")}<header>${P.pill()}<span class="mini">${P.play()}</span>${P.tools()}</header>
  <div class="hero">${P.ed()}${P.h1()}<p>${running ? "Session <b data-clock>" + elapsed() + "</b>" : "142 h played · last played " + (logs.length > 3 ? "just now" : "yesterday")}</p><div class="cta">${P.play()}${P.manage()}</div></div>
  <section class="sheet ${sheetUp ? "up" : ""}"><button class="grab" aria-expanded="${sheetUp}" aria-label="${sheetUp ? "Collapse" : "Expand"} details"></button>${P.tabs("chips")}<main>${P.body(e)}</main></section>`,
  9: (e) =>
    drill
      ? `<header class="crumb"><button class="back" aria-label="Back to overview" onclick="drill=false;draw()">${icon("back")}</button><div><small>${esc(title)}</small><b>${tab}</b></div><button class="back" aria-label="Previous section" onclick="step(-1)">${icon("prev")}</button><button class="back" aria-label="Next section" onclick="step(1)">${icon("next")}</button>${P.tools()}</header>
   <div class="strip">${P.art("crucible", 176, 52)}</div><main>${P.body(e)}</main><footer>${P.manage()}${P.play()}</footer>`
      : `<header><div>${P.ed()}${P.h1()}</div>${P.tools()}</header>
   <div class="hero">${P.art("crucible", 176, 52)}<div class="readout"><small>Crucible</small><b>${running ? "1 538 °C" : "420 °C"}</b><span>${running ? "Pouring · <i data-clock>" + elapsed() + "</i>" : "Banked · ready to pour"}</span></div></div>
   <div class="tiles">${tabs.map((k, i) => `<button class="tile" onclick="go('${k}')">${P.sprite(i)}<b>${k}</b><small>${summary(k)}</small></button>`).join("")}</div>
   <footer>${P.manage()}${P.play()}</footer>`,
  10: (
    e,
  ) => `<div class="card"><nav class="holes" aria-label="Instance sections">${tabs.map((k) => `<button aria-current="${k === tab}" onclick="go('${k}')"><i></i><span>${k}</span></button>`).join("")}</nav>
  <header><div><small>Time card · No. 0042</small>${P.h1()}${P.ed()}</div>${P.tools()}</header>
  <div class="clockrow">${P.art("skyline:stamp", 112, 34)}<div class="clock"><small>${running ? "On shift" : "Off shift"}</small><b data-clock>${elapsed()}</b></div>${punch ? `<span class="stamp">${punch}</span>` : ""}</div>
  <main>${P.body(e)}</main><footer>${P.manage()}<button class="punch ${running ? "busy" : ""}" onclick="launch()">${running ? "Punch out" : "Punch in"}</button></footer></div>`,
};

function step(d) {
  go(tabs[(tabs.indexOf(tab) + d + 6) % 6]);
}
function draw() {
  const from = tabs.indexOf(lastTab),
    enter = tab !== lastTab ? "enter" : "";
  lastTab = tab;
  app.className = "L" + layout + (running ? " on" : "") + (layout === 9 && drill ? " drill" : "") + (layout === 8 && sheetUp ? " up" : "");
  app.innerHTML = V[layout](enter);
  paint();
  const pre = $("pre[data-log]");
  if (pre) pre.scrollTop = pre.scrollHeight;
  if (layout === 2) {
    // slide the belt from the previous section to the current one
    const t = $(".track"),
      x = (i) => `translateX(${-(i + 0.5) * 112}px)`;
    t.style.transform = x(from < 0 ? tabs.indexOf(tab) : from);
    void t.offsetWidth; // Flush the initial position before starting the transition.
    t.style.transform = x(tabs.indexOf(tab));
    beltTarget += (tabs.indexOf(tab) - Math.max(from, 0)) * 40;
  }
}

// ---- interactions specific to some layouts ----
addEventListener("keydown", (e) => {
  if (modal.open || e.target.closest?.("input,select,textarea")) return;
  if (layout === 5 && /^[1-6]$/.test(e.key)) go(tabs[e.key - 1]);
  if ((layout === 2 || (layout === 9 && drill)) && /^Arrow(Left|Right)$/.test(e.key)) step(e.key === "ArrowRight" ? 1 : -1);
  if (layout === 9 && drill && e.key === "Escape") {
    drill = false;
    draw();
  }
});
let px = null,
  py = null;
app.addEventListener("pointerdown", (e) => {
  if (layout === 2 && e.target.closest("main") && !e.target.closest("input,select,button")) px = e.clientX;
  if (layout === 8 && e.target.closest(".grab")) {
    py = e.clientY;
    e.target.setPointerCapture(e.pointerId);
  }
});
app.addEventListener("pointerup", (e) => {
  if (px !== null && Math.abs(e.clientX - px) > 50) step(e.clientX < px ? 1 : -1);
  if (py !== null) {
    const dy = e.clientY - py;
    sheetUp = Math.abs(dy) < 8 ? !sheetUp : dy < 0;
    draw();
  }
  px = py = null;
});

// ---- pixel artwork ----
const hex = (s) => {
  s = s.trim().replace("#", "");
  if (s.length === 3) s = [...s].map((c) => c + c).join("");
  const n = parseInt(s.slice(0, 6), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const cssv = (k) => getComputedStyle(root).getPropertyValue(k);
const hash = (x, y, s) => {
  const v = Math.sin(x * 12.9898 + y * 78.233 + s * 37.719) * 43758.5453;
  return v - Math.floor(v);
};
function ramp(stops, t) {
  t = Math.max(0, Math.min(1, t)) * (stops.length - 1);
  const i = Math.min(stops.length - 2, Math.floor(t)),
    f = t - i,
    A = hex(stops[i]),
    B = hex(stops[i + 1]);
  return `rgb(${A.map((v, k) => Math.round(v + (B[k] - v) * f))})`;
}
const pen = (c) => (x, y, w, h, col) => {
  c.fillStyle = col;
  c.fillRect(Math.round(x), Math.round(y), Math.max(1, Math.round(w)), Math.max(1, Math.round(h)));
};
let T = 0,
  belt = 0,
  beltTarget = 0;
function sparks(R, x, y, spread, rise, n, speed) {
  for (let i = 0; i < n; i++) {
    const p = ((T * speed + i * 7.3) % 20) / 20;
    R(x + Math.sin(i * 3.1) * spread * p, y - p * rise, 1, 1, `rgba(255,${190 + (i % 6) * 10},110,${1 - p})`);
  }
}
function skyline(c, W, H, night) {
  const R = pen(c),
    G = H * 0.84;
  const D = night ? "#13131e" : "#1e1a24",
    S = night ? "#262536" : "#362c36",
    E = night ? "#4b4566" : "#8a4d3e",
    HOT = "#ffae42";
  const sky = night ? ["#070b20", "#141c44", "#2c2f62", "#5a4372", "#a65a68"] : ["#35293f", "#6f3f4a", "#c05f3e", "#f2954a", "#ffd27a"];
  for (let y = 0; y < G; y += 2) R(0, y, W, 2, ramp(sky, y / G));
  if (night)
    for (let i = 0; i < (W * H) / 80; i++) {
      const x = hash(i, 1, 2) * W,
        y = hash(i, 3, 4) * G * 0.6;
      R(x, y, 1, 1, (i + (T >> 2)) % 11 ? "#ffffff70" : "#fff");
    }
  const cx = W * 0.66,
    cy = G * 0.46,
    rad = Math.max(5, H * 0.14);
  for (let y = -rad; y <= rad; y++) {
    const w = Math.sqrt(rad * rad - y * y);
    R(cx - w, cy + y, w * 2, 1, night ? "#f3e6c8" : "#ffe39a");
  }
  if (!night) for (let k = 1; k < 4; k++) R(cx - rad * 1.5, cy + rad * 0.3 * k, rad * 3, 1, "#ff9a4a90");
  (night ? ["#3a3458", "#272842", "#1b1c2e"] : ["#9c5241", "#6e3c43", "#4a2e3c"]).forEach((col, j) => {
    for (let x = 0; x < W; x += 2) {
      const y = G * (0.52 + 0.11 * j) + Math.sin(x * 0.05 + j * 2) * H * 0.05 + Math.cos(x * 0.13 + j) * H * 0.03;
      R(x, y, 2, H - y, col);
    }
  });
  const stack = (x, w, top) => {
    R(x, top, w, G - top, D);
    R(x + 1, top, w - 2, G - top, S);
    R(x, top, 1, G - top, E);
    for (let y = top + 4; y < G; y += 7) R(x - 1, y, w + 2, 2, D);
    R(x - 1, top - 2, w + 2, 2, D);
    R(x - 1, top - 2, w + 2, 1, HOT);
    for (let i = 0; i < 7; i++) {
      const p = ((T * 0.6 + i * 6) % 42) / 42,
        s = 2 + p * 7;
      R(x + w / 2 - s / 2 + p * W * 0.07, top - 4 - p * H * 0.4, s, s * 0.8, `rgba(${night ? "95,95,130" : "72,56,66"},${0.6 * (1 - p)})`);
    }
  };
  stack(W * 0.09, 4, G - H * 0.56);
  stack(W * 0.15, 3, G - H * 0.42);
  stack(W * 0.8, 4, G - H * 0.62);
  stack(W * 0.87, 3, G - H * 0.46);
  const ty = G - H * 0.36;
  R(W * 0.2, ty, W * 0.56, 2, D);
  R(W * 0.2, ty + H * 0.07, W * 0.56, 1, D);
  for (let x = W * 0.2; x < W * 0.76; x += 6) {
    R(x, ty, 1, H * 0.07, D);
    for (let k = 0; k < 6; k++) R(x + k, ty + (k * H * 0.07) / 6, 1, 1, D);
  }
  for (let x = W * 0.24; x < W * 0.76; x += W * 0.13) R(x, ty, 2, G - ty, D);
  const shed = (x, w, h) => {
    R(x, G - h, w, h, D);
    R(x + 1, G - h + 1, w - 2, h - 1, S);
    R(x - 1, G - h - 2, w + 2, 2, D);
    R(x - 1, G - h - 2, w + 2, 1, E);
    for (let yy = G - h + 4; yy < G - 3; yy += 6)
      for (let xx = x + 3; xx < x + w - 4; xx += 5) {
        const lit = hash(xx, yy, night ? T >> 3 : 0) > 0.3;
        R(xx, yy, 3, 3, lit ? (night ? "#ffd27a" : "#ff9a40") : "#2a2030");
      }
  };
  shed(W * 0.01, W * 0.2, H * 0.2);
  shed(W * 0.69, W * 0.2, H * 0.19);
  shed(W * 0.84, W * 0.16, H * 0.27);
  const fx = W * 0.5,
    fw = Math.max(10, W * 0.07),
    ft = G - H * 0.62,
    bosh = G - H * 0.3;
  R(fx - fw / 2, ft, fw, G - ft, D);
  R(fx - fw / 2 + 1, ft, fw - 3, G - ft, S);
  R(fx - fw / 2, ft, 1, G - ft, E);
  for (let y = ft + 5; y < bosh; y += 6) R(fx - fw / 2 - 1, y, fw + 2, 2, D);
  for (let y = 0; y < H * 0.2; y++) {
    const w = fw / 2 + y * 0.5;
    R(fx - w, bosh + y, w * 2, 1, D);
    R(fx - w + 1, bosh + y, 2, 1, E);
  }
  R(fx - fw / 2 - 2, ft - 3, fw + 4, 3, D);
  R(fx - fw / 2 - 2, ft - 3, fw + 4, 1, HOT);
  R(fx + fw / 2, ft + 3, W * 0.09, 2, D);
  R(fx + fw / 2 + W * 0.09, ft + 3, 2, H * 0.3, D);
  const fl = running ? 0.75 + 0.25 * Math.sin(T * 0.9) : 0.35 + 0.1 * Math.sin(T * 0.3);
  R(fx - W * 0.09, G - H * 0.1, W * 0.18, H * 0.05, `rgba(255,170,60,${fl})`);
  R(fx - W * 0.05, G - H * 0.09, W * 0.1, H * 0.025, `rgba(255,245,170,${fl})`);
  sparks(R, fx, G - H * 0.1, W * 0.08, H * 0.3, running ? 14 : 4, running ? 1.3 : 0.5);
  R(0, G, W, H - G, "#141219");
  for (let x = 0; x < W; x += 3) R(x, G - hash(x, 1, 0) * 3, 3, 3, "#141219");
}
function tower(c, W, H) {
  const R = pen(c),
    D = "#1b1720",
    S = "#3a2e38",
    E = "#9a553f",
    HOT = "#ffae42",
    G = H * 0.9,
    cx = W * 0.56,
    bw = W * 0.26,
    top = H * 0.2;
  for (let y = 0; y < H; y += 2) R(0, y, W, 2, ramp(["#0d1230", "#2a2a5a", "#6c4470", "#d0684f", "#ffb35a"], y / H));
  for (let i = 0; i < 40; i++) R(hash(i, 5, 1) * W, hash(i, 6, 1) * H * 0.4, 1, 1, (i + (T >> 2)) % 9 ? "#ffffff70" : "#fff");
  R(W * 0.06, H * 0.38, 4, G, "#2a2236");
  R(W * 0.88, H * 0.3, 5, G, "#2a2236");
  for (let i = 0; i < 9; i++) {
    const p = ((T * 0.5 + i * 5) % 45) / 45,
      s = 3 + p * 10;
    R(cx - s / 2 - p * W * 0.35, top - 6 - p * H * 0.18, s, s * 0.7, `rgba(80,70,95,${0.6 * (1 - p)})`);
  }
  R(cx - bw / 2, top, bw, G - top, D);
  R(cx - bw / 2 + 2, top, bw - 5, G - top, S);
  R(cx - bw / 2, top, 2, G - top, E);
  for (let y = top + 4; y < G; y += 7) {
    R(cx - bw / 2 - 1, y, bw + 2, 2, D);
    R(cx - bw / 2 + 2, y, 3, 1, "#e07a3e");
  }
  R(cx - bw / 2 - 3, top - 3, bw + 6, 3, D);
  R(cx - bw / 2 - 3, top - 3, bw + 6, 1, HOT);
  for (let i = 0; i < 6; i++) {
    const h = (2 + hash(i, T, 1) * 6) * (running ? 1 : 0.35);
    R(cx - bw / 2 + 2 + (i * (bw - 4)) / 6, top - 3 - h, 2, h, i % 2 ? "#ffd27a" : "#ff8a3a");
  }
  for (let k = 0; k < W * 0.5; k++) R(cx - bw / 2 - k, top + 6 + k * 1.5, 2, 2, D);
  for (let i = 0; i < 2; i++) {
    const x = W * 0.03 + i * W * 0.17,
      w = W * 0.14,
      t = G - H * 0.28;
    R(x, t, w, G - t, D);
    R(x + 1, t, w - 2, G - t, S);
    R(x + 1, t - 2, w - 2, 2, D);
    R(x + 2, t - 3, w - 4, 1, E);
  }
  R(cx + bw * 0.1 - 2, G - H * 0.2, 5, 3, running ? "#fff1a0" : "#c0602a");
  if (running) for (let y = G - H * 0.19; y < G - H * 0.06; y += 2) R(cx + bw * 0.12 + Math.sin(y + T) * 0.6, y, 2, 2, y % 4 ? "#ffd27a" : "#ff9a3a");
  R(cx - bw * 0.8, G - H * 0.06, bw * 1.9, H * 0.06, D);
  R(cx - bw * 0.7, G - H * 0.06, bw * 1.7, 2, running ? "#ffcf5a" : "#6a3a2a");
  sparks(R, cx + bw * 0.12, G - H * 0.07, W * 0.25, H * 0.15, running ? 12 : 2, 1);
  R(0, G, W, H - G, "#120f16");
}
function crucible(c, W, H) {
  const R = pen(c),
    fl = H * 0.82,
    cx = W * 0.6,
    top = H * 0.32,
    ch = H * 0.38,
    cw = H * 0.52,
    lean = running ? 0.5 : 0;
  R(0, 0, W, H, "#1a1418");
  for (let y = 0; y < fl; y += 5) for (let x = ((y / 5) % 2) * 5 - 5; x < W; x += 10) R(x, y, 9, 4, hash(x, y, 0) > 0.5 ? "#2a1e22" : "#241a1e");
  for (let k = 8; k > 0; k--) R(cx - k * W * 0.05, top - k * H * 0.04, k * W * 0.1, H, `rgba(255,140,50,${(running ? 0.5 : 0.16) / 12})`);
  R(0, fl, W, H - fl, "#0f0c10");
  R(0, fl, W, 1, "#3a2c30");
  R(0, 3, W, 3, "#2e2630");
  R(0, 3, W, 1, "#5a4a50");
  R(cx - 5, 2, 11, 5, "#3a3038");
  R(cx - 5, 2, 11, 1, "#8a6a58");
  for (let y = 7; y < top - 2; y += 3) R(cx, y, 1, 2, "#6a5a60");
  R(cx - cw / 2, top - 3, 1, 3, "#6a5a60");
  R(cx + cw / 2, top - 3, 1, 3, "#6a5a60");
  R(cx - cw / 2, top - 3, cw + 1, 1, "#6a5a60");
  for (let i = 0; i < ch; i++) {
    const w = (cw / 2) * (1 - (i / ch) * 0.3),
      sh = lean * i;
    R(cx - w + sh, top + i, w * 2, 1, "#3a2e38");
    R(cx - w + sh, top + i, 2, 1, "#c06a40");
    R(cx + w - 1 + sh, top + i, 1, 1, "#22191f");
  }
  R(cx - cw / 2 - 1, top, cw + 2, 2, running ? "#ffd27a" : "#c0502a");
  const lip = cx + cw / 2 + 1,
    filled = running ? (T >> 3) % 5 : 2;
  for (let i = 0; i < 4; i++) {
    const x = lip - 5 + i * W * 0.085;
    R(x, fl - 4, W * 0.07, 4, "#2c2430");
    R(x + 1, fl - 4, W * 0.07 - 2, 2, i < filled ? "#ffb84a" : "#4a3430");
  }
  for (let i = 0; i < 3; i++) R(W * 0.08 + i * 7, fl - 3 - (i % 2) * 3, 12, 3, i % 2 ? "#e6a33a" : "#c8873a");
  if (running) {
    for (let y = top + 1; y < fl - 4; y += 2) R(lip + Math.sin(y * 0.5 + T) * 0.7, y, 2, 2, y % 4 ? "#ffe08a" : "#ff9a3a");
    sparks(R, lip, fl - 4, W * 0.06, H * 0.35, 14, 1.4);
  } else sparks(R, cx, top, W * 0.03, H * 0.2, 3, 0.4);
}
function beltScene(c, W, H) {
  const R = pen(c),
    o = Math.round(belt);
  R(0, 0, W, H, "#18161c");
  R(0, 1, W, H - 2, "#2a2630");
  for (let x = -((o % 8) + 8) % 8; x < W; x += 8) R(x, 1, 3, H - 2, "#47404f");
  for (let x = 4; x < W; x += 16) R(x, H - 2, 4, 2, "#6a6070");
}
function ingots(c, W, H) {
  const R = pen(c);
  for (let y = 0; y < H; y += 2) R(0, y, W, 2, ramp(["#2b2026", "#4a2b28", "#7a3a28"], y / H));
  const bar = (x, y) => {
    R(x + 2, y, 12, 2, "#ffe08a");
    R(x, y + 2, 16, 4, "#e6a33a");
    R(x, y + 6, 16, 1, "#9a5a1c");
    R(x + 14, y + 2, 2, 4, "#b8701e");
  };
  [
    [0, 30],
    [16, 30],
    [32, 30],
    [8, 23],
    [24, 23],
    [16, 16],
  ].forEach(([x, y]) => bar(x, y));
  const g = T % 40;
  if (g < 12) R(4 + g * 3, 30 - Math.floor(g / 4) * 7 + 2, 1, 1, "#fff");
  sparks(R, 24, 14, 10, 12, running ? 8 : 2, 0.8);
}
const SCENES = { skyline: (c, W, H) => skyline(c, W, H, false), night: (c, W, H) => skyline(c, W, H, true), tower, crucible, belt: beltScene, ingots };
// Recolor a painted scene into the palette: phosphor screen, blueprint outline or dithered ink stamp.
function post(c, W, H, mode) {
  const d = c.getImageData(0, 0, W, H),
    p = d.data,
    L = new Float32Array(W * H),
    light = root.dataset.palette.endsWith("light");
  for (let k = 0; k < W * H; k++) L[k] = (p[k * 4] * 0.3 + p[k * 4 + 1] * 0.59 + p[k * 4 + 2] * 0.11) / 255;
  const acc = hex(cssv("--gold")),
    ink = hex(cssv("--primary")),
    txt = hex(cssv("--text"));
  const bg = light ? [233, 236, 223] : [5, 6, 5],
    fg = light ? txt : acc.map((v) => Math.min(255, v * 0.8 + 60)),
    bay = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      const k = y * W + x,
        i = k * 4,
        l = L[k];
      let col = fg,
        a = 255;
      if (mode === "crt") {
        const q = (Math.round(l * 4) / 4) * (y % 2 ? 0.72 : 1);
        col = bg.map((b, j) => b + (fg[j] - b) * (0.12 + 0.88 * q));
      }
      if (mode === "blue") {
        const e = Math.abs(l - (x < W - 1 ? L[k + 1] : l)) + Math.abs(l - (y < H - 1 ? L[k + W] : l));
        col = txt;
        a = e > 0.07 ? 230 : l < 0.3 ? ((x + y) % 3 ? 0 : 70) : 0;
      }
      if (mode === "stamp") {
        const b = bay[(y % 4) * 4 + (x % 4)],
          e = Math.abs(l - (x < W - 1 ? L[k + 1] : l)) + Math.abs(l - (y < H - 1 ? L[k + W] : l));
        col = ink;
        a = e > 0.06 || (l < 0.12 && b < 10) || (l < 0.3 && b < 4) || (l < 0.6 && b < 1) ? 235 : 0;
      }
      p[i] = col[0];
      p[i + 1] = col[1];
      p[i + 2] = col[2];
      p[i + 3] = a;
    }
  c.putImageData(d, 0, 0);
}
const SPR = [
  ["..........", "..........", "...ffffff.", "..fdddddfg", ".fdddddddg", "ffffffffgg", "dddddddgg.", "gggggggg..", "..........", ".........."],
  ["....bb....", ".b.bbbb.b.", "..bbbbbb..", ".bbb..bbb.", "bbb....bbb", "bbb....bbb", ".bbb..bbb.", "..bbbbbb..", ".b.bbbb.b.", "....bb...."],
  [".eeeeeeee.", ".eaaaaaee.", ".eeeeeeee.", ".eaaaaeee.", ".eeeeeeee.", ".eaaaaaae.", ".eeeeeeee.", ".eaaaeeee.", ".eeeeeeee.", ".........."],
  ["..........", ".aaaaaaaa.", ".abbbbbba.", ".abbbbbba.", ".aaaddaaa.", ".abbddbba.", ".abbbbbba.", ".abbbbbba.", ".aaaaaaaa.", ".........."],
  ["...aaaa...", "...acca...", "...acca...", "..aacbaa..", ".abbbbbba.", ".adddddda.", ".adfdddda.", ".adddddda.", "..aaaaaa..", ".........."],
  [".aaaaaaaa.", "..abbbba..", "..addda...", "...adda...", "....aa....", "....aa....", "...abba...", "..abddba..", "..adddda..", ".aaaaaaaa."],
];
const SC = { a: "#2a2230", b: "#8a8f9c", c: "#e6e9ef", d: "#ffb040", e: "#e8dcc0", f: "#ffe08a", g: "#b86b1c" };
function paint() {
  $$("canvas[data-scene]").forEach((cv) => {
    const c = cv.getContext("2d"),
      [s, f] = cv.dataset.scene.split(":");
    c.clearRect(0, 0, cv.width, cv.height);
    SCENES[s](c, cv.width, cv.height);
    if (f) post(c, cv.width, cv.height, f);
  });
  $$("canvas[data-sprite]").forEach((cv) => {
    if (cv.dataset.done) return;
    const R = pen(cv.getContext("2d"));
    SPR[cv.dataset.sprite].forEach((r, y) => [...r].forEach((ch, x) => ch !== "." && R(x, y, 1, 1, SC[ch])));
    cv.dataset.done = 1;
  });
}
let last = 0;
(function loop(t) {
  if (t - last > 110) {
    last = t;
    T++;
    belt += (beltTarget - belt) * 0.3 + (running ? 1.5 : 0.3);
    beltTarget += running ? 1.5 : 0.3;
    if ($("canvas[data-scene]").length) paint();
  }
  requestAnimationFrame(loop);
})(0);
setInterval(() => {
  if (!running) return;
  $$("[data-clock]").forEach((e) => (e.textContent = elapsed()));
  if (Math.random() < 0.35) {
    logs.push("[" + now() + "] " + chatter[Math.floor(Math.random() * chatter.length)]);
    const pre = $("pre[data-log]");
    if (pre) {
      pre.textContent = logs.slice(-12).join("\n");
      pre.scrollTop = pre.scrollHeight;
    }
  }
}, 1000);
draw();

// Entry points for the gallery's inline HTML handlers.
Object.assign(window, { done, closePanel, toggleFav, launch, backupNow, folder, restore, updatePack, manage, rename });
