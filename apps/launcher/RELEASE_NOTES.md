<!-- industrialis-launcher-release-v1 -->

# Industrialis Launcher 0.9.0

This release adds a Home screen and navigation rail, redesigns the instance library and details sheet, and refreshes the theme gallery.

## Highlights

- Home is the new landing screen, with a full-window backdrop for the selected instance, quick launch controls, account and memory summaries, and shortcuts to Details, Files and Backups. The left and right arrow keys step between instances.
- A persistent navigation rail keeps Home, Instances, Processes, Accounts, Settings and the light/dark switch in one place.
- The instance library switches between Cover grid, Spotlight, Posters and Details list, and remembers the choice. Spotlight features a starred favorite when one is set.
- Library search filters instances by name, group or pack version without changing launch slots or the saved order. Instances still reorder by drag and drop, and Right-click or Shift+F10 opens the instance menu.
- The instance details pane is a draggable, resizable sheet with six section shortcuts (Info, Settings, Logs, Files, Add-ons and Backups), a favorite toggle, and a choice of bundled Dusk, Night, Eclipse and Dawn backgrounds or an imported JPEG, PNG or WebP image.
- Theme cards are clickable across their full area. Saved themes have separate edit and delete buttons, with a confirmation step before deletion.

## Downloads

- Windows x64 installer: **IndustrialisLauncherSetup.exe**. Windows portable: **IndustrialisLauncher-windows-x64.zip**.
- macOS Apple Silicon: **IndustrialisLauncher-macos-arm64.dmg**.
- Linux x64: **IndustrialisLauncher-linux-x64.tar.gz**. Requires a graphical desktop, Vulkan or OpenGL drivers, Fontconfig and X11/Wayland libraries.
- The installed Windows launcher supports in-app updates and channel switches. Download the matching build manually on portable Windows, Linux, and macOS.

## Known limitations

The limitations documented for 0.4.0 still apply, including unsigned Windows binaries, ad-hoc-signed and non-notarized macOS builds, and incomplete physical IME/accessibility, macOS lifecycle, Wayland, and older-OS acceptance. Google Drive still needs a configured desktop OAuth client.

The previous Electron release remains available as [launcher-v0.3.0](https://github.com/SergioJuniorCE/industrialis-launcher/releases/tag/launcher-v0.3.0). For rollback, close the native launcher, back up the existing launcher data directory, uninstall only the native application, then reinstall 0.3.0. Do not delete the data directory or run both launchers against it.
