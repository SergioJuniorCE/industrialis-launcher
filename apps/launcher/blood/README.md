# Launcher in Blood

The desktop launcher, in [Blood](https://blood-lang.org/) and [BloodUI](https://github.com/Mail-0/BloodUI). It replaced the Rust and GPUI launcher and reads the same profile.

| Package   | What's in it                                                                                                                        |
| --------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `core`    | Settings, versions, themes, config files and colors, without touching the system                                                    |
| `backend` | Instances, accounts, Java, installing, launching and following games, mods, resource packs, backups, Google Drive, launcher updates |
| `app`     | The window                                                                                                                          |
| `cli`     | The same backend from a terminal: run it without arguments for its commands                                                         |

Windows is tried the most. On Linux the tests and the packaged launcher pass in a virtual desktop with software Vulkan; a real graphics card and Wayland haven't been tried. Nothing has been tried on macOS, which needs version 15 or later.

## What the Rust launcher had and this one doesn't

- OpenGL on Linux. Vulkan is needed.
- Only on Windows for now: its own title bar, Frosted glass and Mica, file dialogs, dropping files on the window, minimizing when a game starts, the sound when an instance is copied, and the right-click menu. On a Mac, Ctrl+click opens that menu.
- A Google Drive connection made in the Rust launcher is kept on Windows; elsewhere it has to be made again once.

## What it does differently

- Signing in with Microsoft and Google goes through the system's `curl`, because Blood's TLS hasn't been audited.
- The sign-in token is left out of `launch.arg`.
- The first click in a text field selects all of it; the next one places the caret.
- Packs over 4 GB or 65,535 files (ZIP64) can't be installed. No released pack comes close.
- Your own mods can be turned off too, and removing one deletes that file only, not every version of the mod. Mods reach the game when it next starts.
- "Find mods" shows the 20 best matches and always takes the newest version. Modernity's files are added one by one.
- Activity can't cancel an import or a deletion that has begun.
- Themes from Open VSX in the old TextMate format (`.tmTheme`) are left out, the search shows the 20 best matches, and only the theme in use can be edited.
- An instance with a link inside it isn't copied, updated or deleted, and links are left out of a Prism import.
- Change version keeps all your own mods unless you clear them, and counts the pack's mod changes only when you ask with What changes. `update` in the CLI drops only the ones named with `--drop-mod`.
- A picture of your own behind an instance is kept in its full size.
- The Evangelion background has no glow in the middle, and rests while another window is in front.
- A profile gets an extra `.industrialis.lock` file.

## Run it

Needs Blood 0.0.24 on the PATH; on Windows Blood doesn't fetch the right version by itself. From the root of the repository:

```sh
pnpm dev:launcher                                    # build and run
cd apps/launcher/blood && blood test app core backend cli
```

It opens your real launcher profile unless `INDUSTRIALIS_DATA_DIR` names another folder, and plays, installs, updates and saves settings in it.
The first build downloads BloodUI and can take several minutes. Linux needs some libraries first, see [Build on Linux](../README.md#build-on-linux).
