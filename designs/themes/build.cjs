// node designs/themes/build.cjs
const fs = require("node:fs"),
  path = require("node:path"),
  assert = require("node:assert/strict");
const models = ["astra", "opus", "neon", "deepseek"].filter((model) => fs.existsSync(path.join(__dirname, model + ".json")));
assert(models.length, "No theme packs found");
const read = (name) => fs.readFileSync(path.join(__dirname, name), "utf8").replace(/^\uFEFF/, "");
const names = new Set();
const keys =
  "background foreground card card_foreground popover popover_foreground primary primary_foreground secondary secondary_foreground muted muted_foreground accent accent_foreground destructive destructive_foreground border input ring".split(
    " ",
  );
const luminance = (hex) =>
  hex
    .slice(1)
    .match(/../g)
    .map((x) => parseInt(x, 16) / 255)
    .map((x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4))
    .reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i], 0);
const data = models.flatMap((model) => {
  const designs = JSON.parse(read(model + ".json"));
  assert.equal(designs.length, 5, model);
  for (const theme of designs) {
    assert(theme.id.startsWith(model + "-") && !names.has(theme.id), theme.id);
    names.add(theme.id);
    assert(theme.name && theme.description && !theme.builtin && ["grid", "none"].includes(theme.background_effect), theme.id);
    for (const mode of ["dark", "light"]) {
      const t = theme[mode];
      for (const key of keys) assert.match(t[key], /^#[0-9a-f]{6}$/i, theme.id + " " + key);
      assert.match(t.radius, /^\d+(\.\d+)?(rem|px)$/);
      for (const base of ["background", "card", "primary", "popover", "secondary", "destructive", "accent", "muted"]) {
        const text = base === "background" ? "foreground" : base + "_foreground";
        const a = luminance(t[text]),
          b = luminance(t[base]);
        const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
        if (ratio < 4.5) console.warn(theme.id, mode, base, ratio.toFixed(2));
      }
    }
  }
  return designs;
});
const scenes = ["dawn", "dusk", "night", "eclipse"];
const images = scenes.map((x, i) => "<img " + (i ? "hidden" : "") + ' alt="" src="@assets/' + x + '.jpg">').join("");
const slots = ["Info", "Settings", "Logs", "Files", "Add-ons", "Backups"]
  .map(
    (name, i) =>
      '<div class="slot ' + (i ? "" : "active") + '"><img alt="" src="@assets/hotbar-' + name.toLowerCase().replace("-", "") + '.png">' + name + "</div>",
  )
  .join("");
const rows = ["Overworld Foundry", "Steam Age Hardcore", "Nightly Test Bench", "Modernity Sandbox", "Sky Factory", "Creative Laboratory"]
  .map(
    (name, i) =>
      (i === 2 ? '<div style="margin:1.3cqw 0 .3cqw"><small>⌄　 TESTING & CREATIVE　 04</small></div>' : "") +
      '<div class="row ' +
      (i ? "" : "active") +
      '"><img alt="" src="@assets/' +
      scenes[[1, 0, 2, 3, 2, 0][i]] +
      '.jpg"><div><strong>' +
      name +
      "</strong><small>2.9.0　·　" +
      [6.4, 4.8, 5.2, 3.1, 2.7, 4.2][i] +
      " GB</small></div><kbd>" +
      (i + 1) +
      "</kbd></div>",
  )
  .join("");
const html = read("lab.template.html")
  .replace("@data", () => JSON.stringify(data).replaceAll("<", "\\u003c"))
  .replace("@images", images)
  .replace("@rows", rows)
  .replace("@slots", slots)
  .replaceAll("@assets", "../../apps/launcher/crates/app/assets");
const icon = (_, name) =>
  read("../../apps/launcher/crates/app/assets/icons/" + name + ".svg")
    .trim()
    .replace('stroke="black"', 'stroke="currentColor"');
fs.writeFileSync(path.join(__dirname, "index.html"), html.replace(/@icon\(([a-z-]+)\)/g, icon));
console.log("Built", data.length, "themes");
