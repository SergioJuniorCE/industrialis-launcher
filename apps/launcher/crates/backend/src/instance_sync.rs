//! Automatic keybind and resource pack sync between GTNH instances.
//!
//! Instances opt in with `sync_options`. The launcher keeps the shared values in
//! one profile document and, per instance, the values that instance last agreed
//! on. Before a launch every idle synced instance is compared with its own last
//! agreed values, so an edit made in one game is told apart from a value that is
//! merely out of date. Edits go to the shared document and the launching
//! instance then receives the result. No exit hook is needed, so a crash or a
//! launcher restart cannot lose an edit.
//!
//! Sync never deletes a pack or a bind. Packs are only added, and a pack the
//! player removed from an instance is not copied back into it.

use crate::content::{self, ContentKind, SourceRecord};
use crate::fs_utils::write_atomic;
use crate::instance_guard::{reserve_instances, InstanceLease};
use crate::minecraft_files::scoped;
use crate::paths::LauncherPaths;
use anyhow::{ensure, Context};
use industrialis_core::instance_settings::InstanceSettings;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;
use std::time::SystemTime;

const LIVE: &str = ".minecraft";
const OVERLAY: &str = "persistent-minecraft";
const OPTIONS: &str = "options.txt";
/// NEI kept its binds here until it moved them to the Controls menu. GTNH ships
/// the file with every bind listed, so only existing entries are updated.
const NEI_CONFIG: &str = "config/NEI/client.cfg";
const STATE: &str = ".industrialis-content/sync.json";
const PACKS_KEY: &str = "resourcePacks";

type Binds = BTreeMap<String, String>;

/// Values every synced instance converges on.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Shared {
    keys: Binds,
    nei_keys: Binds,
    /// Selected packs in Minecraft's order, including ones some instances lack.
    enabled_packs: Vec<String>,
    /// Every pack whose selection has been decided, selected or not.
    known_packs: BTreeSet<String>,
    /// The instance that started the sync. A fresh install joins before it has
    /// any binds, so the first ones it saves still win over later instances.
    source: Option<String>,
}

/// What one instance last agreed on with the shared values.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct InstanceState {
    keys: Binds,
    nei_keys: Binds,
    enabled_packs: Option<Vec<String>>,
    /// Lowercase names of packs this instance has had, so removals stick.
    seen_packs: BTreeSet<String>,
    /// Shared values have been written to this instance at least once.
    applied: bool,
}

/// Current on-disk values of one instance.
#[derive(Debug, Default)]
struct Local {
    keys: Binds,
    nei_keys: Binds,
    /// `None` when there is no selection line yet.
    enabled_packs: Option<Vec<String>>,
    /// The selection line exists but cannot be understood, so it is left alone.
    packs_unreadable: bool,
    /// `None` when the instance has no resource pack folder.
    available_packs: Option<BTreeSet<String>>,
    modified: Option<SystemTime>,
}

#[derive(Debug, Default, PartialEq)]
pub struct SyncReport {
    pub keybinds: usize,
    pub packs: Vec<String>,
    /// Problems that skipped part of the sync without blocking the launch.
    pub warnings: Vec<String>,
}

impl SyncReport {
    pub fn log_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.keybinds > 0 {
            lines.push(format!("Synced {} keybind(s)", self.keybinds));
        }
        if !self.packs.is_empty() {
            lines.push(format!("Added resource pack(s): {}", self.packs.join(", ")));
        }
        lines.extend(self.warnings.iter().map(|w| format!("Sync skipped: {w}")));
        lines
    }
}

/// Keybind formats differ between Minecraft versions, so only GTNH takes part.
pub fn supports_sync(settings: &InstanceSettings) -> bool {
    !settings.imported || settings.imported_gtnh
}

pub fn is_synced(settings: &InstanceSettings) -> bool {
    settings.sync_options == Some(true) && supports_sync(settings)
}

async fn synced_peers(
    paths: &LauncherPaths,
    id: &str,
) -> anyhow::Result<Vec<(String, InstanceSettings)>> {
    let mut peers = Vec::new();
    for peer in crate::instances::known_instance_ids(paths).await? {
        if peer == id {
            continue;
        }
        // A damaged neighbour must not stop healthy instances from syncing.
        let Ok(settings) = crate::settings::load_instance_settings(paths, &peer).await else {
            continue;
        };
        if is_synced(&settings) {
            peers.push((peer, settings));
        }
    }
    peers.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(peers)
}

/// Turn sync on for the only GTNH instance in the library, so it is the one that
/// supplies the starting values. A choice the player already made is kept, and
/// with several instances the player picks the source. Returns whether it was
/// turned on.
pub async fn enable_only_instance(paths: &LauncherPaths) -> anyhow::Result<bool> {
    let mut only = None;
    for id in crate::instances::known_instance_ids(paths).await? {
        let settings = crate::settings::load_instance_settings(paths, &id).await?;
        if supports_sync(&settings) && only.replace((id, settings)).is_some() {
            return Ok(false);
        }
    }
    let Some((id, settings)) = only else {
        return Ok(false);
    };
    // A running game may be half way through writing its options.
    if settings.sync_options.is_some() || crate::launch::is_already_running(paths, &id).await? {
        return Ok(false);
    }
    turn_on(paths, &id).await?;
    Ok(true)
}

/// Let a freshly installed instance join the instances that already sync. It has
/// no binds of its own to lose, unlike an import, which is left to the player.
/// Returns whether sync was turned on for any instance.
pub async fn enable_new_instance(paths: &LauncherPaths, id: &str) -> anyhow::Result<bool> {
    let id = crate::paths::validate_instance_id(id)?;
    let settings = crate::settings::load_instance_settings(paths, &id).await?;
    if settings.sync_options.is_some()
        || !supports_sync(&settings)
        || synced_peers(paths, &id).await?.is_empty()
    {
        return enable_only_instance(paths).await;
    }
    turn_on(paths, &id).await?;
    Ok(true)
}

async fn turn_on(paths: &LauncherPaths, id: &str) -> anyhow::Result<()> {
    let patch = serde_json::Map::from_iter([("sync_options".to_owned(), true.into())]);
    crate::settings::patch_instance_settings(paths, id, &patch).await?;
    Ok(())
}

/// Join an instance to the sync. The first one supplies the starting values;
/// later ones only contribute binds and packs nobody has decided on yet.
pub(crate) async fn enable(paths: &LauncherPaths, id: &str) -> anyhow::Result<()> {
    let lease = reserve_instances(paths, &[id])?;
    let first = synced_peers(paths, id).await?.is_empty();
    let paths = paths.clone();
    let id = id.to_owned();
    crate::profile_store::mutate(async move {
        tokio::task::spawn_blocking(move || {
            let _lease = lease;
            let before = if first {
                None
            } else {
                read_json::<Shared>(&paths.instance_sync_path())?
            };
            let mut shared = before.clone().unwrap_or_default();
            if first {
                shared.source = Some(id.clone());
            } else if shared.source.as_deref() == Some(&id) {
                // It left and came back, so its binds may be out of date.
                shared.source = None;
            }
            let mut state = InstanceState::default();
            collect(&read_local(&paths, &id)?, &mut state, &mut shared, first);
            if before.as_ref() != Some(&shared) {
                write_json(&paths.instance_sync_path(), &shared)?;
            }
            save_state(&paths, &id, &state)
        })
        .await?
    })
    .await
}

/// Bring a launching instance up to date. The caller holds its reservation.
pub(crate) async fn before_launch(
    paths: &LauncherPaths,
    id: &str,
    settings: &InstanceSettings,
) -> anyhow::Result<SyncReport> {
    if !is_synced(settings) {
        return Ok(SyncReport::default());
    }
    let mut peers = Vec::new();
    for (peer, settings) in synced_peers(paths, id).await? {
        // A busy or running instance may be half written; it is read next time.
        let Ok(lease) = reserve_instances(paths, &[&peer]) else {
            continue;
        };
        if crate::launch::is_already_running(paths, &peer).await? {
            continue;
        }
        let shipped = shipped_packs(paths, &settings).await;
        peers.push(Peer {
            id: peer,
            shipped,
            _lease: lease,
        });
    }
    let series = crate::modernity::pack_series(&settings.pack_version).ok();
    let copy_paths = paths.clone();
    let copy_id = id.to_owned();
    // Large packs are copied before taking the profile transaction lock.
    let (peers, mut report) = tokio::task::spawn_blocking(move || {
        let mut report = SyncReport::default();
        if let Err(error) = add_missing_packs(
            &copy_paths,
            &copy_id,
            series.as_deref(),
            &peers,
            &mut report,
        ) {
            report.warnings.push(format!("resource packs: {error:#}"));
        }
        (peers, report)
    })
    .await?;
    let paths = paths.clone();
    let id = id.to_owned();
    crate::profile_store::mutate(async move {
        tokio::task::spawn_blocking(move || {
            merge_and_apply(&paths, &id, &peers, &mut report)?;
            Ok(report)
        })
        .await?
    })
    .await
}

struct Peer {
    id: String,
    /// Lowercase names of packs that came with this instance's GTNH version.
    shipped: BTreeSet<String>,
    _lease: InstanceLease,
}

/// Packs bundled with GTNH belong to a pack version, not to the player. Without
/// a cached copy of that version nothing can be ruled out, so nothing is.
async fn shipped_packs(paths: &LauncherPaths, settings: &InstanceSettings) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let Some(pack) = crate::pack_cache::find_cached_pack(
        paths,
        &settings.pack_version,
        &settings.pack_java_type,
    )
    .await
    else {
        return names;
    };
    for dir in [
        pack.join("resourcepacks"),
        pack.join(".minecraft/resourcepacks"),
    ] {
        let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
            continue;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            names.insert(entry.file_name().to_string_lossy().to_lowercase());
        }
    }
    names
}

fn add_missing_packs(
    paths: &LauncherPaths,
    id: &str,
    series: Option<&str>,
    peers: &[Peer],
    report: &mut SyncReport,
) -> anyhow::Result<()> {
    let state = load_state(paths, id)?;
    let mut skip = state.seen_packs;
    skip.extend(
        list_packs(paths, id)?
            .unwrap_or_default()
            .iter()
            .map(|name| name.to_lowercase()),
    );
    for peer in peers {
        let packs = match list_packs(paths, &peer.id) {
            Ok(packs) => packs.unwrap_or_default(),
            Err(error) => {
                report.warnings.push(format!("{}: {error:#}", peer.id));
                continue;
            }
        };
        for name in packs {
            let lower = name.to_lowercase();
            if !lower.ends_with(".zip") || skip.contains(&lower) || peer.shipped.contains(&lower) {
                continue;
            }
            match copy_pack(paths, &peer.id, id, &name, series) {
                Ok(true) => {
                    skip.insert(lower);
                    report.packs.push(name);
                }
                Ok(false) => {}
                Err(error) => report.warnings.push(format!("{name}: {error:#}")),
            }
        }
    }
    Ok(())
}

/// Returns false when the pack is made for another GTNH series.
fn copy_pack(
    paths: &LauncherPaths,
    from: &str,
    to: &str,
    name: &str,
    series: Option<&str>,
) -> anyhow::Result<bool> {
    let kind = ContentKind::ResourcePack;
    let receipt = optional(scoped(
        paths,
        from,
        OVERLAY,
        &content::receipt_rel(kind, name),
        false,
    ))?;
    let source = match receipt {
        Some(path) => read_json::<SourceRecord>(&path)?,
        None => None,
    };
    if let Some(wanted) = source.as_ref().and_then(|s| s.pack_series.as_deref()) {
        if Some(wanted) != series {
            return Ok(false);
        }
    }
    let rel = format!("{}/{name}", kind.directory());
    let path = match optional(scoped(paths, from, LIVE, &rel, false))? {
        Some(path) => path,
        None => scoped(paths, from, OVERLAY, &rel, false)?,
    };
    ensure!(
        std::fs::metadata(&path)?.len() <= crate::content_archive::MAX_ARCHIVE,
        "the file is larger than 512 MB"
    );
    let raw = std::fs::read(&path)?;
    // Also rejects a download that is still being written.
    zip::ZipArchive::new(std::io::Cursor::new(&raw))
        .context("not a complete ZIP file")?
        .by_name("pack.mcmeta")
        .context("not a resource pack")?;
    let source = source.unwrap_or_else(|| SourceRecord {
        project: "Synced from another instance".into(),
        release: "Local file".into(),
        url: name.to_owned(),
        archive_sha256: content::digest(&raw),
        pack_series: None,
        provider: None,
        project_id: None,
        version_id: None,
    });
    content::install_prepared(paths, to, vec![(kind, name.to_owned(), raw, source)])?;
    Ok(true)
}

fn merge_and_apply(
    paths: &LauncherPaths,
    id: &str,
    peers: &[Peer],
    report: &mut SyncReport,
) -> anyhow::Result<()> {
    let before = read_json::<Shared>(&paths.instance_sync_path())?.unwrap_or_default();
    let mut shared = before.clone();
    let mut known = Vec::new();
    for peer in peers {
        let read =
            load_state(paths, &peer.id).and_then(|state| Ok((read_local(paths, &peer.id)?, state)));
        match read {
            Ok((local, state)) => known.push((peer.id.as_str(), local, state)),
            Err(error) => report.warnings.push(format!("{}: {error:#}", peer.id)),
        }
    }
    known.push((id, read_local(paths, id)?, load_state(paths, id)?));
    // Oldest first: when two instances changed the same bind, the latest wins.
    known.sort_by_key(|(_, local, _)| local.modified);
    let mut collected = Vec::new();
    for (peer, local, state) in known {
        let mut next = state.clone();
        let source = shared.source.as_deref() == Some(peer);
        collect(&local, &mut next, &mut shared, source);
        collected.push((peer, state, next));
    }
    if shared != before {
        write_json(&paths.instance_sync_path(), &shared)?;
    }
    for (peer, state, mut next) in collected {
        if peer == id {
            report.keybinds = apply(paths, id, &shared, &mut next)?;
        }
        if next != state {
            save_state(paths, peer, &next)?;
        }
    }
    Ok(())
}

/// Move an instance's own edits into the shared values.
fn collect(local: &Local, state: &mut InstanceState, shared: &mut Shared, source: bool) {
    collect_binds(&local.keys, &mut state.keys, &mut shared.keys, source);
    collect_binds(
        &local.nei_keys,
        &mut state.nei_keys,
        &mut shared.nei_keys,
        source,
    );
    let Some(available) = &local.available_packs else {
        return;
    };
    state
        .seen_packs
        .extend(available.iter().map(|name| name.to_lowercase()));
    let Some(selected) = &local.enabled_packs else {
        return;
    };
    let now: Vec<String> = selected
        .iter()
        .filter(|name| available.contains(*name))
        .cloned()
        .collect();
    match &state.enabled_packs {
        None => {
            let new: Vec<String> = now
                .iter()
                .filter(|name| !shared.known_packs.contains(*name))
                .cloned()
                .collect();
            shared.enabled_packs = weave(&shared.enabled_packs, &now, &new);
        }
        Some(last) if *last != now => {
            let turned_off: Vec<&String> = last.iter().filter(|p| !now.contains(p)).collect();
            shared.enabled_packs.retain(|p| !turned_off.contains(&p));
            // Leave out packs another instance turned off in the meantime.
            let own: Vec<String> = now
                .iter()
                .filter(|p| {
                    !last.contains(p)
                        || shared.enabled_packs.contains(p)
                        || !shared.known_packs.contains(*p)
                })
                .cloned()
                .collect();
            shared.enabled_packs = weave(&own, &shared.enabled_packs, &shared.enabled_packs);
        }
        Some(_) => {}
    }
    shared.known_packs.extend(available.iter().cloned());
    state.enabled_packs = Some(now);
}

fn collect_binds(local: &Binds, last: &mut Binds, shared: &mut Binds, source: bool) {
    for (key, value) in local {
        let edited = last.get(key).map_or(source, |previous| previous != value);
        if edited || !shared.contains_key(key) {
            shared.insert(key.clone(), value.clone());
        }
        if shared.get(key) == Some(value) {
            last.insert(key.clone(), value.clone());
        }
    }
}

/// Insert `additions` into `base`, each after the closest preceding entry of
/// `order` that is already placed. Selection order decides which pack wins.
fn weave(base: &[String], order: &[String], additions: &[String]) -> Vec<String> {
    let mut result = base.to_vec();
    for (index, name) in order.iter().enumerate() {
        if !additions.contains(name) || result.contains(name) {
            continue;
        }
        let position = order[..index]
            .iter()
            .rev()
            .find_map(|before| result.iter().position(|placed| placed == before))
            .map_or(0, |position| position + 1);
        result.insert(position, name.clone());
    }
    result
}

/// Write the shared values into an instance and return how many binds changed.
fn apply(
    paths: &LauncherPaths,
    id: &str,
    shared: &Shared,
    state: &mut InstanceState,
) -> anyhow::Result<usize> {
    let mut values: Binds = shared
        .keys
        .iter()
        .map(|(key, value)| (format!("key_{key}"), value.clone()))
        .collect();
    let local = read_local(paths, id)?;
    if let (Some(available), false) = (&local.available_packs, local.packs_unreadable) {
        let selection: Vec<String> = shared
            .enabled_packs
            .iter()
            .filter(|name| available.contains(*name))
            .cloned()
            .collect();
        if local.enabled_packs.is_some() || !selection.is_empty() {
            values.insert(PACKS_KEY.into(), encode_packs(&selection)?);
        }
        state.enabled_packs = Some(selection);
    }
    let mut changed = 0;
    for root in [LIVE, OVERLAY] {
        let path = scoped(paths, id, root, OPTIONS, false);
        let old = match optional(path)? {
            Some(path) => Some(std::fs::read(path)?),
            // The overlay copy exists only when the player made an override.
            None if root == OVERLAY => continue,
            None => None,
        };
        let raw = old.clone().unwrap_or_default();
        let next = set_options(&raw, &values);
        if root == LIVE {
            changed += match old {
                Some(_) => differing(&local.keys, &shared.keys),
                None => shared.keys.len(),
            };
        }
        replace(
            paths,
            id,
            root,
            OPTIONS,
            old.as_deref(),
            next,
            state.applied,
        )?;

        let Some(path) = optional(scoped(paths, id, root, NEI_CONFIG, false))? else {
            continue;
        };
        let old = std::fs::read(path)?;
        let next = set_nei_binds(&old, &shared.nei_keys);
        if root == LIVE {
            changed += differing(&local.nei_keys, &shared.nei_keys);
        }
        replace(paths, id, root, NEI_CONFIG, Some(&old), next, state.applied)?;
    }
    state.keys = shared.keys.clone();
    state.nei_keys = shared.nei_keys.clone();
    state.applied = true;
    Ok(changed)
}

/// Joining replaces the instance's own binds, so its files are kept once.
fn replace(
    paths: &LauncherPaths,
    id: &str,
    root: &str,
    rel: &str,
    old: Option<&[u8]>,
    next: Vec<u8>,
    joined: bool,
) -> anyhow::Result<()> {
    if old.unwrap_or_default() == next {
        return Ok(());
    }
    if let (Some(old), false, LIVE) = (old, joined, root) {
        let backup = scoped(paths, id, root, &format!("{rel}.before-sync"), true)?;
        write_atomic(&backup, old)?;
    }
    write_atomic(&scoped(paths, id, root, rel, true)?, &next)
}

fn differing(local: &Binds, shared: &Binds) -> usize {
    local
        .iter()
        .filter(|(key, value)| shared.get(*key).is_some_and(|wanted| wanted != *value))
        .count()
}

fn read_local(paths: &LauncherPaths, id: &str) -> anyhow::Result<Local> {
    let mut local = Local {
        // A linked pack folder is unsupported but must not stop bind sync.
        available_packs: list_packs(paths, id).unwrap_or_default(),
        ..Default::default()
    };
    if let Some(path) = optional(scoped(paths, id, LIVE, OPTIONS, false))? {
        let raw = std::fs::read(&path)?;
        local.modified = std::fs::metadata(&path)?.modified().ok();
        local.keys = parse_binds(&raw);
        match parse_packs(&raw) {
            Ok(packs) => local.enabled_packs = packs,
            Err(_) => local.packs_unreadable = true,
        }
    }
    if let Some(path) = optional(scoped(paths, id, LIVE, NEI_CONFIG, false))? {
        local.nei_keys = parse_nei_binds(&std::fs::read(path)?);
    }
    Ok(local)
}

/// Pack files and folders in either copy of the instance. `None` when neither
/// has a resource pack folder.
fn list_packs(paths: &LauncherPaths, id: &str) -> anyhow::Result<Option<BTreeSet<String>>> {
    let mut found = None;
    for root in [LIVE, OVERLAY] {
        let folder = ContentKind::ResourcePack.directory();
        let Some(dir) = optional(scoped(paths, id, root, folder, false))? else {
            continue;
        };
        let names = found.get_or_insert_with(BTreeSet::new);
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let zip = kind.is_file() && name.to_lowercase().ends_with(".zip");
            if !name.starts_with('.') && (zip || kind.is_dir()) {
                names.insert(name);
            }
        }
    }
    Ok(found)
}

/// `options.txt` uses the platform charset, so lines are handled as bytes and
/// anything that is not recognized is kept exactly as it was.
fn lines(raw: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    raw.split_inclusive(|byte| *byte == b'\n').map(|line| {
        let body = line.strip_suffix(b"\n").unwrap_or(line);
        let body = body.strip_suffix(b"\r").unwrap_or(body);
        line.split_at(body.len())
    })
}

fn option(body: &[u8]) -> Option<(&str, &str)> {
    std::str::from_utf8(body).ok()?.split_once(':')
}

/// Binds are `key_<description>:<code>`, plus `:<modifier>` for key combos.
fn parse_binds(raw: &[u8]) -> Binds {
    lines(raw)
        .filter_map(|(body, _)| option(body))
        .filter_map(|(key, value)| Some((key.strip_prefix("key_")?, value)))
        .filter(|(_, value)| {
            let code = value.split(':').next().unwrap_or_default();
            code.parse::<i32>().is_ok()
        })
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

fn parse_packs(raw: &[u8]) -> anyhow::Result<Option<Vec<String>>> {
    let prefix = format!("{PACKS_KEY}:");
    lines(raw)
        .find_map(|(body, _)| body.strip_prefix(prefix.as_bytes()))
        .map(|value| Ok(serde_json::from_slice(value)?))
        .transpose()
}

/// Escaped to ASCII because the game reads the file in the platform charset.
fn encode_packs(packs: &[String]) -> anyhow::Result<String> {
    let mut out = String::new();
    for c in serde_json::to_string(packs)?.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    Ok(out)
}

/// Update or append option lines. Minecraft ignores binds of missing mods.
fn set_options(raw: &[u8], values: &Binds) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut present = BTreeSet::new();
    let mut newline: &[u8] = if cfg!(windows) { b"\r\n" } else { b"\n" };
    for (index, (body, end)) in lines(raw).enumerate() {
        if index == 0 && !end.is_empty() {
            newline = end;
        }
        match option(body).and_then(|(key, _)| values.get_key_value(key)) {
            Some((key, value)) => {
                present.insert(key);
                out.extend_from_slice(format!("{key}:{value}").as_bytes());
            }
            None => out.extend_from_slice(body),
        }
        out.extend_from_slice(end);
    }
    for (key, value) in values.iter().filter(|(key, _)| !present.contains(key)) {
        if !out.is_empty() && !out.ends_with(b"\n") {
            out.extend_from_slice(newline);
        }
        out.extend_from_slice(format!("{key}:{value}").as_bytes());
        out.extend_from_slice(newline);
    }
    out
}

/// Locate `keys.*` values in CodeChickenLib's format, where a tag path may be
/// written with dots, nested braces or both.
fn nei_values(raw: &[u8]) -> Vec<(String, Range<usize>)> {
    let mut found = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut last = String::new();
    let mut offset = 0;
    for (body, end) in lines(raw) {
        let start = offset;
        offset += body.len() + end.len();
        let text = String::from_utf8_lossy(body).replace('\t', "");
        if text.starts_with('#') {
            continue;
        }
        if let Some((name, _)) = text.split_once('=') {
            let path = stack
                .iter()
                .map(String::as_str)
                .chain([name])
                .collect::<Vec<_>>()
                .join(".");
            if let Some(key) = path.strip_prefix("keys.") {
                let equals = body.iter().position(|byte| *byte == b'=').unwrap_or(0);
                found.push((key.to_owned(), start + equals + 1..start + body.len()));
            }
            last = name.to_owned();
        } else if text == "{" {
            stack.push(std::mem::take(&mut last));
        } else if text == "}" {
            stack.pop();
        } else {
            last = text;
        }
    }
    found
}

fn parse_nei_binds(raw: &[u8]) -> Binds {
    nei_values(raw)
        .into_iter()
        .filter_map(|(key, range)| {
            let value = std::str::from_utf8(&raw[range]).ok()?.trim();
            value.parse::<i32>().ok()?;
            Some((key, value.to_owned()))
        })
        .collect()
}

fn set_nei_binds(raw: &[u8], values: &Binds) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut copied = 0;
    for (key, range) in nei_values(raw) {
        if let Some(value) = values.get(&key) {
            out.extend_from_slice(&raw[copied..range.start]);
            out.extend_from_slice(value.as_bytes());
            copied = range.end;
        }
    }
    out.extend_from_slice(&raw[copied..]);
    out
}

fn load_state(paths: &LauncherPaths, id: &str) -> anyhow::Result<InstanceState> {
    Ok(match optional(scoped(paths, id, OVERLAY, STATE, false))? {
        Some(path) => read_json(&path)?.unwrap_or_default(),
        None => InstanceState::default(),
    })
}

fn save_state(paths: &LauncherPaths, id: &str, state: &InstanceState) -> anyhow::Result<()> {
    write_json(&scoped(paths, id, OVERLAY, STATE, true)?, state)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    match std::fs::read(path) {
        Ok(raw) => serde_json::from_slice(&raw)
            .with_context(|| {
                format!(
                    "Invalid JSON in {}. The original file has been kept.",
                    path.display()
                )
            })
            .map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Could not read {}", path.display())),
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?)
}

fn optional<T>(result: anyhow::Result<T>) -> anyhow::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
