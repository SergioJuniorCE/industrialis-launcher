# Open VSX themes

Open **Settings > Get more from Open VSX** and search by a theme or publisher name.
The 20 best matches are shown.

A package can contribute several variants. Each becomes a Saved theme, with its
own dark/light mode. Applying a variant selects that mode. Saved themes remain
usable offline and after restarting. Select, edit, clone and delete use the existing
custom-theme controls. Existing preferences and unknown fields are preserved.
Package updates are explicit: repeat a search, then choose Update when the registry
reports a new version. Updating replaces matching variants without adding another
copy per version, preserving unrelated saved-theme extension fields. Variants no
longer contributed by an updated package remain saved until explicitly deleted.

## Native theme conversion

VS Code workbench colors map to native launcher surfaces, buttons, borders,
selection and text. Missing or invalid colors use the corresponding built-in
Monochrome mode. Hex RGB/RGBA and short hex colors are supported; transparency is
composited over the corresponding surface. The launcher keeps its own layout,
and controls.

The file editor doesn't color text, so a theme's `tokenColors` are kept but not shown.

JSON/JSONC includes are resolved within the package. Themes in the old XML
`.tmTheme` format are left out. Icon themes, grammar extensions, semantic-token colors requiring a
language server, extension commands and runtime-generated themes are outside this
static color-theme integration. Theme packs without declared static color-theme
contributions show an error.

## Downloads and storage

The backend uses the public Open VSX API and pins the search result's version.
HTTPS downloads follow the registry's content host, and the VSIX must match the
registry's SHA-256 before theme parsing. ZIP paths, duplicate entries, links,
include cycles, item counts and sizes are checked. Extension code is never run.
Downloads stay in memory; the VSIX is not extracted or retained on disk.

Only resolved theme JSON, native colors and provenance (publisher, extension,
version, source page, registry checksum and license identifier) are stored in the
existing `launcher-settings.json` custom presets. The importer bounds a package
to 16 MiB compressed/64 MiB declared expanded data, each selected theme file to
2 MiB, and one converted bundle to 4 MiB. The browser rejects imports taking all
saved themes above 8 MiB. Fetch/parse failures leave saved settings unchanged;
a failed save is reported and can be tried again.

Implementation: `core/` and `backend/themes.blood` under `blood/`.

Sources: [Open VSX Registry API](https://github.com/eclipse-openvsx/openvsx/wiki/Registry-API)
and [VS Code color themes](https://code.visualstudio.com/api/extension-guides/color-theme).

## Verification

`blood test backend core`, from `apps/launcher/blood`, covers reading theme packages,
inheritance, unsafe paths, mismatched packages and converting colors.
