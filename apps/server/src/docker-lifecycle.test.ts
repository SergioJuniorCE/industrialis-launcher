import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type Docker from "dockerode";
import { afterEach, describe, expect, it, vi } from "vitest";
import { getConfig } from "./config.js";
import { DockerServerManager } from "./docker.js";
import type { StoredServer } from "./registry.js";

interface FakeContainer {
  id: string;
  name: string;
  labels: Record<string, string>;
  port: string | undefined;
  script: string;
  state: "created" | "running" | "exited";
  startedAt: string;
  log: string[];
}

const dockerError = (statusCode: number, message: string) => Object.assign(new Error(message), { statusCode });

/** One Docker Engine that enforces names and ports, and outlives the daemons that connect to it. */
class FakeEngine {
  readonly containers = new Map<string, FakeContainer>();
  readonly scripts: string[] = [];
  failing = false;
  minecraftStarts = true;
  failScript: string | null = null;
  failForcedRemoval = false;
  beforeInspect: (id: string) => Promise<void> | void = () => undefined;
  beforePull: Promise<void> | null = null;
  private created = 0;

  get servers(): FakeContainer[] {
    return [...this.containers.values()].filter((container) => !container.labels["dev.industrialis.operation"]);
  }

  reportReady(container: FakeContainer): void {
    container.log.push(`${new Date().toISOString()} [Server thread/INFO]: Done (1.0s)! For help, type "help" or "?"`);
  }

  /** `exit` makes the daemon using this connection stop at its next Docker call. */
  connect(): { docker: Docker; exit: () => void } {
    let exited = false;
    const call = async <T>(operation: () => T | Promise<T>): Promise<T> => {
      if (exited) return new Promise<T>(() => undefined);
      if (this.failing) throw dockerError(500, "Docker had a temporary problem");
      return operation();
    };
    const find = (id: string) => {
      const container = this.containers.get(id);
      if (!container) throw dockerError(404, `No such container: ${id}`);
      return container;
    };
    const assertNameFree = (name: string) => {
      if ([...this.containers.values()].some((container) => container.name === name)) throw dockerError(409, `Conflict. The name ${name} is already in use`);
    };
    const getContainer = (id: string) => ({
      id,
      inspect: async () => {
        await this.beforeInspect(id);
        return call(() => {
          const { name, state, startedAt } = find(id);
          return {
            Name: `/${name}`,
            State: { Running: state === "running", Restarting: false, Status: state, StartedAt: startedAt, ExitCode: 0, OOMKilled: false },
          };
        });
      },
      start: () =>
        call(() => {
          const container = find(id);
          if (this.servers.some((other) => other.id !== id && other.state === "running" && other.port === container.port)) {
            throw dockerError(500, "port is already allocated");
          }
          container.state = "running";
          container.startedAt = new Date().toISOString();
          if (!container.script && this.minecraftStarts) this.reportReady(container);
        }),
      stop: () =>
        call(() => {
          find(id).state = "exited";
        }),
      wait: () =>
        call(() => {
          const container = find(id);
          container.state = "exited";
          return { StatusCode: this.failScript && container.script.includes(this.failScript) ? 1 : 0 };
        }),
      rename: ({ name }: { name: string }) =>
        call(() => {
          const container = find(id);
          assertNameFree(name);
          container.name = name;
        }),
      remove: (options?: { force?: boolean }) =>
        call(() => {
          const container = find(id);
          if (options?.force && !container.script && this.failForcedRemoval) throw dockerError(500, "device or resource busy");
          if (container.state === "running" && !options?.force) throw dockerError(409, "container is running");
          this.containers.delete(id);
        }),
      logs: ({ tail }: { tail?: number }) => call(() => Buffer.from((tail ? find(id).log.slice(-tail) : find(id).log).join("\n"))),
    });
    const docker = {
      modem: { followProgress: (_stream: unknown, done: (error: Error | null) => void) => done(null) },
      ping: () => call(() => undefined),
      pull: () =>
        call(async () => {
          await this.beforePull;
          return {};
        }),
      createVolume: () => call(() => undefined),
      getContainer,
      listContainers: ({ filters }: { filters: { label: string[] } }) =>
        call(() =>
          [...this.containers.values()]
            .filter((container) => filters.label.every((label) => container.labels[label.split("=")[0]!] === label.split("=")[1]))
            .map((container) => ({ Id: container.id, Labels: container.labels, State: container.state })),
        ),
      createContainer: (options: Docker.ContainerCreateOptions) =>
        call(() => {
          assertNameFree(options.name!);
          const id = `container-${++this.created}`;
          const labels = options.Labels!;
          const script = labels["dev.industrialis.operation"] ? options.Cmd![0]! : "";
          if (script) this.scripts.push(script);
          const port = (options.HostConfig?.PortBindings as Record<string, Array<{ HostPort: string }>> | undefined)?.["25565/tcp"]?.[0]?.HostPort;
          this.containers.set(id, { id, name: options.name!, labels, port, script, state: "created", startedAt: "", log: [] });
          return getContainer(id);
        }),
    };
    return {
      docker: docker as unknown as Docker,
      exit: () => {
        exited = true;
      },
    };
  }
}

const directories: string[] = [];

afterEach(async () => {
  await Promise.all(directories.splice(0).map((directory) => rm(directory, { recursive: true, force: true })));
});

async function fixture() {
  const dataDir = await mkdtemp(join(tmpdir(), "industrialis-lifecycle-"));
  directories.push(dataDir);
  const engine = new FakeEngine();
  const boot = async () => {
    const { docker, exit } = engine.connect();
    const manager = new DockerServerManager(getConfig({ dataDir }), docker);
    await manager.findInterrupted();
    return { manager, exit };
  };
  const stored = async () => JSON.parse(await readFile(join(dataDir, "servers.json"), "utf8")) as StoredServer[];
  return { engine, boot, stored, ...(await boot()) };
}

/** Holds the first inspection back, so a poll keeps an old snapshot while something else happens. */
function delayFirstInspection(engine: FakeEngine): { reached: Promise<void>; release: () => void } {
  let reach!: () => void;
  let release!: () => void;
  const reached = new Promise<void>((resolve) => (reach = resolve));
  const released = new Promise<void>((resolve) => (release = resolve));
  let delayed = false;
  engine.beforeInspect = async () => {
    if (delayed) return;
    delayed = true;
    reach();
    await released;
  };
  return { reached, release };
}

const input = { name: "Alpha", version: "2.8.4", port: 25565 };
const restoreScript = "tar -xzf";

describe("status refreshes that overlap with an operation", () => {
  it("lists the other servers when one is removed meanwhile", async () => {
    const { engine, manager } = await fixture();
    await manager.create(input);
    await manager.create({ ...input, name: "Beta", port: 25566 });
    const poll = delayFirstInspection(engine);
    const listing = manager.list();
    await poll.reached;
    await manager.remove("alpha");
    poll.release();
    expect((await listing).map(({ id }) => id)).toEqual(["beta"]);
  });

  it("does not report a server as running before Minecraft is ready", async () => {
    const { engine, manager } = await fixture();
    await manager.create(input);
    engine.minecraftStarts = false;
    const poll = delayFirstInspection(engine);
    const listing = manager.list();
    await poll.reached;
    const starting = manager.start("alpha");
    await vi.waitFor(() => expect(engine.servers[0]!.state).toBe("running"));
    poll.release();
    expect((await listing)[0]!.status).toBe("starting");
    expect((await manager.get("alpha")).status).toBe("starting");
    engine.reportReady(engine.servers[0]!);
    await expect(starting).resolves.toMatchObject({ status: "running" });
  });

  it("reports a restart as starting until Minecraft is ready again", async () => {
    const { engine, manager } = await fixture();
    await manager.create(input);
    await manager.start("alpha");
    const firstStart = engine.servers[0]!.startedAt;
    engine.minecraftStarts = false;
    await new Promise((resolve) => setTimeout(resolve, 5));
    const restarting = manager.restart("alpha");
    await vi.waitFor(() => expect(engine.servers[0]!.startedAt).not.toBe(firstStart));
    expect((await manager.get("alpha")).status).toBe("starting");
    engine.reportReady(engine.servers[0]!);
    await expect(restarting).resolves.toMatchObject({ status: "running" });
  });

  it("does not mark a server missing because its old container was replaced", async () => {
    const { engine, manager, stored } = await fixture();
    await manager.create(input);
    const poll = delayFirstInspection(engine);
    const listing = manager.list();
    await poll.reached;
    await manager.updateResources("alpha", { port: 25570 });
    poll.release();
    expect((await listing)[0]).toMatchObject({ status: "stopped", port: 25570 });
    expect((await stored())[0]).toMatchObject({ status: "stopped", containerId: engine.servers[0]!.id });
  });
});

describe("removing servers", () => {
  it("keeps the server when Docker cannot say whether its container still exists", async () => {
    const { engine, manager } = await fixture();
    await manager.create(input);
    await manager.start("alpha");
    engine.failing = true;
    await expect(manager.remove("alpha")).rejects.toThrow("temporary problem");
    engine.failing = false;
    expect(await manager.list()).toMatchObject([{ id: "alpha", status: "running" }]);
    await manager.remove("alpha");
    expect(engine.servers).toEqual([]);
  });

  it("leaves no container behind when a server is removed while it is created", async () => {
    const { engine, manager } = await fixture();
    let finishPull!: () => void;
    engine.beforePull = new Promise((resolve) => (finishPull = resolve));
    const creating = manager.create(input);
    await vi.waitFor(async () => expect(await manager.list()).toHaveLength(1));
    const removing = manager.remove("alpha");
    finishPull();
    await creating;
    await removing;
    expect(await manager.list()).toEqual([]);
    expect(engine.servers).toEqual([]);
    await expect(manager.create(input)).resolves.toMatchObject({ id: "alpha", status: "stopped" });
  });
});

describe("a failed rollback", () => {
  it("keeps its error until the server is started again", async () => {
    const { engine, manager } = await fixture();
    await manager.create(input);
    await manager.start("alpha");
    engine.failScript = restoreScript;
    const start = engine.servers[0]!;
    engine.minecraftStarts = false;
    const updating = manager.update("alpha", { version: "2.9.0", createBackup: true });
    await vi.waitFor(() => expect(engine.servers.find((container) => container.id !== start.id)?.state).toBe("running"));
    engine.servers.find((container) => container.id !== start.id)!.state = "exited";
    await expect(updating).rejects.toThrow("rollback failed");

    await manager.list();
    const [failed] = await manager.list();
    expect(failed).toMatchObject({ status: "error", version: "2.8.4" });
    expect(failed!.error).toMatch(/could not be restored.*Backup: pre-update-/);

    engine.minecraftStarts = true;
    const started = await manager.start("alpha");
    expect(started.status).toBe("running");
    expect(started.error).toBeUndefined();
  });

  it("never starts a second container on the same world", async () => {
    const { engine, manager } = await fixture();
    await manager.create(input);
    await manager.start("alpha");
    engine.failForcedRemoval = true;
    engine.minecraftStarts = false;
    const changing = manager.updateResources("alpha", { port: 25570 });
    await vi.waitFor(() => expect(engine.servers.find(({ port }) => port === "25570")?.state).toBe("running"));
    const replacement = engine.servers.find(({ port }) => port === "25570")!;
    // The new server fails its start check, comes back up through its restart policy, and cannot be removed.
    replacement.state = "exited";
    await expect(changing).rejects.toThrow("rollback failed");
    replacement.state = "running";

    await expect(manager.start("alpha")).rejects.toThrow("already running this server's world");
    expect(engine.servers.filter(({ state }) => state === "running")).toEqual([replacement]);
  });
});

describe("after the daemon exits during an operation", () => {
  async function interruptPortChange(createBackup = false) {
    const context = await fixture();
    const { engine, manager, exit } = context;
    await manager.create(input);
    await manager.start("alpha");
    const previous = engine.servers[0]!;
    engine.minecraftStarts = false;
    void (createBackup ? manager.update("alpha", { version: "2.9.0", createBackup }) : manager.updateResources("alpha", { port: 25570 }));
    await vi.waitFor(() => expect(engine.servers.find(({ id }) => id !== previous.id)?.state).toBe("running"));
    exit();
    engine.minecraftStarts = true;
    return { ...context, previous, replacement: engine.servers.find(({ id }) => id !== previous.id)! };
  }

  it("undoes a replacement that never became ready, and can change the server again", async () => {
    const { engine, boot, previous, replacement } = await interruptPortChange();
    replacement.state = "exited";
    const { manager } = await boot();
    await expect(manager.start("alpha")).resolves.toMatchObject({ status: "running", port: 25565, containerId: previous.id });
    expect(engine.servers).toMatchObject([{ id: previous.id, name: "industrialis-gtnh-alpha", state: "running" }]);
    await expect(manager.updateResources("alpha", { port: 25571 })).resolves.toMatchObject({ status: "running", port: 25571 });
  });

  it("keeps a replacement that players used while the daemon was down", async () => {
    const { engine, boot, replacement } = await interruptPortChange(true);
    engine.reportReady(replacement);
    replacement.log.push(...Array.from({ length: 6000 }, () => `${new Date().toISOString()} chat`));
    const { manager } = await boot();
    manager.resumeInterrupted();
    await vi.waitFor(async () => expect((await manager.get("alpha")).status).toBe("running"));
    expect(await manager.get("alpha")).toMatchObject({ version: "2.9.0", containerId: replacement.id });
    await manager.stop("alpha");
    expect(engine.servers).toMatchObject([{ id: replacement.id }]);
    expect(engine.scripts.some((script) => script.includes(restoreScript))).toBe(false);
  });

  it("waits for Docker before deciding what to do with a replacement", async () => {
    const { engine, boot, replacement } = await interruptPortChange(true);
    engine.reportReady(replacement);
    engine.failing = true;
    const { manager } = await boot();
    await expect(manager.start("alpha")).rejects.toThrow("Docker Engine is unavailable");
    engine.failing = false;
    await expect(manager.start("alpha")).resolves.toMatchObject({ version: "2.9.0", containerId: replacement.id });
  });

  it.each([
    { container: "running" as const, status: "running" },
    { container: "exited" as const, status: "stopped" },
  ])("settles an interrupted start as $status", async ({ container, status }) => {
    const { engine, boot, manager, exit } = await fixture();
    await manager.create(input);
    engine.minecraftStarts = false;
    void manager.start("alpha");
    await vi.waitFor(() => expect(engine.servers[0]!.state).toBe("running"));
    exit();
    engine.reportReady(engine.servers[0]!);
    engine.servers[0]!.state = container;
    const restarted = await boot();
    await vi.waitFor(async () => expect((await restarted.manager.list())[0]!.status).toBe(status));
    await expect(restarted.manager.stop("alpha")).resolves.toMatchObject({ status: "stopped" });
  });

  it("explains an interrupted creation, which can then be removed", async () => {
    const { engine, boot, manager, exit } = await fixture();
    engine.beforePull = new Promise(() => undefined);
    void manager.create(input);
    await vi.waitFor(async () => expect(await manager.list()).toHaveLength(1));
    exit();
    engine.beforePull = null;
    const restarted = await boot();
    await vi.waitFor(async () =>
      expect((await restarted.manager.list())[0]).toMatchObject({ status: "error", error: expect.stringContaining("being created") }),
    );
    await restarted.manager.remove("alpha");
    await expect(restarted.manager.create(input)).resolves.toMatchObject({ status: "stopped" });
  });
});
