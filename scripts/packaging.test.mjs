import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { readBuild, setVersion, validateVersion } from "./launcher-version.mjs";

const app = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../apps/launcher");
test("Launcher version stamping keeps the package and the program on one version and names the release", async () => {
  await mkdir(path.join(app, "target"), { recursive: true });
  const fixture = await mkdtemp(path.join(app, "target/version-test-"));
  await mkdir(path.join(fixture, "blood/core"), { recursive: true });
  await mkdir(path.join(fixture, "blood/app"));
  await writeFile(path.join(fixture, "blood/app/package.blood"), await readFile(path.join(app, "blood/app/package.blood"), "utf8"));
  await writeFile(path.join(fixture, "package.json"), '{"name":"fixture","version":"0.1.0"}\n');
  await writeFile(path.join(fixture, "blood/core/build.blood"), await readFile(path.join(app, "blood/core/build.blood"), "utf8"));
  await setVersion(fixture, "1.2.3", "launcher-nightly-v1.2.3-20261231-abcdef0");
  assert.equal(JSON.parse(await readFile(path.join(fixture, "package.json"), "utf8")).version, "1.2.3");
  assert.deepEqual(await readBuild(fixture), { version: "1.2.3", tag: "launcher-nightly-v1.2.3-20261231-abcdef0" });
  assert.match(await readFile(path.join(fixture, "blood/app/package.blood"), "utf8"), /^    version: "1\.2\.3"$/m);
  await setVersion(fixture, "1.2.4");
  assert.deepEqual(await readBuild(fixture), { version: "1.2.4", tag: "" });
  await assert.rejects(setVersion(fixture, "1.2.3", 'x"'));
  assert.equal((await readBuild(app)).version, JSON.parse(await readFile(path.join(app, "package.json"), "utf8")).version);
  for (const value of ["", "v1.0.0", "1.0.0-beta", "1.0.0+build", "01.0.0", "65536.0.0", "1.0"]) assert.throws(() => validateVersion(value));
});

test("Windows packaging exposes the public product name without the migration codename", async () => {
  const manifest = await readFile(path.join(app, "blood/app/package.blood"), "utf8");
  const installer = await readFile(path.join(app, "packaging/windows.nsi"), "utf8");
  assert.match(installer, /^Name "Industrialis Launcher"$/m);
  assert.match(installer, /^!define CURRENT_FOLDER_NAME "Industrialis Launcher"$/m);
  assert.match(installer, /^!define LEGACY_FOLDER_NAME "Industrialis GPUI"$/m);
  assert.match(installer, /^InstallDir "\$LOCALAPPDATA\\Programs\\\$\{CURRENT_FOLDER_NAME\}"$/m);
  assert.match(installer, /^InstallDirRegKey HKCU "\$\{APP_REGKEY\}" "InstallDir"$/m);
  assert.match(installer, /!define APP_REGKEY "Software\\Industrialis\\Launcher"/);
  assert.match(installer, /!define UNINSTALL_KEY "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\IndustrialisLauncher"/);
  assert.match(installer, /!define INSTALL_MARKER "install\.json"/);
  assert.match(installer, /"ProductName" "Industrialis Launcher"/);
  assert.match(installer, /"FileDescription" "Industrialis Launcher Installer"/);
  assert.match(installer, /"DisplayName" "Industrialis Launcher"/);
  assert.match(installer, /CreateShortcut "\$SMPROGRAMS\\Industrialis Launcher\.lnk"/);
  assert.match(manifest, /description: "Industrialis Launcher"/);
  assert.ok(!installer.includes('InstallDirRegKey HKCU "${LEGACY_REGKEY}"'));
});

test("existing installations still upgrade while the retired identity is removed", async () => {
  const installer = await readFile(path.join(app, "packaging/windows.nsi"), "utf8");
  const updater = await readFile(path.join(app, "blood/backend/launcher_update.blood"), "utf8");
  assert.ok(updater.includes('["install.json", "gpui-install.json"]'));
  assert.match(installer, /DeleteRegKey HKCU "\$\{LEGACY_REGKEY\}"/);
  assert.match(installer, /DeleteRegKey HKCU "\$\{LEGACY_UNINSTALL_KEY\}"/);
  assert.match(installer, /Delete "\$LegacyDir\\\$\{LEGACY_INSTALL_MARKER\}"/);
});

test("stable native release and optional previews use the correct update channels", async () => {
  const workflow = await readFile(path.join(app, "../../.github/workflows/launcher-release.yml"), "utf8");
  const updater = await readFile(path.join(app, "blood/backend/launcher_update.blood"), "utf8");
  const packager = await readFile(path.join(app, "../../scripts/build-launcher.mjs"), "utf8");
  const installer = await readFile(path.join(app, "packaging/windows.nsi"), "utf8");
  assert.match(workflow, /launcher-preview-v\*/);
  assert.match(workflow, /launcher-v\*/);
  assert.ok(workflow.includes("prerelease: ${{ startsWith(github.ref_name, 'launcher-preview-v') }}"));
  assert.ok(workflow.includes("make_latest: ${{ startsWith(github.ref_name, 'launcher-v') }}"));
  assert.ok(!workflow.includes("pull_request"));
  assert.ok(!workflow.includes("electron-forge"));
  assert.ok(!workflow.toLowerCase().includes("gpui"));
  assert.ok(!installer.includes("RETIRE_SCRIPT_FILE"));
  assert.ok(!packager.includes("retire-electron"));
  const notes = await readFile(path.join(app, "RELEASE_NOTES.md"), "utf8");
  assert.ok(notes.includes("<!-- industrialis-launcher-release-v1 -->"));
  const manifest = JSON.parse(await readFile(path.join(app, "../../package.json"), "utf8"));
  const launcher = JSON.parse(await readFile(path.join(app, "package.json"), "utf8"));
  const lockfile = await readFile(path.join(app, "../../pnpm-lock.yaml"), "utf8");
  assert.equal(launcher.name, "@industrialis/launcher");
  assert.match(manifest.scripts["dev:launcher"], /--filter @industrialis\/launcher dev$/);
  assert.match(lockfile, /^  apps\/launcher: \{\}$/m);
  assert.match(manifest.scripts["build:launcher:release"], /--channel stable/);
  for (const asset of [
    "IndustrialisLauncherSetup.exe",
    "IndustrialisLauncherNightlySetup-x64.exe",
    "IndustrialisLauncherPreviewSetup-x64.exe",
    "IndustrialisLauncher-macos-arm64.dmg",
    "IndustrialisLauncher-linux-x64.tar.gz",
  ]) {
    assert.ok(updater.includes(asset));
    assert.ok(packager.includes(asset));
  }
});

test("nightly builds publish a parseable prerelease that never becomes latest", async () => {
  const workflow = await readFile(path.join(app, "../../.github/workflows/launcher-nightly.yml"), "utf8");
  const updater = await readFile(path.join(app, "blood/backend/launcher_update.blood"), "utf8");
  assert.ok(updater.includes('"launcher-nightly-v"'));
  assert.ok(workflow.includes("tag=launcher-nightly-v${version}-${date}-${sha}"));
  assert.ok(workflow.includes("channel: nightly"));
  assert.ok(workflow.includes("build_tag: ${{ needs.gate.outputs.tag }}"));
  assert.ok(workflow.includes("prerelease: true"));
  assert.ok(workflow.includes("make_latest: false"));
  assert.ok(workflow.includes("Prune old nightly releases"));
});

test("CI builds with the Blood version the workspace asks for", async () => {
  const workflow = await readFile(path.join(app, "../../.github/workflows/launcher-build.yml"), "utf8");
  const workspace = await readFile(path.join(app, "blood/workspace.blood"), "utf8");
  const version = workspace.match(/toolchain: "([^"]+)"/)[1];
  assert.ok(workflow.includes(`BLOOD_VERSION: ${version}\n`) || workflow.includes(`BLOOD_VERSION: ${version}\r\n`));
});

test("stable packaging cannot relabel a preview binary without compiling its update channel", () => {
  const script = path.join(app, "../../scripts/build-launcher.mjs");
  for (const args of [
    ["--channel", "stable", "--skip-build"],
    ["--channel", "invalid"],
  ]) {
    const result = spawnSync(process.execPath, [script, ...args], { encoding: "utf8", timeout: 10_000 });
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /Stable packaging requires compiling|Channel must be preview, nightly or stable/);
  }
});
