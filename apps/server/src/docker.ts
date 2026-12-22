import { randomUUID } from "node:crypto";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import Docker from "dockerode";
import type {
  CreateServerInput,
  GtnhServer,
  ServerStatus,
  ServerVersionDetail,
  UpdateServerInput,
  UpdateServerResourcesInput,
} from "@industrialis/server-contracts";
import { DEFAULT_SERVER_MEMORY_MB, DEFAULT_SERVER_PORT, DEFAULT_SERVER_VERSION } from "@industrialis/server-contracts";
import type { ServerConfig } from "./config.js";
import { decodeDockerLogs } from "./docker-logs.js";
import { ServerRegistry, type PendingReplacement, type ServerSnapshot, type StoredServer } from "./registry.js";
import { getImageVersions, isValidImageTag } from "./image-versions.js";
import { fetchPackVersions } from "./pack-versions.js";
import { buildVersionDetails } from "./version-details.js";
import { ServerFiles } from "./server-files.js";

export { decodeDockerLogs } from "./docker-logs.js";

function slugify(value: string): string {
  const slug = value
    .toLowerCase()
    .trim()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  return slug || "gtnh-server";
}

function dockerStatus(state: Docker.ContainerInspectInfo["State"]): ServerStatus {
  if (state.Running) return "running";
  if (state.Restarting) return "starting";
  if (state.Status === "created" || state.Status === "exited") return "stopped";
  if (state.Status === "dead") return "error";
  return "stopped";
}

const SERVER_ID_LABEL = "dev.industrialis.server-id";
const OPERATION_LABEL = "dev.industrialis.operation";

function isNotFound(error: unknown): boolean {
  return (error as { statusCode?: number } | null)?.statusCode === 404;
}

function ignoreNotFound(error: unknown): void {
  if (!isNotFound(error)) throw error;
}

function containerName(id: string): string {
  return `industrialis-gtnh-${id}`;
}

const DOCKER_STOP_TIMEOUT_SECONDS = 120;
const SERVER_STARTUP_TIMEOUT_MS = 10 * 60_000;
const SERVER_STARTUP_POLL_INTERVAL_MS = 2_000;
const SERVER_READY_MESSAGE = /Done \([^)]*\)! For help, type/;

interface ServerContainer {
  container: Docker.Container;
  /** A short-lived file operation, not the server itself. */
  helper: boolean;
  running: boolean;
}

export class DockerServerManager {
  private readonly docker: Docker;
  private readonly registry: ServerRegistry;
  private readonly files: ServerFiles;
  private createQueue: Promise<unknown> = Promise.resolve();
  private readonly serverQueues = new Map<string, Promise<void>>();
  /** Servers whose last operation was cut short by a daemon exit. */
  private readonly interrupted = new Set<string>();

  constructor(
    private readonly config: ServerConfig,
    docker?: Docker,
  ) {
    this.docker = docker ?? new Docker({ socketPath: config.dockerSocket });
    this.registry = new ServerRegistry(config.dataDir);
    this.files = new ServerFiles(this.docker, config);
  }

  async checkDocker(): Promise<void> {
    try {
      await this.docker.ping();
    } catch {
      throw new Error(`Docker Engine is unavailable at ${this.config.dockerSocket}. Verify the daemon is running and this user can access the socket.`);
    }
  }

  /** Call once at startup, before any other operation writes a transitional status. */
  async findInterrupted(): Promise<void> {
    for (const { id, status, replacement } of await this.registry.list()) {
      if (replacement || status === "creating" || status === "starting" || status === "stopping") this.interrupted.add(id);
    }
  }

  /** Settles interrupted servers in the background. Servers that fail are tried again on the next list. */
  resumeInterrupted(): void {
    for (const id of this.interrupted) {
      if (this.serverQueues.has(id)) continue;
      // Fails while Docker is unreachable, which every other request already reports.
      this.exclusiveServer(id, async () => undefined).catch(() => undefined);
    }
  }

  async list(): Promise<GtnhServer[]> {
    this.resumeInterrupted();
    const snapshots = await this.registry.snapshots();
    const servers = await Promise.all(snapshots.map((snapshot) => this.refresh(snapshot)));
    return servers.filter((server) => server !== null);
  }

  async get(id: string): Promise<GtnhServer> {
    const snapshot = (await this.registry.snapshots()).find(({ server }) => server.id === id);
    const server = snapshot && (await this.refresh(snapshot));
    if (!server) throw new Error(`Server ${id} was not found`);
    return server;
  }

  async create(input: CreateServerInput): Promise<GtnhServer> {
    const result = this.createQueue.then(() => this.createServer(input));
    this.createQueue = result.then(
      () => undefined,
      () => undefined,
    );
    return result;
  }

  versions(): Promise<string[]> {
    return getImageVersions(this.config.imageRepository);
  }

  async versionDetails(): Promise<ServerVersionDetail[]> {
    const tags = await getImageVersions(this.config.imageRepository);
    let catalog = null;
    try {
      catalog = await fetchPackVersions();
    } catch {
      catalog = null;
    }
    return buildVersionDetails(tags, catalog);
  }

  private async createServer(input: CreateServerInput): Promise<GtnhServer> {
    const version = input.version ?? DEFAULT_SERVER_VERSION;
    if (!isValidImageTag(version)) throw new Error("GTNH version must be a valid image tag");
    await this.checkDocker();
    const servers = await this.registry.list();
    const baseId = slugify(input.name);
    let id = baseId;
    let suffix = 2;
    while (servers.some((server) => server.id === id)) id = `${baseId}-${suffix++}`;

    const port = input.port ?? DEFAULT_SERVER_PORT;
    const memoryMb = input.memoryMb ?? DEFAULT_SERVER_MEMORY_MB;
    const image = `${this.config.imageRepository}:${version}`;
    const volumeName = `${containerName(id)}-data`;
    const server: StoredServer = {
      id,
      name: input.name.trim(),
      version,
      image,
      port,
      memoryMb,
      status: "creating",
      containerId: null,
      volumeName,
      createdAt: new Date().toISOString(),
    };
    // Holding the server queue makes a removal wait until there is something to remove.
    return this.exclusiveServer(id, () => this.provision(server));
  }

  private async provision(server: StoredServer): Promise<GtnhServer> {
    const { id, image, volumeName } = server;
    await this.registry.add(server);

    try {
      // A removed server of the same name may have left a container that holds the name.
      await this.clearOtherContainers(server);
      await this.pullImage(image);
      const serverDir = join(this.config.dataDir, id);
      const worldDir = join(serverDir, "world");
      const backupsDir = join(serverDir, "backups");
      const logsDir = join(serverDir, "logs");
      await Promise.all([mkdir(worldDir, { recursive: true }), mkdir(backupsDir, { recursive: true }), mkdir(logsDir, { recursive: true })]);
      await this.docker.createVolume({
        Name: volumeName,
        Labels: { "dev.industrialis.managed": "true", [SERVER_ID_LABEL]: id },
      });
      const container = await this.createManagedContainer(server);
      return await this.registry.update(id, { containerId: container.id, status: "stopped" });
    } catch (error) {
      await this.registry.update(id, { status: "error", error: String(error) });
      throw error;
    }
  }

  async start(id: string): Promise<GtnhServer> {
    return this.exclusiveServer(id, async () => {
      const server = await this.get(id);
      if (server.status === "running") return server;
      const container = this.requireContainer(server);
      await this.clearOtherContainers(server);
      await this.registry.update(id, { status: "starting", error: undefined });
      try {
        await this.startAndConfirm(container);
        return await this.registry.update(id, { status: "running", restoreFailed: undefined });
      } catch (error) {
        await this.registry.update(id, { status: "error", error: String(error) });
        throw error;
      }
    });
  }

  async stop(id: string): Promise<GtnhServer> {
    return this.exclusiveServer(id, async () => {
      const server = await this.get(id);
      if (server.status === "starting") throw new Error("Wait for the server to finish starting before stopping it");
      if (server.status !== "running") return server;
      await this.stopRecorded(server);
      return this.registry.update(id, { status: "stopped" });
    });
  }

  async restart(id: string): Promise<GtnhServer> {
    return this.exclusiveServer(id, async () => {
      const server = await this.get(id);
      const container = this.requireContainer(server);
      await this.clearOtherContainers(server);
      if (server.status === "running") await this.stopRecorded(server);
      await this.registry.update(id, { status: "starting", error: undefined });
      try {
        await this.startAndConfirm(container);
        return await this.registry.update(id, { status: "running", restoreFailed: undefined });
      } catch (error) {
        await this.registry.update(id, { status: "error", error: String(error) });
        throw error;
      }
    });
  }

  private async stopRecorded(server: GtnhServer): Promise<void> {
    await this.registry.update(server.id, { status: "stopping" });
    try {
      await this.gracefulStop(this.requireContainer(server));
    } catch (error) {
      await this.registry.update(server.id, { status: "error", error: String(error) });
      throw error;
    }
  }

  async update(id: string, input: UpdateServerInput): Promise<GtnhServer> {
    return this.exclusiveServer(id, async () => {
      if (!isValidImageTag(input.version)) throw new Error("GTNH version must be a valid image tag");
      const server = await this.get(id);
      this.assertReplaceable(server);
      if (input.version === server.version) return server;
      const image = `${this.config.imageRepository}:${input.version}`;
      await this.pullImage(image);
      return this.replaceContainer(server, { version: input.version, image }, input.createBackup);
    });
  }

  async updateResources(id: string, input: UpdateServerResourcesInput): Promise<GtnhServer> {
    return this.exclusiveServer(id, async () => {
      const server = await this.get(id);
      this.assertReplaceable(server);
      const port = input.port ?? server.port;
      const memoryMb = input.memoryMb ?? server.memoryMb;
      if (port < 1024 || port > 65535 || !Number.isInteger(port)) {
        throw new Error("Game port must be an integer between 1024 and 65535");
      }
      if (memoryMb < 4096 || memoryMb > 131072 || !Number.isInteger(memoryMb)) {
        throw new Error("Memory must be an integer between 4096 and 131072 MB");
      }
      const allocated = (await this.registry.list()).find((candidate) => candidate.id !== id && candidate.port === port);
      if (allocated) throw new Error(`Port ${port} is already assigned`);
      if (server.port === port && server.memoryMb === memoryMb) return server;
      return this.replaceContainer(server, { port, memoryMb }, false);
    });
  }

  async listConfigFiles(id: string): Promise<string[]> {
    return this.exclusiveServer(id, async () => {
      const server = await this.get(id);
      this.assertStopped(server);
      return this.files.list(server);
    });
  }

  async readConfigFile(id: string, path: string): Promise<string> {
    return this.exclusiveServer(id, async () => {
      const server = await this.get(id);
      this.assertStopped(server);
      return this.files.read(server, path);
    });
  }

  async writeConfigFile(id: string, path: string, content: string): Promise<void> {
    return this.exclusiveServer(id, async () => {
      const server = await this.get(id);
      this.assertStopped(server);
      await this.files.write(server, path, content);
    });
  }

  async remove(id: string): Promise<void> {
    // There is no point in finishing an interrupted operation of a server that goes away.
    return this.queueServer(id, async () => {
      await this.get(id);
      for (const container of await this.serverContainers(id)) await this.stopAndRemove(container);
      await this.registry.remove(id);
      this.interrupted.delete(id);
    });
  }

  async logs(id: string, tail = 200): Promise<string> {
    const server = await this.get(id);
    const output = await this.requireContainer(server).logs({
      stdout: true,
      stderr: true,
      tail,
      timestamps: true,
    });
    // oxlint-disable-next-line no-control-regex -- Docker multiplexed logs may contain these control bytes.
    return decodeDockerLogs(output).replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/g, "");
  }

  private async replaceContainer(server: StoredServer, changes: PendingReplacement["changes"], createBackup: boolean): Promise<GtnhServer> {
    const oldContainer = this.requireContainer(server);
    const inspection = await oldContainer.inspect();
    if (inspection.State.Restarting) throw new Error("Wait for the server to finish restarting before changing it");
    await this.clearOtherContainers(server);
    const wasRunning = inspection.State.Running;
    if (wasRunning) await this.stopRecorded(server);

    // Recorded before anything is changed, so a restarted daemon can finish or undo the rest.
    const replacement: PendingReplacement = { changes, wasRunning, backupId: null };
    await this.registry.update(server.id, { status: "stopping", replacement });

    if (createBackup) {
      try {
        replacement.backupId = await this.files.createUpdateBackup(server);
        await this.registry.update(server.id, { replacement });
      } catch (error) {
        let restartError: unknown;
        if (wasRunning) {
          try {
            await this.startAndConfirm(oldContainer);
          } catch (startError) {
            restartError = startError;
          }
        }
        await this.registry.update(server.id, {
          status: restartError ? "error" : wasRunning ? "running" : "stopped",
          error: restartError ? `Backup failed and the previous server could not restart: ${String(restartError)}` : undefined,
          replacement: undefined,
        });
        throw new Error(`Update cancelled because its pre-update backup failed: ${String(error)}`);
      }
    }

    let newContainer: Docker.Container | undefined;
    try {
      await oldContainer.rename({ name: `${containerName(server.id)}-rollback-${randomUUID().slice(0, 8)}` });
      newContainer = await this.createManagedContainer({ ...server, ...changes });
      if (wasRunning) await this.startAndConfirm(newContainer);
      return await this.commitReplacement(server, replacement, newContainer);
    } catch (error) {
      const rollbackError = await this.rollBackReplacement(server, replacement, newContainer);
      if (rollbackError) {
        throw new Error(
          `Update failed: ${String(error)}. Previous server rollback failed: ${String(rollbackError)}. Backup: ${replacement.backupId ?? "not created"}`,
        );
      }
      throw error;
    }
  }

  private async commitReplacement(server: StoredServer, replacement: PendingReplacement, newContainer: Docker.Container): Promise<GtnhServer> {
    const updated = await this.registry.update(server.id, {
      ...replacement.changes,
      containerId: newContainer.id,
      status: replacement.wasRunning ? "running" : "stopped",
      error: undefined,
      replacement: undefined,
      restoreFailed: undefined,
    });
    await this.requireContainer(server)
      .remove()
      .catch((error: unknown) => {
        process.emitWarning(`Previous container ${server.containerId} needs manual cleanup: ${String(error)}`);
      });
    return updated;
  }

  /** Returns what went wrong instead of throwing, after recording it for the user. */
  private async rollBackReplacement(server: StoredServer, replacement: PendingReplacement, newContainer?: Docker.Container): Promise<unknown> {
    const { wasRunning, backupId } = replacement;
    const oldContainer = this.requireContainer(server);
    let rollbackError: unknown;
    try {
      // Nothing else is safe while the new container may still be using the world.
      if (newContainer) await newContainer.remove({ force: true }).catch(ignoreNotFound);
      let restoreError: unknown;
      if (backupId) {
        try {
          await this.files.restoreUpdateBackup(server, backupId);
        } catch (error) {
          restoreError = error;
        }
      }
      const { Name: name } = await oldContainer.inspect();
      if (name.replace(/^\//, "") !== containerName(server.id)) await oldContainer.rename({ name: containerName(server.id) });
      if (restoreError) throw restoreError;
      if (wasRunning) await this.startAndConfirm(oldContainer);
    } catch (error) {
      rollbackError = error;
    }
    await this.registry.update(server.id, {
      status: rollbackError ? "error" : wasRunning ? "running" : "stopped",
      error: rollbackError
        ? `Update failed and the previous server could not be restored: ${String(rollbackError)}. Backup: ${backupId ?? "not created"}`
        : undefined,
      replacement: undefined,
      restoreFailed: rollbackError ? true : undefined,
    });
    return rollbackError;
  }

  /** Settles whatever a daemon exit left half done. Throws while Docker cannot be asked. */
  private async recoverServer(id: string): Promise<void> {
    await this.checkDocker();
    const server = (await this.registry.list()).find((candidate) => candidate.id === id);
    // A file helper of the previous daemon may still be writing to the volume.
    for (const container of await this.serverContainers(id)) if (container.helper) await this.stopAndRemove(container);
    if (server?.replacement) await this.recoverReplacement(server, server.replacement);
    else if (server?.status === "creating") await this.recoverCreation(server);
    else if (server) await this.recoverStatus(server);
    this.interrupted.delete(id);
  }

  private async recoverReplacement(server: StoredServer, replacement: PendingReplacement): Promise<void> {
    const candidate = (await this.serverContainers(server.id)).find(({ container, helper }) => !helper && container.id !== server.containerId)?.container;
    if (candidate && (!replacement.wasRunning || (await this.becameReady(candidate)))) {
      await this.commitReplacement(server, replacement, candidate);
    } else {
      await this.rollBackReplacement(server, replacement, candidate);
    }
  }

  /**
   * Whether the container was ever ready. Players may have used it while the
   * daemon was down, and undoing the replacement would then lose their progress.
   */
  private async becameReady(container: Docker.Container): Promise<boolean> {
    if (await this.reportedReady(container)) return true;
    const { State: state } = await container.inspect();
    if (!state.Running) return false;
    await this.waitForServerReady(container, state.StartedAt).catch(() => undefined);
    return this.reportedReady(container);
  }

  private async recoverCreation(server: StoredServer): Promise<void> {
    for (const container of await this.serverContainers(server.id)) await this.stopAndRemove(container);
    await this.registry.update(server.id, {
      status: "error",
      error: "The daemon stopped while this server was being created. Remove it and create it again.",
    });
  }

  private async recoverStatus(server: StoredServer): Promise<void> {
    const container = this.requireContainer(server);
    let state: Docker.ContainerInspectInfo["State"];
    try {
      ({ State: state } = await container.inspect());
    } catch (error) {
      if (!isNotFound(error)) throw error;
      await this.registry.update(server.id, { status: "missing", error: "The Docker container no longer exists" });
      return;
    }
    if (server.status === "starting" && state.Running) {
      try {
        await this.waitForServerReady(container, state.StartedAt);
      } catch (error) {
        await this.registry.update(server.id, { status: "error", error: String(error) });
        return;
      }
    }
    await this.registry.update(server.id, { status: dockerStatus(state) });
  }

  private async serverContainers(id: string): Promise<ServerContainer[]> {
    const containers = await this.docker.listContainers({ all: true, filters: { label: [`${SERVER_ID_LABEL}=${id}`] } });
    return containers.map((info) => ({
      container: this.docker.getContainer(info.Id),
      helper: OPERATION_LABEL in info.Labels,
      // "restarting" and "paused" containers can write to the world again.
      running: !["created", "exited", "dead"].includes(info.State),
    }));
  }

  /** Two containers writing to the same volume and world would corrupt it. Stopped leftovers only block names. */
  private async clearOtherContainers(server: GtnhServer): Promise<void> {
    const others = (await this.serverContainers(server.id)).filter(({ container, helper }) => !helper && container.id !== server.containerId);
    const running = others.find((other) => other.running);
    if (running) {
      throw new Error(`Another container (${running.container.id.slice(0, 12)}) is already running this server's world. Stop and remove it with Docker first.`);
    }
    for (const { container } of others) {
      await container.remove().catch((error: unknown) => {
        process.emitWarning(`Leftover container ${container.id} needs manual cleanup: ${String(error)}`);
      });
    }
  }

  private async stopAndRemove({ container, helper }: ServerContainer): Promise<void> {
    try {
      if (helper) {
        await container.remove({ force: true });
        return;
      }
      const info = await container.inspect();
      if (info.State.Running) await this.gracefulStop(container);
      await container.remove();
    } catch (error) {
      ignoreNotFound(error);
    }
  }

  private async createManagedContainer(server: GtnhServer): Promise<Docker.Container> {
    const serverDir = join(this.config.dataDir, server.id);
    const heapMb = server.memoryMb - 1024;
    return this.docker.createContainer({
      name: containerName(server.id),
      Image: server.image,
      Labels: {
        "dev.industrialis.managed": "true",
        [SERVER_ID_LABEL]: server.id,
      },
      Entrypoint: ["java"],
      Cmd: [`-Xms${heapMb}M`, `-Xmx${heapMb}M`, "-Dfml.readTimeout=180", "@java9args.txt", "-jar", "lwjgl3ify-forgePatches.jar", "nogui"],
      WorkingDir: "/app/server",
      ExposedPorts: { "25565/tcp": {} },
      HostConfig: {
        Memory: server.memoryMb * 1024 * 1024,
        PortBindings: { "25565/tcp": [{ HostPort: String(server.port) }] },
        RestartPolicy: { Name: "unless-stopped", MaximumRetryCount: 0 },
        Mounts: [
          { Type: "volume", Source: server.volumeName, Target: "/app/server" },
          { Type: "bind", Source: join(serverDir, "world"), Target: "/app/server/World" },
          { Type: "bind", Source: join(serverDir, "backups"), Target: "/app/server/backups" },
          { Type: "bind", Source: join(serverDir, "logs"), Target: "/app/server/logs" },
        ],
      },
    });
  }

  private async startAndConfirm(container: Docker.Container): Promise<void> {
    const beforeStart = await container.inspect();
    if (!beforeStart.State.Running) await container.start();
    const inspection = await container.inspect();
    if (!inspection.State.Running) {
      throw new Error(`Server container did not stay running after start (Docker state: ${inspection.State.Status})`);
    }
    await this.waitForServerReady(container, inspection.State.StartedAt);
  }

  private async waitForServerReady(container: Docker.Container, startedAt?: string): Promise<void> {
    const startedAtMs = startedAt ? Date.parse(startedAt) : Number.NEGATIVE_INFINITY;
    // A server that has been up for long may have logged far more than the tail polled below.
    if (await this.reportedReady(container, startedAtMs)) return;
    const deadline = Date.now() + SERVER_STARTUP_TIMEOUT_MS;
    while (Date.now() < deadline) {
      const inspection = await container.inspect();
      if (!inspection.State.Running) {
        throw new Error(`Server stopped before Minecraft reported ready (Docker state: ${inspection.State.Status})`);
      }
      if (await this.reportedReady(container, startedAtMs, 5000)) return;
      await new Promise<void>((resolve) => setTimeout(resolve, SERVER_STARTUP_POLL_INTERVAL_MS));
    }
    throw new Error("GTNH server did not report ready within 10 minutes");
  }

  private async reportedReady(container: Docker.Container, sinceMs = Number.NEGATIVE_INFINITY, tail?: number): Promise<boolean> {
    const output = decodeDockerLogs(
      await container.logs({
        stdout: true,
        stderr: true,
        timestamps: true,
        ...(tail === undefined ? {} : { tail }),
        ...(Number.isFinite(sinceMs) ? { since: Math.floor(sinceMs / 1000) } : {}),
      }),
    );
    return output.split(/\r?\n/).some((line) => {
      const timestampEnd = line.indexOf(" ");
      if (timestampEnd < 0 || !SERVER_READY_MESSAGE.test(line)) return false;
      return Date.parse(line.slice(0, timestampEnd)) >= sinceMs;
    });
  }

  private assertReplaceable(server: GtnhServer): void {
    if (server.status === "missing") throw new Error("Restore the missing Docker container before changing this server");
    if (server.status === "starting") throw new Error("Wait for the server to finish starting before changing it");
    if (server.status === "stopping") throw new Error("Wait for the server to finish stopping before changing it");
    if (server.status === "creating" || !server.containerId) {
      throw new Error("Wait for server creation to finish before changing this server");
    }
  }

  private assertStopped(server: GtnhServer): void {
    if (server.status !== "stopped") throw new Error("Stop the server before editing its config files");
    if (!server.containerId) throw new Error("Server has no Docker container");
  }

  private exclusiveServer<T>(id: string, operation: () => Promise<T>): Promise<T> {
    return this.queueServer(id, async () => {
      if (this.interrupted.has(id)) await this.recoverServer(id);
      return operation();
    });
  }

  private queueServer<T>(id: string, operation: () => Promise<T>): Promise<T> {
    const previous = this.serverQueues.get(id) ?? Promise.resolve();
    const result = previous.then(operation, operation);
    const queue = result.then(
      () => undefined,
      () => undefined,
    );
    this.serverQueues.set(id, queue);
    void queue.then(() => {
      if (this.serverQueues.get(id) === queue) this.serverQueues.delete(id);
    });
    return result;
  }

  private requireContainer(server: GtnhServer): Docker.Container {
    if (!server.containerId) throw new Error(`Server ${server.id} has no Docker container`);
    return this.docker.getContainer(server.containerId);
  }

  /** Null once the server was removed. Runs outside the server queue, so it must not overwrite newer state. */
  private async refresh(snapshot: ServerSnapshot): Promise<StoredServer | null> {
    const { server } = snapshot;
    if (!server.containerId || server.replacement) return server;
    try {
      const info = await this.docker.getContainer(server.containerId).inspect();
      const status = dockerStatus(info.State);
      if ((server.status === "starting" || server.status === "stopping") && (status === "running" || status === "stopped")) {
        return server;
      }
      if (server.restoreFailed && status === "stopped") return server;
      if (status === server.status && !server.error) return server;
      return this.registry.updateIfUnchanged(snapshot, { status, error: undefined });
    } catch (error) {
      if (!isNotFound(error)) return server;
      return this.registry.updateIfUnchanged(snapshot, {
        status: "missing",
        error: "The Docker container no longer exists",
      });
    }
  }

  private async pullImage(image: string): Promise<void> {
    const stream = await this.docker.pull(image);
    await new Promise<void>((resolve, reject) => {
      this.docker.modem.followProgress(stream, (error) => (error ? reject(error) : resolve()));
    });
  }

  private async gracefulStop(container: Docker.Container): Promise<void> {
    let stopError: unknown;
    try {
      await container.stop({ t: DOCKER_STOP_TIMEOUT_SECONDS });
    } catch (error) {
      stopError = error;
    }

    let state: Docker.ContainerInspectInfo;
    try {
      state = await container.inspect();
    } catch (inspectionError) {
      throw new Error(`Could not confirm the server stopped; operation cancelled to protect its files. ${String(stopError ?? inspectionError)}`);
    }
    if (state.State.Running) {
      throw new Error(`Docker did not confirm the server stopped; operation cancelled to protect its files. ${String(stopError ?? "")}`);
    }
    if (state.State.ExitCode === 137 || state.State.OOMKilled) {
      throw new Error("Docker had to kill the server forcefully; operation cancelled because the world may not have saved cleanly");
    }
  }
}
