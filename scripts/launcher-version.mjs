import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "blood/core/build.blood";
// Windows shows the version in here as that of the program.
const PACKAGE = "blood/app/package.blood";

export function validateVersion(version) {
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version) || version.split(".").some((n) => Number(n) > 65535)) {
    throw new Error("Launcher version must be major.minor.patch with each component between 0 and 65535");
  }
  return version;
}

const PACKAGE_VERSION = /^( {4}version: )"[^"]*"/m;

function constant(source, name) {
  const value = source.match(new RegExp(`^pub const ${name}: str = "([^"]*)"$`, "m"))?.[1];
  if (value === undefined) throw new Error(`${name} was not found in ${BUILD}`);
  return value;
}

/** What is compiled into the launcher. */
export async function readBuild(directory) {
  const source = (await readFile(path.join(directory, BUILD), "utf8")).replaceAll("\r\n", "\n");
  const version = constant(source, "LAUNCHER_VERSION");
  if (!PACKAGE_VERSION.test(await readFile(path.join(directory, PACKAGE), "utf8"))) throw new Error(`The version was not found in ${PACKAGE}`);
  return { version, tag: constant(source, "BUILD_TAG") };
}

/** `tag` is the GitHub release this build is published as. Its prefix names the update channel. */
export async function setVersion(directory, version, tag = "") {
  validateVersion(version);
  if (!/^[\w.-]*$/.test(tag)) throw new Error("A release tag has only letters, digits, dots, dashes and underscores");
  const packagePath = path.join(directory, "package.json");
  const packageJson = JSON.parse(await readFile(packagePath, "utf8"));
  await readBuild(directory);
  const buildPath = path.join(directory, BUILD);
  const source = await readFile(buildPath, "utf8");
  await writeFile(buildPath, source.replace(/(LAUNCHER_VERSION: str = )"[^"]*"/, `$1"${version}"`).replace(/(BUILD_TAG: str = )"[^"]*"/, `$1"${tag}"`));
  const manifestPath = path.join(directory, PACKAGE);
  await writeFile(manifestPath, (await readFile(manifestPath, "utf8")).replace(PACKAGE_VERSION, `$1"${version}"`));
  packageJson.version = version;
  await writeFile(packagePath, `${JSON.stringify(packageJson, null, 2)}\n`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../apps/launcher");
  await setVersion(root, process.argv[2] ?? "", process.argv[3]);
  console.log(`Launcher version set to ${process.argv[2]}${process.argv[3] ? `, released as ${process.argv[3]}` : ""}.`);
}
