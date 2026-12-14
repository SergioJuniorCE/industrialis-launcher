// Each layout uses the same sample instance, dialogs, and launch lifecycle.
function arrange(page) {
  const home = page === "Info" && !running;
  document.body.classList.toggle("overview", home);
  $("#manage").title = "Manage instance";
  if (design === "switchyard" && home) {
    $("nav").hidden = true;
  } else $("nav").hidden = false;
  if (design === "panorama") {
    $("header .session")?.remove();
    if (home)
      $("header").insertAdjacentHTML(
        "beforeend",
        '<div class="session">142 hours played &nbsp; · &nbsp; ' + (logs.length > 3 ? "Played just now" : "Last played yesterday") + "</div>",
      );
  }
}
function overview({ time, space, history, memory, bars, update, last, paths }) {
  const jump = (name, contents, cls = "") => btn(contents, "draw('" + name + "')", cls);
  const symbol = (i) => '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="' + paths[i] + '"/></svg>';
  const go = icon("next");
  const on = mods.filter((m) => m[1]).length;
  const enabled = on + " of " + mods.length + " enabled";
  const disk = btn(icon("folder") + "<span>Storage<small>6.4 GB on disk</small></span>" + go, "storage()", "quick");
  const backup = btn(icon("history") + "Back up now", "backups.unshift('Manual · just now');draw();toast('Snapshot created')", "backup");
  const section = (label, action) => '<div class="section"><b>' + label + "</b>" + action + "</div>";
  const stat = (label, value, action) => btn("<small>" + label + "</small><b>" + value + "</b>", action, "stat");
  const stats =
    '<div class="figures">' +
    stat("Time played", "142 h", "activity()") +
    stat("Storage", "6.4 GB", "storage()") +
    stat("Memory", ram + " MB", "draw('Settings')") +
    "</div>";
  const marks = '<span class="bars">' + bars + "</span>";
  switch (design) {
    case "panorama":
      return section("GT New Horizons", update) + '<div class="pairlist">' + memory + disk + "</div>" + history;
    case "gauge": {
      const dial = (name, value, ratio, fn) =>
        btn('<span class="dial" style="--angle:' + ratio + 'turn"><b>' + value + "</b></span><span>" + name + "</span>", fn, "instrument");
      return (
        '<div class="gauges">' +
        dial("RAM limit", ram + " MB", ram / 16384, "draw('Settings')") +
        dial("Add-ons", on + " / " + mods.length, on / mods.length, "draw('Add-ons')") +
        dial("Mods on disk", "2.4 GB", 2.4 / 6.4, "storage()") +
        "</div>" +
        section("Recent activity", update) +
        btn("<span>" + time + "<small>All time</small></span>" + marks, "activity()", "chart") +
        '<div class="dates"><span>Java ' +
        java +
        "</span><span>6.4 GB on disk</span><span>Played " +
        last.toLowerCase() +
        "</span></div>" +
        history
      );
    }
    case "ledger": {
      const event = (i, name, detail, dest) => jump(dest, symbol(i) + "<span>" + name + "<small>" + detail + "</small></span>" + go, "event");
      return (
        section("Session history", backup) +
        '<div class="timeline">' +
        event(2, logs.length > 3 ? "Game stopped" : "Survival session", last + " · View console output", "Logs") +
        event(5, "Snapshot saved", backups[0], "Backups") +
        event(4, "Add-ons checked", enabled, "Add-ons") +
        "</div>" +
        '<div class="section"><span>GTNH ' +
        version +
        "</span>" +
        update +
        "</div>" +
        stats
      );
    }
    case "switchyard": {
      const cards = ["", "Java " + java + " · " + ram + " MB", "Last session", "6.4 GB on disk", enabled, backups.length + " snapshots"];
      return (
        '<div class="tiles">' +
        tabs
          .slice(1)
          .map((name, j) => jump(name, symbol(j + 1) + "<b>" + name + "</b><small>" + cards[j + 1] + "</small>", "tile"))
          .join("") +
        btn(icon("history") + "<b>Play history</b><small>142 hours</small>", "activity()", "tile") +
        "</div>" +
        section("GTNH " + version, update) +
        history
      );
    }
    case "pocket":
      return (
        '<div class="digest">' +
        btn("<small>Time played</small>" + time + marks, "activity()", "mini") +
        btn("<small>Disk usage</small>" + space + '<span class="track"></span>', "storage()", "mini") +
        "</div>" +
        section("GTNH " + version, update) +
        memory +
        jump("Add-ons", symbol(4) + "<span>Add-ons<small>" + enabled + "</small></span>" + go, "quick") +
        history
      );
  }
}

// Entry points for the gallery's inline HTML handlers.
Object.assign(window, { arrange, overview });
