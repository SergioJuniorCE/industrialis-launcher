<div align="center">

<img src="apps/launcher/crates/app/assets/brand.png" width="112" alt="Industrialis">

# Industrialis

**A native desktop launcher for GregTech: New Horizons — plus a Linux server daemon and dashboard in the same monorepo.**

[![Downloads](https://img.shields.io/badge/downloads-latest%20release-2b2b2b?logo=github&logoColor=white)](https://github.com/SergioJuniorCE/industrialis-launcher/releases/latest)
[![Website](https://img.shields.io/badge/website-industrialislauncher.yoggan.dev-3fb950)](https://industrialislauncher.yoggan.dev)
[![Windows | macOS | Linux](https://img.shields.io/badge/desktop-Windows%20%7C%20macOS%20%7C%20Linux-0078D4?logo=windows11&logoColor=white)](#install)
[![Rust](https://img.shields.io/badge/Rust-native%20binary-CE422B?logo=rust&logoColor=white)](apps/launcher)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<img src="apps/website/public/launcher-screenshot.png" width="820" alt="Industrialis launcher with a GTNH instance selected and the Logs view open">

</div>

Industrialis keeps GTNH setup in one app: install packs, tune Java and memory per instance, manage accounts, edit config files, browse mods, back up worlds, and read live launch logs. The launcher is a single native Rust binary — no Electron, no bundled browser runtime. Alongside it, the same repository ships a Linux CLI, Docker daemon and web dashboard for hosting GTNH servers.

It is an unofficial launcher, not affiliated with GT New Horizons or Mojang.

## Install

**[Download the latest release](https://github.com/SergioJuniorCE/industrialis-launcher/releases/latest)** · [Website](https://industrialislauncher.yoggan.dev)

| Platform               | Download                                | Notes                                                                              |
| ---------------------- | --------------------------------------- | ---------------------------------------------------------------------------------- |
| Windows x64            | `IndustrialisLauncherSetup.exe`         | Installed app supports in-app updates and channel switches.                        |
| Windows x64 (portable) | `IndustrialisLauncher-windows-x64.zip`  | Extract anywhere writable. Updates open the release page.                          |
| macOS Apple Silicon    | `IndustrialisLauncher-macos-arm64.dmg`  | Ad-hoc signed and not notarized; update manually via the DMG.                      |
| Linux x64              | `IndustrialisLauncher-linux-x64.tar.gz` | Needs a graphical desktop, Vulkan or OpenGL, Fontconfig and X11/Wayland libraries. |

Current release: **0.9.0** — see [release notes](apps/launcher/RELEASE_NOTES.md). Nightly and preview builds are published as prereleases on the [Releases page](https://github.com/SergioJuniorCE/industrialis-launcher/releases); pick **Stable**, **Nightly** or **Preview** in **Settings → Updates**.

**Requirements:** Windows 10/11, macOS Apple Silicon, or Linux x64; Java 17+ for current GTNH instances. Online play needs a Microsoft account that owns Minecraft Java Edition.

## Highlights

- **Home and library.** A landing screen with the selected instance's backdrop, quick launch controls and summaries, plus a persistent navigation rail. The library switches between Cover grid, Spotlight, Posters and Details list, supports groups, drag-and-drop order, search and launch slots.
- **Instances.** Install any GTNH version from the manifest, update or reinstall with rollback copies and optional copies of saves, configs and custom mods, copy or delete instances, and import existing Prism Launcher instances as copies.
- **Per-instance runtime.** Choose Java, RAM, JVM arguments, custom commands and environment variables per instance; the launcher detects Java installs and can test the executable.
- **Accounts.** Offline accounts and Microsoft device-code sign-in with automatic token refresh, per-instance account overrides and skin faces.
- **Files and add-ons.** A native editor with syntax highlighting, line numbers, search and wrap, lossless Easy/Advanced Forge config editing, detached editor windows, custom mod management, a Modrinth mod browser with dependency review, resource packs from local ZIPs or Modernity releases, and GTNH tweak profiles with config review and undo.
- **Logs and processes.** Live stdout/stderr per instance, persisted console history (last 5,000 lines), crash extraction, and a Processes view covering installs, copies, imports, updates, reinstalls and deletes.
- **Cloud backups.** Automatic upload of completed `.minecraft/backups` archives to Google Drive. S3-compatible, OneDrive, FTP/FTPS and SFTP are planned. See [docs/cloud-backups.md](docs/cloud-backups.md).
- **Themes and window materials.** Light/dark modes, bundled Dusk, Night, Eclipse and Dawn backdrops or imported images, custom themes, Open VSX theme import, and Opaque / Frosted glass / Mica window materials on Windows 11.

## Host a GTNH server (Linux)

The `@industrialis/server` daemon and `@industrialis/dashboard` work with Docker Engine directly to create, start, stop, update and back up GTNH containers.

```bash
curl -fsSL https://industrialislauncher.yoggan.dev/install.sh | bash
industrialis up
# open http://127.0.0.1:3001
```

See [docs/server-hosting.md](docs/server-hosting.md) for CLI commands, systemd deployment, configuration and troubleshooting. Neither the daemon port (`4310`) nor the dashboard port (`3001`) should be exposed publicly; put the dashboard behind an authenticated reverse proxy or a private VPN.

## Microsoft login

The launcher uses Prism Launcher's public Microsoft application ID, embedded at build time. Microsoft login uses the device-code flow: follow the link shown in the Accounts tab and enter the displayed code. Use of the application ID is subject to the [Microsoft Identity Platform terms of use](https://learn.microsoft.com/en-us/legal/microsoft-identity-platform/terms-of-use).

## Repository layout

```text
apps/
  launcher/      Rust desktop launcher (core, backend, app, cli crates)
  website/       Next.js marketing site and cloud-backup guide
  server/        industrialis CLI, Fastify daemon and Docker integration
  dashboard/     Astro server console with React islands
packages/
  server-contracts/   Shared API types for server and dashboard
docs/
  cloud-backups.md
  server-hosting.md
```

## Development

Prerequisites:

| Tool                           | Notes                                          |
| ------------------------------ | ---------------------------------------------- |
| [Node.js](https://nodejs.org/) | LTS recommended; launcher packaging needs 24.x |
| [pnpm](https://pnpm.io/)       | Package manager (`npm install -g pnpm`)        |
| Rust                           | Stable toolchain; pinned Cargo dependencies    |
| Java 17+                       | Required to run GTNH instances                 |

```bash
pnpm install
pnpm dev              # all apps' dev servers
```

Or run a single app:

```bash
pnpm dev:launcher     # native launcher (watches Rust sources)
pnpm dev:website      # Next.js site on :3000
pnpm dev:server       # GTNH server daemon on :4310
pnpm dev:dashboard    # Astro server console on :3001
```

Checks and builds:

```bash
pnpm build            # build all apps
pnpm test             # tests across the workspace
pnpm lint             # oxlint
pnpm format           # oxfmt
pnpm typecheck        # typecheck server, dashboard, website and contracts
```

Launcher-only:

```bash
pnpm build:launcher
pnpm test --filter=@industrialis/launcher
```

Build release artifacts for the current OS (installers and portable builds are written to `apps/launcher/dist`):

```bash
pnpm build:launcher:release
# or one format:
pnpm build:launcher:installer
pnpm build:launcher:portable
```

Windows packaging needs NSIS 3.11; Linux and macOS need native build libraries. See [apps/launcher/README.md](apps/launcher/README.md) and [UPDATES.md](apps/launcher/UPDATES.md) for details. Stable `launcher-v*` tags build Windows x64, macOS arm64 and Linux x64 and publish the release; `launcher-preview-v*` tags publish prereleases; ordinary pushes and pull requests do not build or publish. `server-v*` tags publish the Linux server archive used by `install.sh`.

## Tech stack

- **Monorepo:** pnpm workspaces, Turborepo, Oxlint, Oxfmt, Lefthook, Commitlint
- **Launcher:** Rust, Tokio, native UI framework, Syntect, reqwest
- **Website:** Next.js 16, React 19, Tailwind CSS 4
- **Server:** Node 22+, TypeScript, Fastify, Dockerode, Commander
- **Dashboard:** Astro, React islands, Tailwind CSS 4

## More docs

- [Launcher guide](apps/launcher/README.md)
- [Launcher updates and releases](apps/launcher/UPDATES.md)
- [Release notes](apps/launcher/RELEASE_NOTES.md)
- [Third-party mods and resource packs](apps/launcher/THIRD_PARTY_CONTENT.md)
- [Open VSX themes](apps/launcher/OPEN_VSX_THEMES.md)
- [Editor design](apps/launcher/EDITOR_DESIGN.md)
- [Migration tracker](apps/launcher/MIGRATION_TRACKER.md)
- [Cloud backups](docs/cloud-backups.md)
- [Server hosting](docs/server-hosting.md)

## License

[MIT](LICENSE) © 2026 Sergio Castro.
