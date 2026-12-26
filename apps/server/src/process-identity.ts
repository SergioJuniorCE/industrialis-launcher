import { execFile } from "node:child_process";
import { readFile } from "node:fs/promises";
import { promisify } from "node:util";

const run = promisify(execFile);

/** Our own never changes, and asking Windows for it starts a PowerShell. */
let ownIdentity: string | null = null;

/**
 * Identifies one run of a process, so a recycled PID is not mistaken for the
 * process that used to have it. Null when the process is gone or the platform
 * cannot tell.
 */
export async function processIdentity(pid: number): Promise<string | null> {
  if (pid !== process.pid) return readIdentity(pid);
  return (ownIdentity ??= await readIdentity(pid));
}

async function readIdentity(pid: number): Promise<string | null> {
  try {
    if (process.platform === "linux") {
      const [stat, bootId] = await Promise.all([readFile(`/proc/${pid}/stat`, "utf8"), readFile("/proc/sys/kernel/random/boot_id", "utf8")]);
      // The command name may contain spaces and parentheses; fields are counted after it.
      const startTicks = stat.slice(stat.lastIndexOf(")") + 2).split(" ")[19];
      return startTicks ? `${bootId.trim()}:${startTicks}` : null;
    }
    // Without its module named, PowerShell may look through every installed one first, for 20 seconds or more.
    const { stdout } =
      process.platform === "win32"
        ? await run("powershell.exe", ["-NoProfile", "-Command", `(Microsoft.PowerShell.Management\\Get-Process -Id ${pid}).StartTime.ToFileTimeUtc()`], { windowsHide: true })
        : await run("ps", ["-o", "lstart=", "-p", String(pid)], { env: { ...process.env, LC_ALL: "C" } });
    return stdout.trim() || null;
  } catch {
    return null;
  }
}
