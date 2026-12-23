import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { GtnhServer } from "@industrialis/server-contracts";

/** What a container replacement needs to finish or undo itself after the daemon exits. */
export interface PendingReplacement {
  changes: Pick<Partial<GtnhServer>, "version" | "image" | "port" | "memoryMb">;
  wasRunning: boolean;
  backupId: string | null;
}

export interface StoredServer extends GtnhServer {
  replacement?: PendingReplacement;
  /** The last rollback failed, so its error must outlive status refreshes. */
  restoreFailed?: boolean;
}

/** An entry as it was read, used to detect that it changed since. */
export interface ServerSnapshot {
  server: StoredServer;
  revision: number;
}

export class ServerRegistry {
  private readonly statePath: string;
  private queue: Promise<unknown> = Promise.resolve();
  /** Kept after removal, so a recreated server never matches an old snapshot. */
  private readonly revisions = new Map<string, number>();

  constructor(private readonly dataDir: string) {
    this.statePath = join(dataDir, "servers.json");
  }

  async list(): Promise<StoredServer[]> {
    return this.exclusive(() => this.read());
  }

  async snapshots(): Promise<ServerSnapshot[]> {
    return this.exclusive(async () => (await this.read()).map((server) => ({ server, revision: this.revision(server.id) })));
  }

  async add(server: StoredServer): Promise<void> {
    await this.exclusive(async () => {
      const servers = await this.read();
      if (servers.some((candidate) => candidate.id === server.id)) {
        throw new Error(`Server ${server.id} already exists`);
      }
      if (servers.some((candidate) => candidate.port === server.port)) {
        throw new Error(`Port ${server.port} is already assigned`);
      }
      await this.write([...servers, server], server.id);
    });
  }

  async update(id: string, update: Partial<StoredServer>): Promise<StoredServer> {
    return this.exclusive(async () => {
      const servers = await this.read();
      const server = await this.apply(servers, id, update);
      if (!server) throw new Error(`Server ${id} was not found`);
      return server;
    });
  }

  /**
   * Applies `update` only if nothing changed the entry since `snapshot`.
   * Returns the current entry either way, or null once it was removed.
   */
  async updateIfUnchanged(snapshot: ServerSnapshot, update: Partial<StoredServer>): Promise<StoredServer | null> {
    const { id } = snapshot.server;
    return this.exclusive(async () => {
      const servers = await this.read();
      if (this.revision(id) !== snapshot.revision) return servers.find((server) => server.id === id) ?? null;
      return this.apply(servers, id, update);
    });
  }

  async remove(id: string): Promise<void> {
    await this.exclusive(async () => {
      const servers = await this.read();
      await this.write(
        servers.filter((server) => server.id !== id),
        id,
      );
    });
  }

  private revision(id: string): number {
    return this.revisions.get(id) ?? 0;
  }

  private async apply(servers: StoredServer[], id: string, update: Partial<StoredServer>): Promise<StoredServer | null> {
    const index = servers.findIndex((server) => server.id === id);
    if (index < 0) return null;
    if (update.port !== undefined && servers.some((server) => server.id !== id && server.port === update.port)) {
      throw new Error(`Port ${update.port} is already assigned`);
    }
    const server = { ...servers[index]!, ...update };
    servers[index] = server;
    await this.write(servers, id);
    return server;
  }

  private async read(): Promise<StoredServer[]> {
    try {
      return JSON.parse(await readFile(this.statePath, "utf8")) as StoredServer[];
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
      throw error;
    }
  }

  private async write(servers: StoredServer[], changedId: string): Promise<void> {
    await mkdir(this.dataDir, { recursive: true });
    const temporaryPath = `${this.statePath}.tmp`;
    await writeFile(temporaryPath, `${JSON.stringify(servers, null, 2)}\n`, "utf8");
    await rename(temporaryPath, this.statePath);
    this.revisions.set(changedId, this.revision(changedId) + 1);
  }

  private exclusive<T>(operation: () => Promise<T>): Promise<T> {
    const result = this.queue.then(operation, operation);
    this.queue = result.then(
      () => undefined,
      () => undefined,
    );
    return result;
  }
}
