# Launcher in Blood

A port of the desktop launcher from Rust and GPUI to [Blood](https://blood-lang.org/) and [BloodUI](https://github.com/Mail-0/BloodUI). It is not finished: the Rust crates in `../crates` are still the launcher that ships.

| Package   | Done                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Not done                                                             |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `core`    | All of the Rust `core` crate                                                                                                                                                                                                                                                                                                                                                                                                                             |                                                                      |
| `backend` | Instances, groups, settings, mods, Java detection, offline accounts, launching and following games, their logs, the list of world backups, installing, updating, reinstalling, copying and deleting instances, keybind and resource pack sync, Prism import, mods from Modrinth and the GTNH add-ons, resource packs from Modernity, instance pictures, the game's files, config profiles, your own themes and ones from Open VSX                        | Microsoft and Google sign-in, Google Drive backups, launcher updates |
| `app`     | Home with Play and Stop, Instances with groups, New instance, Change version, Import from Prism, Accounts, launcher settings (themes, the Evangelion theme's animated background, default Java, window size and launch keys), Activity, an instance's settings, mods, resource packs, files with a text editor and config profiles, backups and log (also with the warning about a Linux Java that can't open windows), `Ctrl+1` to `Ctrl+9` for playing | Window controls, window materials, dropping files on the window      |
| `cli`     | `detect-java`, `list-instances`, `list-versions`, `list-mods`, `test-java`, `verify-profile`, `refresh-sizes`, `ps`, `show-settings`, `list-accounts`, `create-offline-account`, `enable-mod`, `disable-mod`, `launch`, `kill`, `install`, `update`, `reinstall`, `preview-update`                                                                                                                                                                       | `ms-login`, `check-launcher-update`, `preset-status`, `apply-preset` |

There is no packaging or CI. Only Windows has been tried.

Differences from the Rust launcher:

- An instance that uses a Microsoft account doesn't start; sign-in stays with the Rust launcher because Blood's TLS hasn't been audited.
- An instance's settings leave out what does nothing here yet: minimizing the launcher when a game starts (BloodUI can't) and Google Drive backups. Values set in the Rust launcher are kept.
- The first click in a text field selects all of it; the next one places the caret. Text can't be selected with the mouse.
- The file editor edits one line at a time: a selection stays within its line, undo too, and nothing is colored. Forge configs can also be edited as settings, where lists still open as text. Text that isn't saved is lost when the window closes.
- An edited file is saved in the game's folder only, unless the launcher already keeps a copy of it for you. Updating keeps it, reinstalling resets it.
- Packs over 4 GB or 65,535 files (ZIP64) can't be installed. No released pack comes close.
- Mods, resource packs and pictures are added by pasting a path, or through their folder; BloodUI has no file dialog on Windows. Mods reach the game when it next starts, not right away.
- Your own mods can be turned off too, and removing one deletes that file only, not every version of the mod.
- Without a picture an instance shows its first letter, and there is no shared library of pictures.
- "Find mods" shows the 20 best matches and always takes the newest version. Modernity's files are added one by one.
- Activity can't cancel an import or a deletion that has begun.
- Themes from Open VSX in the old TextMate format (`.tmTheme`) are left out, the search shows the 20 best matches, and only the theme in use can be edited.
- An instance with a link inside it isn't copied or deleted either, and links are left out of a Prism import.
- Change version lists your own mods, all kept unless you clear them, and counts the new, changed and removed pack mods only when you ask with What changes; the Rust launcher always does before an update. Changed means another file; the Rust launcher counts every mod both versions have. Your own mods aren't counted. `preview-update` in this CLI prints the Rust launcher's numbers, also without your own mods. `update` in this CLI drops only the ones named with `--drop-mod`; the Rust CLI drops the ones not named with `--keep-mod`.
- An instance with a link inside it isn't updated, because the link would be lost.
- The Evangelion background has no glow in the middle, so in Operation hexagons only light up for the mouse. It rests while another window is in front, so it costs nothing during a game. Its plates have no glow around them, and their text is saved with a button.
- A profile gets an extra `.industrialis.lock` file.

## Run it

Needs Blood 0.0.23. From this folder, in Git Bash:

```sh
blood test app core backend cli
blood build --dev industrialis.app.main -o ../../../out/industrialis-blood.exe
INDUSTRIALIS_ASSETS_DIR=../crates/app/assets ../../../out/industrialis-blood.exe
```

It opens your real launcher profile unless `INDUSTRIALIS_DATA_DIR` names another folder, and plays, installs, updates and saves settings in it. The Rust launcher and this one can share a profile, but not at the same time.
The first `blood pkg lock` or build downloads BloodUI and can take several minutes.
