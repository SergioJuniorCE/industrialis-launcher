//! Port of `electron/backend/migration.ts`: player-data preserve/restore/wipe
//! used by clean reinstalls and pack updates.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::fs_utils::{copy_tree, exists, remove_if_exists};

pub const PRESERVE_DIR_NAME: &str = ".reinstall-preserve";

const PRESERVE_DIRS: [&str; 11] = [
    "backups",
    "ESM",
    "journeymap",
    "resourcepacks",
    "saves",
    "schematics",
    "screenshots",
    "shaderpacks",
    "TCNodeTracker",
    "visualprospecting",
    "serverutilities",
];

const PRESERVE_FILES: [&str; 8] = [
    "shaders.properties",
    "BotaniaVars.dat",
    "localconfig.cfg",
    "options.txt",
    "optionsnf.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
];

const PRESERVE_CONFIGS: [&str; 6] = [
    "vendingmachine/favourites",
    "GregTech/Pollution.cfg",
    "txloader/load/minecraft/sounds/music/menu",
    "gtnhintergalactic.cfg",
    "lwjgl3ify.cfg",
    "tectech.cfg",
];

async fn copy_if_exists(source: &Path, destination: &Path) -> Result<(), anyhow::Error> {
    if !exists(source).await {
        return Ok(());
    }
    remove_if_exists(destination).await?;
    copy_tree(source, destination).await
}

/// Mirrors `backupPlayerData`.
pub async fn backup_player_data(instance: &Path, preserve: &Path) -> Result<(), anyhow::Error> {
    remove_if_exists(preserve).await?;
    tokio::fs::create_dir_all(preserve).await?;
    copy_if_exists(
        &instance.join("instance.json"),
        &preserve.join("instance.json"),
    )
    .await?;
    copy_if_exists(
        &instance.join("persistent-minecraft"),
        &preserve.join("persistent-minecraft"),
    )
    .await?;
    let icons = preserve.join("launcher-icons");
    tokio::fs::create_dir_all(&icons).await?;
    if let Ok(mut entries) = tokio::fs::read_dir(instance).await {
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("instance-icon") {
                copy_if_exists(&entry.path(), &icons.join(&name)).await?;
            }
        }
    }
    let minecraft = instance.join(".minecraft");
    if !exists(&minecraft).await {
        return Ok(());
    }
    let preserve_minecraft = preserve.join("minecraft");
    for name in PRESERVE_DIRS {
        copy_if_exists(&minecraft.join(name), &preserve_minecraft.join(name)).await?;
    }
    for name in PRESERVE_FILES {
        copy_if_exists(&minecraft.join(name), &preserve_minecraft.join(name)).await?;
    }
    for rel in PRESERVE_CONFIGS {
        copy_if_exists(
            &minecraft.join("config").join(rel),
            &preserve_minecraft.join("config").join(rel),
        )
        .await?;
    }
    Ok(())
}

/// Mirrors `restorePlayerData`.
pub async fn restore_player_data(instance: &Path, preserve: &Path) -> Result<(), anyhow::Error> {
    copy_if_exists(
        &preserve.join("instance.json"),
        &instance.join("instance.json"),
    )
    .await?;
    copy_if_exists(
        &preserve.join("persistent-minecraft"),
        &instance.join("persistent-minecraft"),
    )
    .await?;
    let icons = preserve.join("launcher-icons");
    if let Ok(mut entries) = tokio::fs::read_dir(&icons).await {
        while let Some(entry) = entries.next_entry().await? {
            copy_if_exists(&entry.path(), &instance.join(entry.file_name())).await?;
        }
    }
    let minecraft = instance.join(".minecraft");
    tokio::fs::create_dir_all(&minecraft).await?;
    let preserve_minecraft = preserve.join("minecraft");
    if !exists(&preserve_minecraft).await {
        return Ok(());
    }
    for name in PRESERVE_DIRS {
        copy_if_exists(&preserve_minecraft.join(name), &minecraft.join(name)).await?;
    }
    for name in PRESERVE_FILES {
        copy_if_exists(&preserve_minecraft.join(name), &minecraft.join(name)).await?;
    }
    for rel in PRESERVE_CONFIGS {
        copy_if_exists(
            &preserve_minecraft.join("config").join(rel),
            &minecraft.join("config").join(rel),
        )
        .await?;
    }
    Ok(())
}

/// Restore player data from an intact previous instance kept as the update
/// rollback copy. Unlike [`restore_player_data`], the source has the live
/// instance layout instead of the `.reinstall-preserve` layout.
pub async fn restore_player_data_from_instance(
    instance: &Path,
    previous: &Path,
) -> Result<(), anyhow::Error> {
    copy_if_exists(
        &previous.join("instance.json"),
        &instance.join("instance.json"),
    )
    .await?;
    copy_if_exists(
        &previous.join("persistent-minecraft"),
        &instance.join("persistent-minecraft"),
    )
    .await?;
    if let Ok(mut entries) = tokio::fs::read_dir(previous).await {
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("instance-icon") {
                copy_if_exists(&entry.path(), &instance.join(&name)).await?;
            }
        }
    }
    let previous_minecraft = previous.join(".minecraft");
    if !exists(&previous_minecraft).await {
        return Ok(());
    }
    let minecraft = instance.join(".minecraft");
    for name in PRESERVE_DIRS {
        copy_if_exists(&previous_minecraft.join(name), &minecraft.join(name)).await?;
    }
    for name in PRESERVE_FILES {
        copy_if_exists(&previous_minecraft.join(name), &minecraft.join(name)).await?;
    }
    for rel in PRESERVE_CONFIGS {
        copy_if_exists(
            &previous_minecraft.join("config").join(rel),
            &minecraft.join("config").join(rel),
        )
        .await?;
    }
    Ok(())
}

/// Merge the previous instance's config and script files into a freshly
/// installed pack. Files that still match the old pack are left to the new
/// pack; only user-modified or user-created files are copied over. When the
/// previous pack is unavailable, every user file is kept.
pub async fn restore_modified_configs(
    instance: &Path,
    previous: &Path,
    previous_pack: Option<&Path>,
) -> Result<usize, anyhow::Error> {
    let instance = instance.to_path_buf();
    let previous = previous.to_path_buf();
    let previous_pack = previous_pack.map(Path::to_path_buf);
    tokio::task::spawn_blocking(move || {
        let mut restored = 0;
        for rel in ["config", "scripts"] {
            restored += merge_user_tree(&instance, &previous, previous_pack.as_deref(), rel)?;
        }
        Ok(restored)
    })
    .await?
}

fn merge_user_tree(
    instance: &Path,
    previous: &Path,
    previous_pack: Option<&Path>,
    rel: &str,
) -> Result<usize, anyhow::Error> {
    let source = previous.join(".minecraft").join(rel);
    if !source.is_dir() {
        return Ok(0);
    }
    let destination_root = instance.join(".minecraft").join(rel);
    let case_insensitive = is_dir_case_insensitive(&destination_root);
    let mut restored = 0;
    for entry in walkdir::WalkDir::new(&source).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry.path().strip_prefix(&source)?;
        let relative_config =
            (rel == "config").then(|| relative.to_string_lossy().replace('\\', "/"));
        let is_version_label = relative_config
            .as_deref()
            .is_some_and(|p| matches_config_path(p, PACK_VERSION_LABEL, case_insensitive));
        if is_version_label {
            continue;
        }
        let is_version_config = relative_config
            .as_deref()
            .is_some_and(|p| matches_config_path(p, PACK_VERSION_CONFIG, case_insensitive));
        let is_microblocks = relative_config
            .as_deref()
            .is_some_and(|p| matches_config_path(p, MICROBLOCKS_CONFIG, case_insensitive));

        let user = std::fs::read(entry.path())?;
        let baseline_bytes = match previous_pack {
            Some(pack) => read_baseline_file(pack, rel, relative, case_insensitive)?,
            None => None,
        };
        if let Some(base) = baseline_bytes.as_deref() {
            if bytes_equal_for_config(&user, base, relative) {
                continue;
            }
            // If the user's dreamcraft.cfg only differs from the baseline in
            // ModPackVersion, keep the new pack's defaults wholesale.
            if is_version_config {
                let normalized = merge_pack_version_config(&user, base);
                if bytes_equal_for_config(&normalized, base, relative) {
                    continue;
                }
            }
        }

        let destination = if is_version_config && case_insensitive {
            resolve_canonical_or_existing(&destination_root, PACK_VERSION_CONFIG, relative)
        } else if is_microblocks && case_insensitive {
            resolve_canonical_or_existing(&destination_root, MICROBLOCKS_CONFIG, relative)
        } else {
            destination_root.join(relative)
        };

        if is_version_config {
            if !destination.is_file() {
                // Do not inject a stale dreamcraft.cfg into a target pack that
                // does not ship one.
                continue;
            }
            let pack = std::fs::read(&destination)?;
            let merged = merge_pack_version_config(&user, &pack);
            if merged != pack {
                std::fs::write(&destination, merged)?;
                restored += 1;
            }
            continue;
        }

        if is_microblocks && destination.is_file() {
            let pack = std::fs::read(&destination)?;
            let merged = merge_microblocks_config(&user, &pack, baseline_bytes.as_deref());
            if merged != pack {
                std::fs::write(&destination, merged)?;
                restored += 1;
            }
            continue;
        }

        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if destination.is_file() && std::fs::read(&destination)? == user {
            continue;
        }
        std::fs::copy(entry.path(), &destination)?;
        restored += 1;
    }
    Ok(restored)
}

// The in-game pack version and server-required microblock registry come from
// these files; they must stay compatible with the installed pack even when
// user configs or persistent overlays are restored.
pub(crate) const PACK_VERSION_LABEL: &str = "txloader/load/mainmenu/version.txt";
pub(crate) const PACK_VERSION_CONFIG: &str = "GTNewHorizons/dreamcraft.cfg";
pub(crate) const MICROBLOCKS_CONFIG: &str = "microblocks.cfg";
const GADOMANCY_CONFIG: &str = "gadomancy.cfg";
const PACK_VERSION_KEY: &[u8] = b"ModPackVersion";

/// Probe whether the filesystem containing `dir` treats ASCII path names
/// case-insensitively. Falls back to platform defaults if probing is not
/// possible.
pub(crate) fn is_dir_case_insensitive(dir: &Path) -> bool {
    let mut probe_root = Some(dir);
    while let Some(candidate) = probe_root {
        if candidate.is_dir() {
            let token = format!("{}-{}", std::process::id(), uuid::Uuid::new_v4());
            let lower = candidate.join(format!(".industrialis-case-probe-a-{token}"));
            let upper = candidate.join(format!(".industrialis-case-probe-A-{token}"));
            if let Ok(file) = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&lower)
            {
                drop(file);
                let insensitive = std::fs::symlink_metadata(&upper).is_ok();
                let _ = std::fs::remove_file(&lower);
                return insensitive;
            }
            break;
        }
        probe_root = candidate.parent();
    }
    cfg!(any(windows, target_os = "macos"))
}

pub(crate) fn matches_config_path(rel_slash: &str, canonical: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        rel_slash.eq_ignore_ascii_case(canonical)
    } else {
        rel_slash == canonical
    }
}

fn resolve_canonical_or_existing(root: &Path, canonical: &str, relative: &Path) -> PathBuf {
    let canonical_path = root.join(canonical);
    if canonical_path.is_file() {
        canonical_path
    } else {
        root.join(relative)
    }
}

fn read_file_if_exists(path: &Path) -> Result<Option<Vec<u8>>, anyhow::Error> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Read the baseline file with the same precedence that
/// `prepare_instance_configs(true)` applies on install: for `config`, root
/// `config/` overlays `.minecraft/config/`, and `gadomancy.cfg` receives the
/// launcher's `ancientStoneRecipes` rewrite.
fn read_baseline_file(
    pack: &Path,
    rel: &str,
    relative: &Path,
    case_insensitive: bool,
) -> Result<Option<Vec<u8>>, anyhow::Error> {
    let candidates = if rel == "config" {
        [
            pack.join("config").join(relative),
            pack.join(".minecraft").join("config").join(relative),
        ]
    } else {
        [
            pack.join(".minecraft").join(rel).join(relative),
            pack.join(rel).join(relative),
        ]
    };
    let mut found = None;
    for candidate in candidates {
        if let Some(bytes) = read_file_if_exists(&candidate)? {
            found = Some(bytes);
            break;
        }
    }
    let Some(mut bytes) = found else {
        return Ok(None);
    };
    if rel == "config"
        && matches_config_path(
            &relative.to_string_lossy().replace('\\', "/"),
            GADOMANCY_CONFIG,
            case_insensitive,
        )
    {
        bytes = replace_bytes(
            &bytes,
            b"B:ancientStoneRecipes=false",
            b"B:ancientStoneRecipes=true",
        );
    }
    Ok(Some(bytes))
}

fn replace_bytes(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(replacement);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

fn is_known_text_config(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "cfg"
            | "properties"
            | "txt"
            | "json"
            | "zs"
            | "ini"
            | "toml"
            | "yml"
            | "yaml"
            | "csv"
            | "lang"
            | "xml"
            | "conf"
    )
}

fn normalize_line_endings(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 1;
            }
            out.push(b'\n');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    out
}

fn bytes_equal_for_config(a: &[u8], b: &[u8], path: &Path) -> bool {
    a == b || (is_known_text_config(path) && normalize_line_endings(a) == normalize_line_endings(b))
}

/// Split `bytes` into `(line_start, content_end, line_end)` tuples supporting
/// CRLF (`\r\n`), LF (`\n`), and CR-only (`\r`) endings without requiring UTF-8.
fn split_lines_bytes(bytes: &[u8]) -> Vec<(usize, usize, usize)> {
    let mut lines = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && bytes[i] != b'\r' && bytes[i] != b'\n' {
            i += 1;
        }
        let content_end = i;
        if i < bytes.len() {
            if bytes[i] == b'\r' {
                i += 1;
                if i < bytes.len() && bytes[i] == b'\n' {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        lines.push((start, content_end, i));
    }
    lines
}

fn detect_newline(bytes: &[u8]) -> &'static [u8] {
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\r' {
            return if bytes.get(i + 1) == Some(&b'\n') {
                b"\r\n"
            } else {
                b"\r"
            };
        }
        if b == b'\n' {
            return b"\n";
        }
    }
    b"\n"
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes[start..]
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map(|idx| start + idx + 1)
        .unwrap_or(start);
    &bytes[start..end]
}

fn leading_indent(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .position(|b| *b != b' ' && *b != b'\t')
        .unwrap_or(bytes.len());
    &bytes[..end]
}

struct ForgeVersionField {
    section: Vec<String>,
    value_range: Range<usize>,
    value: Vec<u8>,
}

struct ForgeSectionSpan {
    section: Vec<String>,
    close_line_start: usize,
    body_indent: Vec<u8>,
}

struct ForgeScan {
    version_fields: Vec<ForgeVersionField>,
    sections: Vec<ForgeSectionSpan>,
}

/// Scan Forge `.cfg` bytes for `S:ModPackVersion` properties and section spans
/// while leaving arbitrary non-UTF-8 bytes intact.
fn scan_forge_version_fields(bytes: &[u8]) -> ForgeScan {
    let mut section_stack: Vec<(String, Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    let mut version_fields = Vec::new();
    let mut sections = Vec::new();
    let mut in_multiline = false;

    for (start, content_end, _) in split_lines_bytes(bytes) {
        let line = &bytes[start..content_end];
        let trimmed = trim_ascii(line);
        if in_multiline {
            if trimmed == b">" {
                in_multiline = false;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with(b"#") {
            continue;
        }
        if trimmed.ends_with(b"{") {
            let raw_name = trim_ascii(&trimmed[..trimmed.len() - 1]);
            let unquoted = raw_name
                .strip_prefix(b"\"")
                .and_then(|s| s.strip_suffix(b"\""))
                .unwrap_or(raw_name);
            let name = String::from_utf8_lossy(unquoted).into_owned();
            let mut default_indent = leading_indent(line).to_vec();
            default_indent.extend_from_slice(b"    ");
            section_stack.push((name, default_indent, None));
            continue;
        }
        if trimmed == b"}" {
            let path: Vec<String> = section_stack.iter().map(|(n, _, _)| n.clone()).collect();
            if let Some((_, default_indent, seen_indent)) = section_stack.pop() {
                sections.push(ForgeSectionSpan {
                    section: path,
                    close_line_start: start,
                    body_indent: seen_indent.unwrap_or(default_indent),
                });
            }
            continue;
        }
        if section_stack.is_empty() {
            continue;
        }
        let indent = leading_indent(line);
        if let Some((_, _, seen_indent)) = section_stack.last_mut() {
            if seen_indent.is_none() {
                *seen_indent = Some(indent.to_vec());
            }
        }
        let p_start = indent.len();
        if line.len() < p_start + 2
            || !matches!(line[p_start], b'B' | b'I' | b'S' | b'D')
            || line[p_start + 1] != b':'
        {
            continue;
        }
        let kind = line[p_start];
        let rest_start = p_start + 2;
        let (key_bytes, after_key) = if line.get(rest_start) == Some(&b'"') {
            let Some(rel_end) = line[rest_start + 1..].iter().position(|&b| b == b'"') else {
                continue;
            };
            let key_end = rest_start + 1 + rel_end;
            (&line[rest_start + 1..key_end], key_end + 1)
        } else {
            let Some(rel_op) = line[rest_start..].iter().position(|&b| b == b'=' || b == b'<')
            else {
                continue;
            };
            let op_pos = rest_start + rel_op;
            (trim_ascii(&line[rest_start..op_pos]), op_pos)
        };
        let op_offset = line[after_key..]
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .map(|idx| after_key + idx);
        let Some(op_pos) = op_offset else {
            continue;
        };
        if line[op_pos] == b'<' {
            if trim_ascii(&line[op_pos + 1..]).is_empty() {
                in_multiline = true;
            }
            continue;
        }
        if line[op_pos] != b'=' {
            continue;
        }
        if kind != b'S' || key_bytes != PACK_VERSION_KEY {
            continue;
        }
        let raw_val = &line[op_pos + 1..];
        let trimmed_val = trim_ascii(raw_val);
        let leading = if trimmed_val.is_empty() {
            0
        } else {
            raw_val
                .iter()
                .position(|b| !b.is_ascii_whitespace())
                .unwrap_or(raw_val.len())
        };
        let val_start = start + op_pos + 1 + leading;
        let val_end = val_start + trimmed_val.len();
        let path: Vec<String> = section_stack.iter().map(|(n, _, _)| n.clone()).collect();
        version_fields.push(ForgeVersionField {
            section: path,
            value_range: val_start..val_end,
            value: trimmed_val.to_vec(),
        });
    }

    ForgeScan {
        version_fields,
        sections,
    }
}

/// Merge `S:ModPackVersion` values from `pack` into `user` by Forge section,
/// preserving user indentation, line endings (LF, CRLF, or CR-only), and
/// non-UTF-8 bytes outside the replaced value spans.
pub(crate) fn merge_pack_version_config(user: &[u8], pack: &[u8]) -> Vec<u8> {
    let pack_scan = scan_forge_version_fields(pack);
    if pack_scan.version_fields.is_empty() {
        return user.to_vec();
    }
    // Forge's Configuration parser lets the last duplicate property in a
    // section win.
    let mut pack_order: Vec<Vec<String>> = Vec::new();
    let mut pack_values: HashMap<Vec<String>, Vec<u8>> = HashMap::new();
    for field in pack_scan.version_fields {
        if !pack_values.contains_key(&field.section) {
            pack_order.push(field.section.clone());
        }
        pack_values.insert(field.section, field.value);
    }

    let user_scan = scan_forge_version_fields(user);
    if user_scan.sections.is_empty() && user_scan.version_fields.is_empty() {
        return pack.to_vec();
    }

    let newline = detect_newline(user);
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    let mut appended_sections: Vec<(Vec<String>, Vec<u8>)> = Vec::new();

    for section in pack_order {
        let pack_value = &pack_values[&section];
        let mut matched_any = false;
        for field in &user_scan.version_fields {
            if field.section == section {
                edits.push((
                    field.value_range.start,
                    field.value_range.end,
                    pack_value.clone(),
                ));
                matched_any = true;
            }
        }
        if matched_any {
            continue;
        }
        if let Some(span) = user_scan.sections.iter().rev().find(|s| s.section == section) {
            let mut insertion = Vec::new();
            insertion.extend_from_slice(&span.body_indent);
            insertion.extend_from_slice(b"S:ModPackVersion=");
            insertion.extend_from_slice(pack_value);
            insertion.extend_from_slice(newline);
            edits.push((span.close_line_start, span.close_line_start, insertion));
        } else {
            appended_sections.push((section, pack_value.clone()));
        }
    }

    edits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = user.to_vec();
    for (start, end, replacement) in edits {
        out.splice(start..end, replacement);
    }

    if !appended_sections.is_empty() {
        if !out.is_empty() && !out.ends_with(b"\n") && !out.ends_with(b"\r") {
            out.extend_from_slice(newline);
        }
        for (section, pack_value) in appended_sections {
            for (depth, name) in section.iter().enumerate() {
                for _ in 0..depth {
                    out.extend_from_slice(b"    ");
                }
                if name.bytes().any(|b| b.is_ascii_whitespace()) {
                    out.push(b'"');
                    out.extend_from_slice(name.as_bytes());
                    out.push(b'"');
                } else {
                    out.extend_from_slice(name.as_bytes());
                }
                out.extend_from_slice(b" {");
                out.extend_from_slice(newline);
            }
            for _ in 0..section.len() {
                out.extend_from_slice(b"    ");
            }
            out.extend_from_slice(b"S:ModPackVersion=");
            out.extend_from_slice(&pack_value);
            out.extend_from_slice(newline);
            for depth in (0..section.len()).rev() {
                for _ in 0..depth {
                    out.extend_from_slice(b"    ");
                }
                out.push(b'}');
                out.extend_from_slice(newline);
            }
        }
    }
    out
}

/// Merge `config/microblocks.cfg` so every registry entry required by `pack`
/// is always present while retaining custom entries the user added.
/// When `baseline` is available, entries that belonged only to the old pack
/// are dropped instead of carried forward.
pub(crate) fn merge_microblocks_config(
    user: &[u8],
    pack: &[u8],
    baseline: Option<&[u8]>,
) -> Vec<u8> {
    let active_entries = |bytes: &[u8]| -> HashSet<Vec<u8>> {
        split_lines_bytes(bytes)
            .into_iter()
            .filter_map(|(s, e, _)| {
                let t = trim_ascii(&bytes[s..e]);
                (!t.is_empty() && !t.starts_with(b"#")).then(|| t.to_vec())
            })
            .collect()
    };
    let pack_entries = active_entries(pack);
    let baseline_entries = baseline.map(active_entries);
    let mut seen_extra = HashSet::new();
    let mut extras: Vec<Vec<u8>> = Vec::new();
    for (s, e, _) in split_lines_bytes(user) {
        let t = trim_ascii(&user[s..e]);
        if t.is_empty() || t.starts_with(b"#") {
            continue;
        }
        if pack_entries.contains(t) {
            continue;
        }
        if baseline_entries.as_ref().is_some_and(|b| b.contains(t)) {
            continue;
        }
        if seen_extra.insert(t.to_vec()) {
            extras.push(t.to_vec());
        }
    }
    if extras.is_empty() {
        return pack.to_vec();
    }
    let newline = detect_newline(pack);
    let mut out = pack.to_vec();
    if !out.is_empty() && !out.ends_with(b"\n") && !out.ends_with(b"\r") {
        out.extend_from_slice(newline);
    }
    for entry in extras {
        out.extend_from_slice(&entry);
        out.extend_from_slice(newline);
    }
    out
}

/// Mirrors `wipeInstanceForReinstall`: delete everything except `preserve`.
pub async fn wipe_instance_for_reinstall(
    instance: &Path,
    preserve: &Path,
) -> Result<(), anyhow::Error> {
    let preserve: PathBuf = preserve.to_path_buf();
    let Ok(mut entries) = tokio::fs::read_dir(instance).await else {
        return Ok(());
    };
    while let Some(entry) = entries.next_entry().await? {
        if entry.path() != preserve {
            remove_if_exists(&entry.path()).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_instance(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "industrialis-migration-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn preserves_and_restores_player_data() {
        let instance = temp_instance("cycle");
        let game = instance.join(".minecraft");
        tokio::fs::create_dir_all(game.join("saves").join("world"))
            .await
            .unwrap();
        tokio::fs::write(game.join("saves").join("world").join("level.dat"), "save")
            .await
            .unwrap();
        tokio::fs::write(game.join("options.txt"), "opts")
            .await
            .unwrap();
        tokio::fs::write(instance.join("instance-icon.png"), "icon")
            .await
            .unwrap();
        tokio::fs::write(instance.join("instance.json"), "{}")
            .await
            .unwrap();

        let preserve = instance.join(PRESERVE_DIR_NAME);
        backup_player_data(&instance, &preserve).await.unwrap();
        assert!(preserve
            .join("minecraft")
            .join("saves")
            .join("world")
            .join("level.dat")
            .exists());
        assert!(preserve
            .join("launcher-icons")
            .join("instance-icon.png")
            .exists());

        wipe_instance_for_reinstall(&instance, &preserve)
            .await
            .unwrap();
        assert!(!game.exists());
        assert!(preserve.exists());

        restore_player_data(&instance, &preserve).await.unwrap();
        assert!(game.join("saves").join("world").join("level.dat").exists());
        assert_eq!(
            tokio::fs::read_to_string(game.join("options.txt"))
                .await
                .unwrap(),
            "opts"
        );
        assert!(instance.join("instance-icon.png").exists());
        assert!(instance.join("instance.json").exists());
    }

    #[tokio::test]
    async fn restores_from_a_previous_instance_layout() {
        let previous = temp_instance("previous-layout");
        let instance = temp_instance("fresh-layout");
        let previous_game = previous.join(".minecraft");
        tokio::fs::create_dir_all(previous_game.join("saves").join("world"))
            .await
            .unwrap();
        tokio::fs::write(
            previous_game.join("saves").join("world").join("level.dat"),
            "save",
        )
        .await
        .unwrap();
        tokio::fs::write(previous_game.join("options.txt"), "opts")
            .await
            .unwrap();
        tokio::fs::write(previous.join("instance-icon.png"), "icon")
            .await
            .unwrap();
        tokio::fs::write(previous.join("instance.json"), "{}")
            .await
            .unwrap();

        restore_player_data_from_instance(&instance, &previous)
            .await
            .unwrap();
        let game = instance.join(".minecraft");
        assert!(game.join("saves").join("world").join("level.dat").exists());
        assert_eq!(
            tokio::fs::read_to_string(game.join("options.txt"))
                .await
                .unwrap(),
            "opts"
        );
        assert!(instance.join("instance-icon.png").exists());
        assert!(instance.join("instance.json").exists());
    }

    #[tokio::test]
    async fn merges_only_user_modified_configs() {
        let root = temp_instance("config-merge");
        let previous = root.join("previous");
        let instance = root.join("instance");
        let pack = root.join("pack");
        tokio::fs::create_dir_all(previous.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(instance.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(pack.join("config"))
            .await
            .unwrap();
        for (path, contents) in [
            (previous.join(".minecraft/config/edited.cfg"), "user value"),
            (previous.join(".minecraft/config/untouched.cfg"), "old default"),
            (previous.join(".minecraft/config/created.cfg"), "user created"),
            (instance.join(".minecraft/config/edited.cfg"), "new default"),
            (instance.join(".minecraft/config/untouched.cfg"), "new default"),
            (pack.join("config/edited.cfg"), "old default"),
            (pack.join("config/untouched.cfg"), "old default"),
        ] {
            tokio::fs::write(path, contents).await.unwrap();
        }
        let restored = restore_modified_configs(&instance, &previous, Some(&pack))
            .await
            .unwrap();
        assert_eq!(restored, 2);
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/edited.cfg"))
                .await
                .unwrap(),
            "user value"
        );
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/untouched.cfg"))
                .await
                .unwrap(),
            "new default"
        );
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/created.cfg"))
                .await
                .unwrap(),
            "user created"
        );
    }

    #[tokio::test]
    async fn keeps_every_config_when_the_previous_pack_is_unavailable() {
        let root = temp_instance("config-fallback");
        let previous = root.join("previous");
        let instance = root.join("instance");
        tokio::fs::create_dir_all(previous.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(instance.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::write(
            previous.join(".minecraft/config/a.cfg"),
            "user value",
        )
        .await
        .unwrap();
        tokio::fs::write(instance.join(".minecraft/config/a.cfg"), "new default")
            .await
            .unwrap();
        let restored = restore_modified_configs(&instance, &previous, None)
            .await
            .unwrap();
        assert_eq!(restored, 1);
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/a.cfg"))
                .await
                .unwrap(),
            "user value"
        );
    }

    #[tokio::test]
    async fn restored_configs_keep_the_new_pack_version() {
        let root = temp_instance("config-version");
        let previous = root.join("previous/.minecraft/config");
        let instance = root.join("instance/.minecraft/config");
        for dir in [&previous, &instance] {
            tokio::fs::create_dir_all(dir.join("GTNewHorizons"))
                .await
                .unwrap();
            tokio::fs::create_dir_all(dir.join("txloader/load/mainmenu"))
                .await
                .unwrap();
        }
        let cfg = "GTNewHorizons/dreamcraft.cfg";
        let label = "txloader/load/mainmenu/version.txt";
        for (path, contents) in [
            (
                previous.join(cfg),
                "a {\r\n    B:Tweak=true\r\n    S:ModPackVersion=2.9.0\r\n}\r\n",
            ),
            (previous.join(label), "GTNH 2.9.0"),
            (
                instance.join(cfg),
                "a {\r\n    B:Tweak=false\r\n    S:ModPackVersion=2.9.2\r\n}\r\n",
            ),
            (instance.join(label), "GTNH 2.9.2"),
        ] {
            tokio::fs::write(path, contents).await.unwrap();
        }
        // No previous pack: every user file is kept, except the version markers.
        restore_modified_configs(&root.join("instance"), &root.join("previous"), None)
            .await
            .unwrap();
        assert_eq!(
            tokio::fs::read_to_string(instance.join(cfg)).await.unwrap(),
            "a {\r\n    B:Tweak=true\r\n    S:ModPackVersion=2.9.2\r\n}\r\n"
        );
        assert_eq!(
            tokio::fs::read_to_string(instance.join(label))
                .await
                .unwrap(),
            "GTNH 2.9.2"
        );
    }

    #[test]
    fn merge_pack_version_config_handles_non_utf8_cr_only_quoted_missing_and_sections() {
        // Non-UTF-8 Windows-1252 comment byte (0xE9 = é), quoted key, custom indentation,
        // another section with the same key name, and multiline block must all stay intact.
        let mut user = Vec::new();
        user.extend_from_slice(b"# Caf\xe9 tweak\r\n");
        user.extend_from_slice(b"general {\r\n");
        user.extend_from_slice(b"    B:Custom=true\r\n");
        user.extend_from_slice(b"  S:\"ModPackVersion\" = 2.9.0  \r\n");
        user.extend_from_slice(b"    S:Multiline <\r\n");
        user.extend_from_slice(b"        S:ModPackVersion=keep-inside-list\r\n");
        user.extend_from_slice(b"     >\r\n");
        user.extend_from_slice(b"}\r\n");
        user.extend_from_slice(b"other {\r\n");
        user.extend_from_slice(b"    S:ModPackVersion=custom-other\r\n");
        user.extend_from_slice(b"}\r\n");

        let pack = b"# Pack \xa7\n\
general {\n\
    S:ModPackVersion=2.9.1\n\
    S:ModPackVersion=2.9.2\n\
}\n";

        let merged = merge_pack_version_config(&user, pack);
        // Non-UTF-8 byte preserved verbatim.
        assert!(merged.starts_with(b"# Caf\xe9 tweak\r\n"));
        // Quoted key, user indentation, and trailing spaces preserved; last pack duplicate wins.
        assert!(merged
            .windows(b"  S:\"ModPackVersion\" = 2.9.2  \r\n".len())
            .any(|w| w == b"  S:\"ModPackVersion\" = 2.9.2  \r\n"));
        // Multiline value and other section untouched.
        assert!(merged
            .windows(b"S:ModPackVersion=keep-inside-list".len())
            .any(|w| w == b"S:ModPackVersion=keep-inside-list"));
        assert!(merged
            .windows(b"S:ModPackVersion=custom-other".len())
            .any(|w| w == b"S:ModPackVersion=custom-other"));

        // CR-only line endings + commented-out key -> reinserts into matching section.
        let cr_user = b"general {\r    # S:ModPackVersion=2.9.0\r    B:Tweak=true\r}\r";
        let cr_merged = merge_pack_version_config(cr_user, pack);
        assert_eq!(
            cr_merged,
            b"general {\r    # S:ModPackVersion=2.9.0\r    B:Tweak=true\r    S:ModPackVersion=2.9.2\r}\r"
        );

        // Duplicate keys inside the same user section are all updated.
        let dup_user = b"general {\n    S:ModPackVersion=2.8.0\n    S:ModPackVersion=2.9.0\n}\n";
        let dup_merged = merge_pack_version_config(dup_user, pack);
        assert_eq!(
            dup_merged,
            b"general {\n    S:ModPackVersion=2.9.2\n    S:ModPackVersion=2.9.2\n}\n"
        );
    }

    #[test]
    fn merge_microblocks_config_adds_new_entries_and_keeps_custom_ones() {
        let old_pack = b"# Header\n\"minecraft:stone\":0\n\"oldmod:removed\":0\n";
        let new_pack = b"# Header\n\"minecraft:stone\":0\n\"etfuturum:black_glazed_terracotta\"\n";

        // Without baseline: untouched old file that is a subset of new_pack returns exact new_pack.
        let subset_user = b"# Header\n\"minecraft:stone\":0\n";
        assert_eq!(
            merge_microblocks_config(subset_user, new_pack, None),
            new_pack
        );

        // Without baseline: custom user entry is preserved alongside new pack entries.
        let custom_user = b"# Header\n\"minecraft:stone\":0\n\"mymod:marble\":0-3\n";
        let merged_no_base = merge_microblocks_config(custom_user, new_pack, None);
        let text = String::from_utf8(merged_no_base).unwrap();
        assert!(text.contains("\"etfuturum:black_glazed_terracotta\""));
        assert!(text.contains("\"mymod:marble\":0-3"));

        // With baseline: removed old-pack entry is dropped while custom entry is preserved.
        let user_with_removed =
            b"# Header\n\"minecraft:stone\":0\n\"oldmod:removed\":0\n\"mymod:marble\":0-3\n";
        let merged_with_base = merge_microblocks_config(user_with_removed, new_pack, Some(old_pack));
        let text = String::from_utf8(merged_with_base).unwrap();
        assert!(text.contains("\"etfuturum:black_glazed_terracotta\""));
        assert!(text.contains("\"mymod:marble\":0-3"));
        assert!(!text.contains("\"oldmod:removed\":0"));
    }

    #[tokio::test]
    async fn baseline_matches_seeded_root_configs_gadomancy_and_line_endings() {
        let root = temp_instance("baseline-fidelity");
        let previous = root.join("previous");
        let instance = root.join("instance");
        let pack = root.join("pack");
        for dir in [
            previous.join(".minecraft/config"),
            instance.join(".minecraft/config"),
            pack.join("config"),
            pack.join(".minecraft/config"),
        ] {
            tokio::fs::create_dir_all(dir).await.unwrap();
        }
        // Root `config/` overlays `.minecraft/config/` during install.
        tokio::fs::write(pack.join(".minecraft/config/seeded.cfg"), "stale nested")
            .await
            .unwrap();
        tokio::fs::write(pack.join("config/seeded.cfg"), "line1\nline2\n")
            .await
            .unwrap();
        tokio::fs::write(
            pack.join(".minecraft/config/gadomancy.cfg"),
            "general {\n    B:ancientStoneRecipes=false\n}\n",
        )
        .await
        .unwrap();

        // User files match installed defaults (seeded + CRLF + gadomancy rewrite).
        tokio::fs::write(
            previous.join(".minecraft/config/seeded.cfg"),
            "line1\r\nline2\r\n",
        )
        .await
        .unwrap();
        tokio::fs::write(
            previous.join(".minecraft/config/gadomancy.cfg"),
            "general {\n    B:ancientStoneRecipes=true\n}\n",
        )
        .await
        .unwrap();

        // New pack defaults.
        tokio::fs::write(instance.join(".minecraft/config/seeded.cfg"), "new seeded\n")
            .await
            .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/gadomancy.cfg"),
            "general {\n    B:ancientStoneRecipes=true\n    B:newOption=true\n}\n",
        )
        .await
        .unwrap();

        let restored = restore_modified_configs(&instance, &previous, Some(&pack))
            .await
            .unwrap();
        assert_eq!(restored, 0);
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/seeded.cfg"))
                .await
                .unwrap(),
            "new seeded\n"
        );
        assert!(tokio::fs::read_to_string(instance.join(".minecraft/config/gadomancy.cfg"))
            .await
            .unwrap()
            .contains("B:newOption=true"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn missing_target_dreamcraft_and_case_variants_never_reintroduce_stale_version() {
        let root = temp_instance("version-case-and-missing");
        let previous = root.join("previous/.minecraft/config");
        let instance = root.join("instance/.minecraft/config");
        tokio::fs::create_dir_all(previous.join("gtnewhorizons"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(previous.join("TXLoader/load/mainmenu"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(instance.join("GTNewHorizons"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(instance.join("txloader/load/mainmenu"))
            .await
            .unwrap();

        let case_insensitive = is_dir_case_insensitive(&instance);
        tokio::fs::write(
            previous.join("gtnewhorizons/Dreamcraft.cfg"),
            "general {\n    B:Tweak=true\n    S:ModPackVersion=2.9.0\n}\n",
        )
        .await
        .unwrap();
        tokio::fs::write(
            previous.join("TXLoader/load/mainmenu/VERSION.txt"),
            "GTNH 2.9.0",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join("GTNewHorizons/dreamcraft.cfg"),
            "general {\n    B:Tweak=false\n    S:ModPackVersion=2.9.2\n}\n",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join("txloader/load/mainmenu/version.txt"),
            "GTNH 2.9.2",
        )
        .await
        .unwrap();

        restore_modified_configs(&root.join("instance"), &root.join("previous"), None)
            .await
            .unwrap();

        let dreamcraft = tokio::fs::read_to_string(instance.join("GTNewHorizons/dreamcraft.cfg"))
            .await
            .unwrap();
        assert!(dreamcraft.contains("S:ModPackVersion=2.9.2"));
        if case_insensitive {
            assert!(dreamcraft.contains("B:Tweak=true"));
        } else {
            assert!(dreamcraft.contains("B:Tweak=false"));
            assert!(instance.join("gtnewhorizons/Dreamcraft.cfg").exists());
        }
        assert_eq!(
            tokio::fs::read_to_string(instance.join("txloader/load/mainmenu/version.txt"))
                .await
                .unwrap(),
            "GTNH 2.9.2"
        );

        // If target pack omits dreamcraft.cfg altogether, do not inject the stale one.
        let root2 = temp_instance("missing-target-dreamcraft");
        let prev2 = root2.join("previous/.minecraft/config/GTNewHorizons");
        let inst2 = root2.join("instance/.minecraft/config");
        tokio::fs::create_dir_all(&prev2).await.unwrap();
        tokio::fs::create_dir_all(&inst2).await.unwrap();
        tokio::fs::write(
            prev2.join("dreamcraft.cfg"),
            "general {\n    S:ModPackVersion=2.9.0\n}\n",
        )
        .await
        .unwrap();
        let restored = restore_modified_configs(&root2.join("instance"), &root2.join("previous"), None)
            .await
            .unwrap();
        assert_eq!(restored, 0);
        assert!(!inst2.join("GTNewHorizons/dreamcraft.cfg").exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root2);
    }
}
