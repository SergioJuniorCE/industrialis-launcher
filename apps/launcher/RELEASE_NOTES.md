<!-- industrialis-launcher-release-v1 -->

# Industrialis Launcher 0.10.0

The launcher has been rewritten in Blood and BloodUI. It opens your existing instances, worlds, accounts, themes and settings where they are, so there is nothing to import.

## Upgrading

- **Windows, installed:** update from inside the launcher as usual. It closes, installs and opens again.
- **Windows portable, macOS and Linux:** download the new build below and replace the old one. Your data is in another folder and stays.
- **macOS and Linux with Google Drive backups:** connect Google Drive again once. On Windows the connection is kept.

## New

- **Setup for new players:** how to play, the server, the world, the version, signing in and a few extras, while the game downloads. "Run setup again" in Settings makes another instance with it.
- **Your server's version:** the setup asks a GTNH 2.8.4 or 2.9 server which version it runs and installs that one. It also names the server's mods that aren't in the pack.
- **Bring a world:** the setup copies an existing world from a folder or ZIP, and keybinds from another GTNH.
- **Java by itself:** when there is no Java 17 or newer, the launcher downloads Eclipse Temurin 21. Java 8 is no longer picked by mistake.
- **Update in the sidebar** when a newer launcher is out.

## Fixed

- Games with "Use other limits" for memory didn't start on Java 17 and newer.
- Mods you turned off stay off after a pack update.
- An expired Microsoft sign-in asks you to sign in again.
- In-app updates work when the temporary folder has a space in its path, from this version on.

## Changed

- Linux needs Vulkan. OpenGL is no longer supported.
- macOS needs version 15 or later.
- On Linux the launcher doesn't minimize when a game starts.

## Downloads

- Windows x64 installer: **IndustrialisLauncherSetup.exe**. Windows portable: **IndustrialisLauncher-windows-x64.zip**.
- macOS Apple Silicon: **IndustrialisLauncher-macos-arm64.dmg**.
- Linux x64: **IndustrialisLauncher-linux-x64.tar.gz**. Requires a graphical desktop, Vulkan drivers, Fontconfig and X11/Wayland libraries.

## Known limitations

- The Windows builds aren't signed, and the macOS build is ad-hoc signed and not notarized, so the system may warn when you open them.
- macOS, Wayland and real Linux graphics cards have been tried little or not at all.

To go back, install [0.9.0](https://github.com/SergioJuniorCE/industrialis-launcher/releases/tag/launcher-v0.9.0) over this version. It reads the same data. Don't run both at once.
