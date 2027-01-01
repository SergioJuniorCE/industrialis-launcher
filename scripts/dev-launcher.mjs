// Builds the launcher in development mode and opens it, unless --build-only is given. Other arguments go to the launcher.
import { spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const app = fileURLToPath(new URL("../apps/launcher/", import.meta.url));
const program = path.join(app, "target/dev", process.platform === "win32" ? "industrialis.exe" : "industrialis");
mkdirSync(path.dirname(program), { recursive: true });

function run(command, args, options) {
  const result = spawnSync(command, args, { stdio: "inherit", ...options });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
const blood = path.join(app, "blood");
run("blood", ["pkg", "fetch"], { cwd: blood });
run("blood", ["build", "--dev", "industrialis.app.main", "-o", program], { cwd: blood });
const args = process.argv.slice(2);
if (!args.includes("--build-only")) run(program, args, { env: { INDUSTRIALIS_ASSETS_DIR: path.join(app, "assets"), ...process.env } });
