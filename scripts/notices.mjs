import { readFile } from "node:fs/promises";
import path from "node:path";

const LINE = `\n\n${"=".repeat(72)}\n\n`;

/** The licences of what ends up in the launcher. `toolchain` is the folder Blood is installed in. */
export async function collectNotices(toolchain, app) {
  const read = (folder, name) => readFile(path.join(folder, name), "utf8");
  return [
    "Industrialis Launcher third-party notices",
    `Blood runtime and standard library\nSource: https://github.com/anomalyco/blood\n\n${await read(toolchain, "LICENSE")}`,
    await read(toolchain, "THIRD-PARTY-NOTICES.md"),
    `BloodUI\nSource: https://github.com/Mail-0/BloodUI\nNo standalone license file is supplied by the project.\n\nIts Unicode tables:\n\n${await read(toolchain, "UNICODE-LICENSE.txt")}`,
    `GTNH Tweaks\nSource: https://github.com/creativitRy/gtnh-tweaks\n\n${await read(app, "assets/LICENSE-GTNH-TWEAKS")}`,
    `Lucide SVG artwork\nSource: https://github.com/lucide-icons/lucide\n\n${await read(app, "assets/LICENSE-LUCIDE")}`,
  ].join(LINE);
}
