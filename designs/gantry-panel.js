// Extend the original inspector in its own frame so the ten Opus studies stay intact.
const baseline = V[8],
  renderSheet = draw;
let variation = Number(qs.get("variation")) || 0;
title = qs.get("instance") || title;
const disk = qs.get("disk") || "6.4";
const scenes = ["", "skyline", "night", "skyline", "tower", "dawn", "skyline", "night", "dusk", "eclipse", "night", "dawn"];
function artwork(v) {
  const scene = scenes[v];
  if ([5, 8, 9, 11].includes(v)) return '<img class="bg art landscape" alt="" src="../apps/launcher/crates/app/assets/' + scene + '.jpg">';
  return P.art(scene, v === 4 ? 90 : 160, v === 4 ? 146 : 152, "bg");
}
function actions() {
  return '<div class="cta">' + P.play() + P.manage() + "</div>";
}
function quickFacts() {
  const fields = [
    ["Played", "142 h"],
    ["Disk", disk + " GB"],
    ["Memory", ram / 1024 + " GB"],
    ["Runtime", "Java " + java],
  ];
  return '<div class="facts">' + fields.map(([k, v]) => "<div><small>" + k + "</small><strong>" + v + "</strong></div>").join("") + "</div>";
}
function sheetContent(v, e) {
  if (sheetUp || tab !== "Info") return P.body(e);
  if (v === 1 || v === 3 || v === 8) return quickFacts() + btn(icon("up") + (latest() ? "Up to date" : "Update to 2.9.3"), "updatePack()", "quickUpdate");
  if (v === 6)
    return (
      '<div class="slots">' + tabs.map((k, i) => '<button onclick="openTab(' + i + ')">' + P.sprite(i) + "<span>" + k + "</span></button>").join("") + "</div>"
    );
  if (v === 10)
    return (
      '<button class="peek" onclick="openTab(0)">' +
      icon("info") +
      "Instance details <span>" +
      ram / 1024 +
      " GB RAM &nbsp; · &nbsp; Java " +
      java +
      "</span>" +
      icon("up") +
      "</button>"
    );
  return P.body(e);
}
function openTab(i) {
  sheetUp = true;
  go(tabs[i]);
}
function hotbar() {
  return (
    '<nav class="slots" aria-label="Instance sections">' +
    tabs.map((k, i) => '<button aria-current="' + (k === tab) + '" onclick="go(tabs[' + i + '])">' + P.sprite(i) + "<span>" + k + "</span></button>").join("") +
    "</nav>"
  );
}
V[8] = (e) => {
  const v = variation;
  if (!v) return baseline(e);
  const buttons = actions();
  const dock = v === 5 || v === 11;
  const inSheet = dock || [3, 6, 8].includes(v);
  const nav = v === 11 ? hotbar() : !sheetUp && [6, 10].includes(v) ? "" : P.tabs(v === 4 ? "rail" : "chips", [4, 5, 7].includes(v));
  const status = running
    ? "Session <b data-clock>" + elapsed() + "</b>"
    : "142 h played &nbsp; · &nbsp; Last played " + (logs.length > 3 ? "just now" : "yesterday");
  const hero = '<div class="hero">' + P.ed() + P.h1() + "<p>" + status + "</p>" + (!inSheet ? buttons : "") + "</div>";
  const mini = v === 11 ? esc(title) : P.play();
  const header = "<header>" + P.pill() + '<span class="mini">' + mini + "</span>" + P.tools() + "</header>";
  const grip = '<button class="grab" aria-expanded="' + sheetUp + '" aria-label="' + (sheetUp ? "Collapse" : "Expand") + ' details"></button>';
  const contents = '<div class="work">' + nav + "<main>" + sheetContent(v, e) + "</main></div>";
  return (
    artwork(v) +
    '<div class="shade"></div>' +
    header +
    hero +
    '<section class="sheet ' +
    (sheetUp ? "up" : "") +
    '">' +
    grip +
    (inSheet && !sheetUp && !dock ? buttons : "") +
    contents +
    (dock && (!sheetUp || v === 11) ? buttons : "") +
    "</section>"
  );
};
draw = function () {
  root.dataset.v = variation;
  renderSheet();
  const size = $(".stats div:nth-child(2) strong");
  if (size) size.textContent = disk + " GB";
  const active = $("nav [aria-current=true]");
  if (active) active.parentElement.scrollLeft = Math.max(0, active.offsetLeft - active.parentElement.clientWidth + active.offsetWidth + 16);
  parent.postMessage({ gantry: true, title, version, running, favorite, java, ram }, "*");
};
addEventListener("message", (e) => {
  if (e.source !== parent || !Number.isInteger(e.data?.variant)) return;
  variation = e.data.variant;
  $("#toast").hidden = true;
  modal.close();
  sheetUp = false;
  tab = variation === 7 ? "Logs" : "Info";
  lastTab = tab;
  draw();
});
app.addEventListener("change", () => parent.postMessage({ gantry: true, title, version, running, favorite, java, ram }, "*"));
addEventListener("keydown", (e) => {
  if (modal.open || e.target.closest("select,input,textarea")) return;
  if (variation === 11 && /^[1-6]$/.test(e.key)) go(tabs[Number(e.key) - 1]);
  if (e.target.closest(".grab") && ["Enter", " "].includes(e.key)) {
    e.preventDefault();
    sheetUp = !sheetUp;
    draw();
    $(".grab").focus();
  }
  if (["ArrowRight", "ArrowLeft"].includes(e.key)) parent.postMessage({ direction: e.key === "ArrowRight" ? 1 : -1 }, "*");
});
if (variation === 7) tab = "Logs";
draw();

// Entry points for the gallery's inline HTML handlers.
Object.assign(window, { openTab });
