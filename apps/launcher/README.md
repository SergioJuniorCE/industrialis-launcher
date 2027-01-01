# Industrialis Launcher

The desktop app, written in [Blood](https://github.com/anomalyco/blood) and drawn with
[BloodUI](https://github.com/Mail-0/BloodUI). Until 0.9.0 it was written in Rust; that code is in the
history of this repository.

- [What works, what doesn't and how it's built](blood/README.md)
- [Updates and releases](UPDATES.md)
- [Profile files](PERSISTENCE.md), including [instance sync](PERSISTENCE.md#instance-sync)
- [Third-party mods and resource packs](THIRD_PARTY_CONTENT.md)
- [Open VSX themes](OPEN_VSX_THEMES.md)
- [Release notes](RELEASE_NOTES.md)

## Layout

```text
apps/launcher/
  blood/
    core/      settings, versions, themes and config files, without touching the system
    backend/   accounts, Java, installing, launching, instances, backups
    app/       the window
    cli/       the same backend from a terminal
  assets/      the pictures the window shows, shipped beside the program
  packaging/   the Windows installer
```

## Commands

These need Blood 0.0.24 on the PATH. On Windows it doesn't fetch the right version by itself.

```bash
pnpm --filter @industrialis/launcher dev      # build once and run
pnpm --filter @industrialis/launcher build
pnpm --filter @industrialis/launcher test
pnpm build:launcher:release                   # packages for this system, in dist/
```

Set `INDUSTRIALIS_DATA_DIR` to keep development away from your own instances.

## Build on Linux

Blood leaves the window or its text out without a word when it finds no headers for them, so packaging
checks the result. On Ubuntu 22.04 or later:

```bash
# Blood needs clang 19 or later: https://apt.llvm.org
sudo apt-get install -y libwayland-dev libxkbcommon-dev libxcb1-dev libxcb-randr0-dev libfreetype-dev libharfbuzz-dev libfontconfig-dev libdbus-1-dev mesa-vulkan-drivers libvulkan1 fontconfig
sudo sh scripts/setup-linux-build.sh          # wgpu-native, in /usr/local
```

The window needs Vulkan; OpenGL is no longer supported. Without a graphics card, Mesa's software Vulkan
(`mesa-vulkan-drivers`) works.

## Signing release packages

The packager accepts signing credentials from the build machine. The hosted
release workflow still produces unsigned Windows and ad-hoc-signed macOS
packages until publisher credentials are configured. Use a fresh output
directory when building signed artifacts locally.

- **Windows x64.** Set `INDUSTRIALIS_WINDOWS_SIGNER` to the absolute path of a
  local PowerShell script. The script receives one executable path and signs it
  in place with the publisher's Authenticode credential and a trusted timestamp.
  Run `node scripts/build-launcher.mjs --channel stable --out <directory>` from
  the repository root. The packager checks the launcher, the generated NSIS
  uninstaller and the installer, and requires a valid, timestamped signature on
  each. Run `powershell -NoProfile -ExecutionPolicy RemoteSigned -File
scripts/verify-windows-artifacts.ps1 -Channel stable -ArtifactDirectory
<directory> -Signed` to verify the ZIP
  and installer before distribution. [Microsoft SignTool documentation](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)
- **macOS arm64.** Install the Developer ID Application identity and private
  key in the build machine's Keychain. Use `xcrun notarytool store-credentials`
  to configure an Apple notary credential profile on that machine. Set
  `INDUSTRIALIS_MACOS_SIGN_IDENTITY` to the signing identity and
  `INDUSTRIALIS_MACOS_NOTARY_PROFILE` to the profile name. Run the same stable
  packaging command from the repository root. It signs the app with hardened
  runtime, signs the DMG, waits for Apple to accept it, and staples and validates
  the ticket before exporting the DMG. [Apple notarization documentation](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)
