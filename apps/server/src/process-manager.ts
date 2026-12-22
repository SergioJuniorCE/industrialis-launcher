import { spawn, type ChildProcess } from "node:child_process";
import { openSync } from "node:fs";
import { mkdir, readFile, rename, stat, unlink, writeFile } from "node:fs/promises";
import { uptime } from "node:os";
import { join } from "node:path";
import { createExclusively } from "./exclusive-file.js";
import type { RuntimePaths } from "./paths.js";
import { processIdentity } from "./process-identity.js";

export type ManagedService = "daemon" | "dashboard";

export interface ServiceState {
  name: ManagedService;
  pid: number | null;
  running: boolean;
  logPath: string;
  pidPath: string;
}

function pidPath(runDir: string, name: ManagedService): string {
  return join(runDir, `${name}.pid`);
}

function logPath(runDir: string, name: ManagedService): string {
  return join(runDir, `${name}.log`);
}

export async function ensureRunDir(runDir: string): Promise<void> {
  await mkdir(runDir, { recursive: true });
}

interface ProcessRecord {
  pid: number;
  /** Null in files written by older versions, or where the platform cannot tell. */
  identity: string | null;
}

/** A record is the PID on the first line and the process identity on the second. */
async function readRecord(path: string): Promise<ProcessRecord | null> {
  try {
    const [pidLine = "", identity = ""] = (await readFile(path, "utf8")).split("\n");
    const pid = Number(pidLine);
    return Number.isInteger(pid) && pid > 0 ? { pid, identity: identity.trim() || null } : null;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return null;
    throw error;
  }
}

async function formatRecord(pid: number): Promise<string> {
  return `${pid}\n${(await processIdentity(pid)) ?? ""}\n`;
}

/** A live PID is not enough: it may belong to another program since a crash or reboot. */
async function isRecordAlive(path: string, record: ProcessRecord): Promise<boolean> {
  if (!isPidAlive(record.pid)) return false;
  if (record.identity) return record.identity === (await processIdentity(record.pid));
  const writtenAt = (await stat(path).catch(() => null))?.mtimeMs ?? 0;
  return writtenAt >= Date.now() - uptime() * 1000;
}

export async function readPid(runDir: string, name: ManagedService): Promise<number | null> {
  return (await readRecord(pidPath(runDir, name)))?.pid ?? null;
}

export function isPidAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

export async function getServiceState(runDir: string, name: ManagedService): Promise<ServiceState> {
  // Read only: removing a stale file here could remove one that another command has just written.
  const record = await readRecord(pidPath(runDir, name));
  const running = record !== null && (await isRecordAlive(pidPath(runDir, name), record));
  return {
    name,
    pid: running ? record.pid : null,
    running,
    logPath: logPath(runDir, name),
    pidPath: pidPath(runDir, name),
  };
}

async function writePid(runDir: string, name: ManagedService, pid: number): Promise<void> {
  await writeFile(pidPath(runDir, name), await formatRecord(pid), { encoding: "utf8", mode: 0o600 });
}

async function clearPid(runDir: string, name: ManagedService): Promise<void> {
  try {
    await unlink(pidPath(runDir, name));
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
  }
}

async function waitFor(
  predicate: () => Promise<boolean>,
  timeoutMs: number,
  intervalMs = 250,
): Promise<boolean> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await predicate()) return true;
    await new Promise((resolve) => setTimeout(resolve, intervalMs));
  }
  return predicate();
}

export async function probeUrl(url: string): Promise<boolean> {
  try {
    const response = await fetch(url, { signal: AbortSignal.timeout(1500) });
    return response.ok;
  } catch {
    return false;
  }
}

const RUN_LOCK_TIMEOUT_MS = 90_000;

/** Lets one command at a time start or stop services, so the PID files always name the live processes. */
async function withRunLock<T>(runDir: string, operation: () => Promise<T>): Promise<T> {
  await ensureRunDir(runDir);
  const lockPath = join(runDir, "services.lock");
  const own = await formatRecord(process.pid);
  const deadline = Date.now() + RUN_LOCK_TIMEOUT_MS;
  while (!(await createExclusively(lockPath, own))) {
    const holder = await readRecord(lockPath);
    if (holder && !(await isRecordAlive(lockPath, holder))) {
      // Renaming lets only one waiter clear the lock of a command that died.
      const abandoned = `${lockPath}.${process.pid}.stale`;
      await rename(lockPath, abandoned)
        .then(() => unlink(abandoned))
        .catch(() => undefined);
      continue;
    }
    if (Date.now() >= deadline) throw new Error(`Another industrialis command (pid ${holder?.pid ?? "unknown"}) is still starting or stopping services`);
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  try {
    return await operation();
  } finally {
    await unlink(lockPath);
  }
}

async function startDetached(
  name: ManagedService,
  runDir: string,
  command: string,
  args: string[],
  env: NodeJS.ProcessEnv,
): Promise<ChildProcess> {
  await ensureRunDir(runDir);
  // Keep the fd open for the lifetime of the detached child.
  const logFd = openSync(logPath(runDir, name), "a");
  const child = spawn(command, args, {
    detached: true,
    stdio: ["ignore", logFd, logFd],
    env,
    windowsHide: true,
  });
  child.unref();
  if (child.pid == null) throw new Error(`Failed to start ${name}`);
  await writePid(runDir, name, child.pid);
  return child;
}

export function startDaemon(paths: RuntimePaths): Promise<ServiceState> {
  return withRunLock(paths.runDir, () => startDaemonLocked(paths));
}

async function startDaemonLocked(paths: RuntimePaths): Promise<ServiceState> {
  const existing = await getServiceState(paths.runDir, "daemon");
  if (existing.running && (await probeUrl(`${paths.apiUrl}/health`))) return existing;

  if (existing.running) {
    await stopService(paths.runDir, "daemon");
  }

  await startDetached("daemon", paths.runDir, process.execPath, [paths.cliEntry, "daemon"], {
    ...process.env,
    INDUSTRIALIS_HOST: process.env.INDUSTRIALIS_HOST ?? "127.0.0.1",
    INDUSTRIALIS_PORT: process.env.INDUSTRIALIS_PORT ?? "4310",
    INDUSTRIALIS_SERVER_DATA: paths.dataDir,
  });

  const ready = await waitFor(() => probeUrl(`${paths.apiUrl}/health`), 15_000);
  if (!ready) {
    throw new Error(
      `Daemon started but did not become healthy at ${paths.apiUrl}/health. Check ${logPath(paths.runDir, "daemon")}.`,
    );
  }
  return getServiceState(paths.runDir, "daemon");
}

export function startDashboard(paths: RuntimePaths): Promise<ServiceState> {
  return withRunLock(paths.runDir, () => startDashboardLocked(paths));
}

async function startDashboardLocked(paths: RuntimePaths): Promise<ServiceState> {
  const existing = await getServiceState(paths.runDir, "dashboard");
  if (existing.running && (await probeUrl(paths.dashboardUrl))) return existing;

  if (existing.running) {
    await stopService(paths.runDir, "dashboard");
  }

  if (!paths.dashboardEntry) {
    throw new Error(
      "Dashboard build not found. Set INDUSTRIALIS_DASHBOARD_DIR or install a release that includes the dashboard.",
    );
  }

  await startDetached("dashboard", paths.runDir, process.execPath, [paths.dashboardEntry], {
    ...process.env,
    HOST: paths.dashboardHost,
    PORT: String(paths.dashboardPort),
    INDUSTRIALIS_API_URL: paths.apiUrl,
    INDUSTRIALIS_SERVER_DATA: paths.dataDir,
  });

  const ready = await waitFor(() => probeUrl(paths.dashboardUrl), 20_000);
  if (!ready) {
    throw new Error(
      `Dashboard started but did not become ready at ${paths.dashboardUrl}. Check ${logPath(paths.runDir, "dashboard")}.`,
    );
  }
  return getServiceState(paths.runDir, "dashboard");
}

async function stopService(runDir: string, name: ManagedService): Promise<ServiceState> {
  const state = await getServiceState(runDir, name);
  if (!state.running || state.pid == null) {
    await clearPid(runDir, name);
    return { ...state, running: false, pid: null };
  }

  const pid = state.pid;
  try {
    process.kill(pid, "SIGTERM");
  } catch {
    await clearPid(runDir, name);
    return { ...state, running: false, pid: null };
  }

  const stopped = await waitFor(async () => !(await getServiceState(runDir, name)).running, 10_000);
  if (!stopped) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // already gone
    }
  }
  await clearPid(runDir, name);
  return { name, pid: null, running: false, logPath: state.logPath, pidPath: state.pidPath };
}

export async function stopAll(runDir: string): Promise<ServiceState[]> {
  return withRunLock(runDir, async () => {
    const dashboard = await stopService(runDir, "dashboard");
    const daemon = await stopService(runDir, "daemon");
    return [dashboard, daemon];
  });
}
