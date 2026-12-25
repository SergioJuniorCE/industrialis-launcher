import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm, utimes, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { resolveApiToken } from "./auth.js";
import { getConfig } from "./config.js";
import type { RuntimePaths } from "./paths.js";
import { getServiceState, isPidAlive, probeUrl, startDaemon, stopAll } from "./process-manager.js";

const cleanups: Array<() => unknown> = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

async function temporaryDirectory(): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), "industrialis-process-"));
  cleanups.push(() => rm(directory, { recursive: true, force: true }));
  return directory;
}

async function freePort(): Promise<number> {
  const server = createServer().listen(0, "127.0.0.1");
  await once(server, "listening");
  const { port } = server.address() as { port: number };
  server.close();
  await once(server, "close");
  return port;
}

/** A daemon that answers with its own PID, or exits when the port is taken. */
async function runtimePaths(): Promise<RuntimePaths> {
  const runDir = await temporaryDirectory();
  const port = await freePort();
  const cliEntry = join(runDir, "cli.mjs");
  await writeFile(
    cliEntry,
    `import { createServer } from "node:http";
     createServer((_, response) => response.end(String(process.pid))).on("error", () => process.exit(1)).listen(${port}, "127.0.0.1");`,
  );
  cleanups.push(() => stopAll(runDir));
  return { runDir, dataDir: runDir, cliEntry, apiUrl: `http://127.0.0.1:${port}` } as RuntimePaths;
}

function unrelatedProcess(): number {
  const child = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { stdio: "ignore" });
  cleanups.push(() => child.kill("SIGKILL"));
  return child.pid!;
}

// Starting a daemon may take 15 seconds, and Windows needs a PowerShell for each identity.
describe("service processes", { timeout: 30_000 }, () => {
  it.each([
    { file: "from this version", identity: "another-boot:1\n", age: 0 },
    { file: "from an older version, written before the last boot", identity: "", age: 20 * 365 * 24 * 3600 },
  ])("does not kill a program that reused the PID in a file $file", async ({ identity, age }) => {
    const paths = await runtimePaths();
    const pid = unrelatedProcess();
    const pidFile = join(paths.runDir, "daemon.pid");
    await writeFile(pidFile, `${pid}\n${identity}`);
    const writtenAt = Date.now() / 1000 - age;
    await utimes(pidFile, writtenAt, writtenAt);

    expect((await getServiceState(paths.runDir, "daemon")).running).toBe(false);
    const daemon = await startDaemon(paths);
    expect(daemon.running).toBe(true);
    expect(daemon.pid).not.toBe(pid);
    await stopAll(paths.runDir);
    expect(isPidAlive(pid)).toBe(true);
  });

  it("still stops a daemon started by an older version", async () => {
    const paths = await runtimePaths();
    const { pid } = await startDaemon(paths);
    await writeFile(join(paths.runDir, "daemon.pid"), `${pid}\n`);
    await stopAll(paths.runDir);
    expect(await probeUrl(paths.apiUrl)).toBe(false);
  });

  it("tracks the live daemon when two commands start it at once", async () => {
    const paths = await runtimePaths();
    const [first, second] = await Promise.all([startDaemon(paths), startDaemon(paths)]);
    const answering = Number(await (await fetch(paths.apiUrl)).text());
    expect([first.pid, second.pid]).toEqual([answering, answering]);
    await stopAll(paths.runDir);
    expect(await probeUrl(paths.apiUrl)).toBe(false);
  });

  it("takes over the lock of a command that died", async () => {
    const paths = await runtimePaths();
    await writeFile(join(paths.runDir, "services.lock"), `${unrelatedProcess()}\nanother-boot:1\n`);
    await expect(startDaemon(paths)).resolves.toMatchObject({ running: true });
  });
});

describe("resolveApiToken", () => {
  it("gives every process the same token when they create it at once", async () => {
    const dataDir = await temporaryDirectory();
    const config = { ...getConfig({ dataDir }), apiToken: undefined };
    const tokens = await Promise.all(Array.from({ length: 8 }, () => resolveApiToken(config)));
    const saved = (await readFile(join(dataDir, ".api-token"), "utf8")).trim();
    expect(saved).toMatch(/^[0-9a-f]{64}$/);
    expect(new Set(tokens)).toEqual(new Set([saved]));
  });
});
