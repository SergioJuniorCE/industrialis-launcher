<!-- industrialis-launcher-release-v1 -->

# Industrialis Launcher 0.8.0

This release adds GTNH tweak setup with file review and undo, an Evangelion theme with an animated hex field backdrop and per-theme fonts, and a searchable settings modal, and it simplifies instance settings.

## Highlights

- New instance setup asks whether to customize GTNH or keep the pack defaults. Choose individual tweaks or a saved profile, and the choice applies to every world in the instance.
- Instance settings → Tweaks shows the actual file values before applying a change, reports settings that are missing, and rejects stale previews. Undo covers the most recent application per instance for the current session and refuses to overwrite later file edits.
- Settings → Config profiles offers 14 searchable tweaks adapted from GTNH Tweaks, targeting GTNH 2.9.2. The raw editor is still available.
- A built-in Evangelion preset (amber on black, vermilion alerts, square corners), plus an animated native hex field backdrop with operation, breach and spread modes. Mode, style, intensity, bands, frame, pointer effects and nameplate text are configured in Appearance.
- Themes can name their own UI and monospace fonts. Barlow Condensed and Share Tech Mono are embedded for the Evangelion preset; other presets keep Segoe UI Variable and Consolas.
- Settings opens as a centered modal over the current page. Escape, the close button or the backdrop returns, focus stays inside the modal, and the sidebar search filters sections and lists matching individual settings, opening and scrolling to the one you pick.
- Instance settings use folder tabs with collapsible sections, and min/max memory now have whole-GB sliders kept in sync with the exact MiB fields.

## Downloads

- Windows x64 installer: **IndustrialisLauncherSetup.exe**. Windows portable: **IndustrialisLauncher-windows-x64.zip**.
- macOS Apple Silicon: **IndustrialisLauncher-macos-arm64.dmg**.
- Linux x64: **IndustrialisLauncher-linux-x64.tar.gz**. Requires a graphical desktop, Vulkan or OpenGL drivers, Fontconfig and X11/Wayland libraries.
- The installed Windows launcher supports in-app updates and channel switches. Download the matching build manually on portable Windows, Linux, and macOS.

## Known limitations

The limitations documented for 0.4.0 still apply, including unsigned Windows binaries, ad-hoc-signed and non-notarized macOS builds, and incomplete physical IME/accessibility, macOS lifecycle, Wayland, and older-OS acceptance. Google Drive still needs a configured desktop OAuth client.

The previous Electron release remains available as [launcher-v0.3.0](https://github.com/SergioJuniorCE/industrialis-launcher/releases/tag/launcher-v0.3.0). For rollback, close the native launcher, back up the existing launcher data directory, uninstall only the native application, then reinstall 0.3.0. Do not delete the data directory or run both launchers against it.
