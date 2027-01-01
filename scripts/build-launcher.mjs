import { spawnSync, execFileSync } from "node:child_process";
import { copyFile, cp, mkdir, mkdtemp, readFile, realpath, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { readBuild, validateVersion } from "./launcher-version.mjs";
import { collectNotices } from "./notices.mjs";
import { verifyWindowsRuntime, verifyWindowsSigningEffect, STATIC_RUNTIME } from "./windows-runtime.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const app = path.join(repo, "apps/launcher");
const args = process.argv.slice(2);
const target = args[0] && !args[0].startsWith("--") ? args.shift() : "all";
if (!["all", "installer", "portable"].includes(target)) throw new Error("Target must be all, installer, or portable");
function option(name) {
  const i = args.indexOf(name);
  if (i < 0) return undefined;
  const value = args[i + 1];
  if (!value || value.startsWith("--")) throw new Error(`Missing ${name} value`);
  return value;
}
const skipBuild = args.includes("--skip-build");
const channel = option("--channel") ?? "preview";
if (!["preview", "nightly", "stable"].includes(channel)) throw new Error("Channel must be preview, nightly or stable");
if (channel === "stable" && skipBuild) throw new Error("Stable packaging requires compiling the launcher; --skip-build is not allowed");
const replacement = args.includes("--replacement") || channel === "stable";
const windowsInstaller =
  {
    stable: "IndustrialisLauncherSetup.exe",
    nightly: "IndustrialisLauncherNightlySetup-x64.exe",
  }[channel] ?? "IndustrialisLauncherPreviewSetup-x64.exe";
const known = new Set(["--skip-build", "--replacement", "--binary", "--out", "--makensis", "--channel"]);
for (let i = 0; i < args.length; i++) {
  if (!known.has(args[i])) throw new Error(`Unknown option ${args[i]}`);
  if (!["--skip-build", "--replacement"].includes(args[i])) i++;
}
const out = path.resolve(option("--out") ?? path.join(app, "dist"));
const windowsSigner = process.platform === "win32" ? process.env.INDUSTRIALIS_WINDOWS_SIGNER : undefined;
const macIdentity = process.platform === "darwin" ? process.env.INDUSTRIALIS_MACOS_SIGN_IDENTITY : undefined;
const macNotaryProfile = process.platform === "darwin" ? process.env.INDUSTRIALIS_MACOS_NOTARY_PROFILE : undefined;
if (Boolean(macIdentity) !== Boolean(macNotaryProfile)) {
  throw new Error("Set INDUSTRIALIS_MACOS_SIGN_IDENTITY and INDUSTRIALIS_MACOS_NOTARY_PROFILE together");
}
if (
  windowsSigner &&
  (!path.isAbsolute(windowsSigner) || path.extname(windowsSigner).toLowerCase() !== ".ps1" || !(await stat(windowsSigner, { throwIfNoEntry: false }))?.isFile())
) {
  throw new Error("INDUSTRIALIS_WINDOWS_SIGNER must be the absolute path to a PowerShell signer script");
}
const version = validateVersion(JSON.parse(await readFile(path.join(app, "package.json"), "utf8")).version);
const build = await readBuild(app);
if (build.version !== version) throw new Error("package.json and the Blood files name different versions; run launcher-version.mjs");
if (
  ![
    ["win32", "x64"],
    ["linux", "x64"],
    ["darwin", "arm64"],
  ].some(([os, arch]) => process.platform === os && process.arch === arch)
)
  throw new Error("Supported builds: Windows x64, Linux x64, macOS arm64");
function run(command, parameters, cwd = app, env = process.env) {
  const result = spawnSync(command, parameters, { cwd, env, stdio: "inherit", shell: false });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} failed with exit ${result.status}`);
}
if (option("--binary") && !skipBuild) throw new Error("--binary requires --skip-build (packaging smoke tests only)");
const executable = process.platform === "win32" ? "industrialis.exe" : "industrialis";
const releaseDir = path.join(app, "target/release");
await mkdir(path.join(app, "target/package-staging"), { recursive: true });
const staging = await mkdtemp(path.join(app, "target/package-staging/build-"));
if (!skipBuild) {
  await mkdir(releaseDir, { recursive: true });
  // Without this it needs a processor from 2013 or later.
  const env = { ...process.env, BLOOD_CPU: "generic" };
  if (process.platform === "win32") env.LINK = STATIC_RUNTIME;
  const blood = path.join(app, "blood");
  run("blood", ["pkg", "fetch"], blood, env);
  run("blood", ["build", "--release", "industrialis.app.main", "-o", path.join(releaseDir, executable)], blood, env);
}
const binary = path.resolve(option("--binary") ?? path.join(releaseDir, executable));
if (!(await stat(binary)).isFile()) throw new Error("Launcher executable not found");
if (process.platform === "win32") verifyWindowsRuntime(await readFile(binary));
if (process.platform === "linux" && !skipBuild) {
  // Blood leaves out what it finds no headers for, and the launcher would have no window or no text.
  const linked = execFileSync("ldd", [binary], { encoding: "utf8" });
  const missing = ["libwayland-client", "libxkbcommon", "libxcb-randr", "libharfbuzz", "libfontconfig", "libfreetype"].filter((name) => !linked.includes(name));
  if (!(await readFile(binary)).includes("wgpu-core")) missing.push("wgpu-native");
  if (missing.length) throw new Error(`The launcher was built without ${missing.join(", ")}; see "Build on Linux" in apps/launcher/README.md`);
}
await mkdir(out, { recursive: true });
// On Windows Blood's licenses are beside its bin folder, elsewhere beside the program its link leads to.
const program = await realpath(execFileSync(process.platform === "win32" ? "where" : "which", ["blood"], { encoding: "utf8" }).split(/\r?\n/)[0]);
const notices = path.join(staging, "THIRD_PARTY_NOTICES.txt");
await writeFile(notices, await collectNotices(path.join(path.dirname(program), process.platform === "win32" ? ".." : "."), app));
// The pictures the launcher draws. Its name is unique, because the installer deletes the folder as a whole.
const assets = path.join(staging, "industrialis-assets");
await cp(path.join(app, "assets"), assets, { recursive: true, filter: (file) => !file.endsWith(".icns") });
const license = path.join(app, "LICENSE");
const ps = (s) => `'${s.replaceAll("'", "''")}'`;
if (process.platform === "win32") {
  const signingScript = path.join(repo, "scripts/sign-windows-artifact.ps1");
  function sign(artifact) {
    run("powershell.exe", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File", signingScript, artifact]);
  }
  const packagedBinary = windowsSigner ? path.join(staging, "industrialis.exe") : binary;
  if (windowsSigner) {
    await copyFile(binary, packagedBinary);
    sign(packagedBinary);
    verifyWindowsSigningEffect(await readFile(binary), await readFile(packagedBinary));
  }
  const portableName = "IndustrialisLauncher-windows-x64.zip";
  const portableArchive = path.join(windowsSigner ? staging : out, portableName);
  if (target !== "installer") {
    const portable = path.join(staging, "portable");
    await mkdir(portable);
    await copyFile(packagedBinary, path.join(portable, "industrialis.exe"));
    await copyFile(notices, path.join(portable, "THIRD_PARTY_NOTICES.txt"));
    await copyFile(license, path.join(portable, "LICENSE"));
    await cp(assets, path.join(portable, "industrialis-assets"), { recursive: true });
    await writeFile(
      path.join(portable, "README.txt"),
      `Industrialis Launcher ${version}\r\nPortable builds use manual launcher updates. Instances/settings use the normal app-data directory.\r\n`,
    );
    run("powershell.exe", ["-NoProfile", "-Command", `Compress-Archive -Path ${ps(path.join(portable, "*"))} -DestinationPath ${ps(portableArchive)} -Force`]);
  }
  if (target !== "portable") {
    const compiler = path.resolve(
      option("--makensis") ?? process.env.MAKENSIS ?? path.join(process.env["ProgramFiles(x86)"] ?? "C:/Program Files (x86)", "NSIS/makensis.exe"),
    );
    const installer = path.join(windowsSigner ? staging : out, windowsInstaller);
    run(compiler, [
      "/V3",
      `/DAPPVERSION=${version}`,
      `/DBINARY=${packagedBinary}`,
      `/DOUTFILE=${installer}`,
      `/DICONFILE=${path.join(app, "blood/app/icon.ico")}`,
      `/DASSETS=${assets}`,
      `/DNOTICEFILE=${notices}`,
      `/DLICENSEFILE=${license}`,
      ...(windowsSigner ? [`/DSIGN_WINDOWS_ARTIFACT=${signingScript}`] : []),
      ...(replacement ? ["/DREGISTER_PROTOCOL"] : []),
      path.join(app, "packaging/windows.nsi"),
    ]);
    if (windowsSigner) {
      sign(installer);
      await copyFile(installer, path.join(out, windowsInstaller));
    }
  }
  if (windowsSigner && target !== "installer") await copyFile(portableArchive, path.join(out, portableName));
} else if (process.platform === "darwin") {
  const distribution = path.join(staging, "macos");
  const bundle = path.join(distribution, "Industrialis Launcher.app");
  const contents = path.join(bundle, "Contents");
  await mkdir(path.join(contents, "MacOS"), { recursive: true });
  await mkdir(path.join(contents, "Resources"));
  await copyFile(binary, path.join(contents, "MacOS/industrialis"));
  run("chmod", ["+x", path.join(contents, "MacOS/industrialis")]);
  await copyFile(path.join(app, "assets/icon.icns"), path.join(contents, "Resources/icon.icns"));
  await copyFile(notices, path.join(contents, "Resources/THIRD_PARTY_NOTICES.txt"));
  await copyFile(license, path.join(contents, "Resources/LICENSE"));
  await cp(assets, path.join(contents, "Resources/industrialis-assets"), { recursive: true });
  await copyFile(notices, path.join(distribution, "THIRD_PARTY_NOTICES.txt"));
  await writeFile(
    path.join(contents, "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.industrialis.launcher</string><key>CFBundleName</key><string>Industrialis Launcher</string><key>CFBundleExecutable</key><string>industrialis</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleIconFile</key><string>icon.icns</string><key>CFBundleShortVersionString</key><string>${version}</string><key>CFBundleVersion</key><string>${version}</string><key>NSHighResolutionCapable</key><true/>${replacement ? "<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>Industrialis Launcher</string><key>CFBundleURLSchemes</key><array><string>industrialislauncher</string></array></dict></array>" : ""}</dict></plist>\n`,
  );
  if (macIdentity) {
    run("codesign", ["--force", "--sign", macIdentity, "--options", "runtime", "--timestamp", bundle]);
    run("codesign", ["--verify", "--strict", "--verbose=2", bundle]);
  } else {
    run("codesign", ["--force", "--deep", "--sign", "-", bundle]);
  }
  const imageName = "IndustrialisLauncher-macos-arm64.dmg";
  const image = path.join(macIdentity ? staging : out, imageName);
  run("hdiutil", ["create", "-volname", "Industrialis Launcher", "-srcfolder", distribution, "-ov", "-format", "UDZO", image]);
  if (macIdentity) {
    run("codesign", ["--sign", macIdentity, "--timestamp", "--identifier", "com.industrialis.launcher.disk-image", image]);
    run("codesign", ["--verify", "--strict", "--verbose=2", image]);
    const result = JSON.parse(
      execFileSync("xcrun", ["notarytool", "submit", image, "--keychain-profile", macNotaryProfile, "--wait", "--output-format", "json"], { encoding: "utf8" }),
    );
    if (result.status !== "Accepted") {
      throw new Error(`Apple notarization returned ${result.status} for submission ${result.id}`);
    }
    run("xcrun", ["stapler", "staple", image]);
    run("xcrun", ["stapler", "validate", image]);
    await copyFile(image, path.join(out, imageName));
  }
} else {
  const folder = path.join(staging, "industrialis-launcher");
  await mkdir(folder);
  await copyFile(binary, path.join(folder, "industrialis"));
  await copyFile(notices, path.join(folder, "THIRD_PARTY_NOTICES.txt"));
  await copyFile(license, path.join(folder, "LICENSE"));
  await cp(assets, path.join(folder, "industrialis-assets"), { recursive: true });
  run("chmod", ["+x", path.join(folder, "industrialis")]);
  await copyFile(path.join(app, "assets/brand.png"), path.join(folder, "icon.png"));
  await writeFile(
    path.join(folder, "industrialis-launcher.desktop"),
    `[Desktop Entry]\nType=Application\nName=Industrialis Launcher\nExec=industrialis %u\nIcon=industrialis-launcher\nCategories=Game;\nTerminal=false\n${replacement ? "MimeType=x-scheme-handler/industrialislauncher;\n" : ""}`,
  );
  await writeFile(
    path.join(folder, "README.txt"),
    `Industrialis Launcher ${version}\nRun ./industrialis. Requires a graphical desktop, a Vulkan driver, curl, and the Fontconfig, FreeType, HarfBuzz, xkbcommon, XCB and Wayland libraries. Launcher updates are manual.\nDesktop installation: put this directory on PATH, install icon.png as industrialis-launcher, and copy industrialis-launcher.desktop to ~/.local/share/applications/. ${replacement ? "Register it with: xdg-mime default industrialis-launcher.desktop x-scheme-handler/industrialislauncher" : "Preview desktop files do not register the original launcher protocol."}\n`,
  );
  run("tar", ["-czf", path.join(out, "IndustrialisLauncher-linux-x64.tar.gz"), "-C", staging, "industrialis-launcher"]);
}
console.log(`Launcher ${version} ${channel} artifacts written to ${out}`);
