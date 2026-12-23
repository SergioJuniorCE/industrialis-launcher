import { randomUUID } from "node:crypto";
import { link, unlink, writeFile } from "node:fs/promises";

/**
 * Creates `path` with its full content in one step, or returns false when it
 * already exists. Other processes never see a missing or half-written file.
 */
export async function createExclusively(path: string, content: string, mode = 0o600): Promise<boolean> {
  const temporaryPath = `${path}.${randomUUID()}.tmp`;
  await writeFile(temporaryPath, content, { encoding: "utf8", mode });
  try {
    await link(temporaryPath, path);
    return true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "EEXIST") return false;
    throw error;
  } finally {
    await unlink(temporaryPath);
  }
}
