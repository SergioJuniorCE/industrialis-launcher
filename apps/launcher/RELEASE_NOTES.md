<!-- industrialis-launcher-release-v1 -->

# Industrialis Launcher 0.7.1

This patch release fixes stale pack configs and version labels after updating older instances, hardens pack-cache concurrency and nested-instance updates, and polishes Windows packaging and dialogs.

## Fixes

- Pack updates now re-download the previous pack as a baseline when it has aged out of the 30-day cache, preventing untouched configs such as `microblocks.cfg` from staying on an older pack version and breaking multiplayer connections.
- Pack-owned version markers (`version.txt`, `GTNewHorizons/dreamcraft.cfg`, and `DreamCoreMod.properties`) and `microblocks.cfg` registries stay synchronized with the installed pack across updates, reinstalls, editor saves, and launches while preserving user edits.
- Update baseline snapshots, concurrent pack-cache writes, nested-instance world backups, and update-as-new instance reservations are hardened against races and fallback losses.
- Windows packaging now supports Authenticode signing and rejects delay-loaded external MSVC runtimes, and group dialog confirm buttons match their action.

## Downloads

- Windows x64 installer: **IndustrialisLauncherSetup.exe**. Windows portable: **IndustrialisLauncher-windows-x64.zip**.
- macOS Apple Silicon: **IndustrialisLauncher-macos-arm64.dmg**.
- Linux x64: **IndustrialisLauncher-linux-x64.tar.gz**. Requires a graphical desktop, Vulkan or OpenGL drivers, Fontconfig and X11/Wayland libraries.
- The installed Windows launcher supports in-app updates and channel switches. Download the matching build manually on portable Windows, Linux, and macOS.

## Known limitations

The limitations documented for 0.4.0 still apply, including unsigned Windows binaries, ad-hoc-signed and non-notarized macOS builds, and incomplete physical IME/accessibility, macOS lifecycle, Wayland, and older-OS acceptance. Google Drive still needs a configured desktop OAuth client.

The previous Electron release remains available as [launcher-v0.3.0](https://github.com/SergioJuniorCE/industrialis-launcher/releases/tag/launcher-v0.3.0). For rollback, close the native launcher, back up the existing launcher data directory, uninstall only the native application, then reinstall 0.3.0. Do not delete the data directory or run both launchers against it.
