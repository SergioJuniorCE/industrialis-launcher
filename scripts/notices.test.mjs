import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, mkdir, writeFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { collectNotices } from "./notices.mjs";

test("notices hold every license in full, and a missing one stops the build", async (t) => {
  const root = await mkdtemp(path.join(os.tmpdir(), "industrialis-notices-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  await mkdir(path.join(root, "assets"));
  const files = ["LICENSE", "THIRD-PARTY-NOTICES.md", "UNICODE-LICENSE.txt", "assets/LICENSE-LUCIDE", "assets/LICENSE-GTNH-TWEAKS"];
  for (const file of files) await writeFile(path.join(root, file), `Copyright ${file}\nPermission granted\n`);
  const report = await collectNotices(root, root);
  for (const file of files) assert.ok(report.includes(`Copyright ${file}\nPermission granted\n`));
  assert.ok(!report.includes(root));
  await rm(path.join(root, "LICENSE"));
  await assert.rejects(collectNotices(root, root), { code: "ENOENT" });
});
