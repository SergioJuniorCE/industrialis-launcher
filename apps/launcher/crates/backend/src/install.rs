//! Instance install / update / reinstall orchestration. Ports
//! `downloadInstall`, `previewUpdate`, `updateInstance`, `reinstallInstance`,
//! and `refreshSizes` from `electron/backend/instance-lifecycle.ts`.
//!
//! Mutating operations reserve instance paths and check the running pid file.
//! Reinstalls acquire the target pack before touching installed player data.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Context;
use industrialis_core::instance_settings::InstanceSettings;

use crate::fs_utils::{copy_tree_with_progress, dir_size, exists, remove_if_exists, write_json};
use crate::groups::set_instance_group;
use crate::icons::{install_default_instance_icon, resolve_icon_path};
use crate::instances::{known_instance_ids, load_instances};
use crate::launch::is_already_running;
use crate::migration::{
    restore_modified_configs, restore_player_data_from_instance_options,
    save_pack_version_markers, PRESERVE_DIR_NAME,
};
use crate::mod_toggles::{apply_disabled_mods, disabled_identities};
use crate::pack_cache::{
    canonical_pack_java_type, copy_pack_config_trees, snapshot_cached_pack_configs,
};
use crate::pack_files::{
    build_update_preview, download_and_extract_to_staging,
    download_and_extract_to_staging_with_catalog, fetch_gtnh_versions, install_staging_contents,
    remove_custom_mods_except, GtnhVersion, ProgressCtx, UpdateModPreview,
};
use crate::pack_prep::{
    apply_persistent_custom_mods_excluding, apply_persistent_minecraft_with_baseline,
    flatten_nested_pack, infer_instance_java_type, minecraft_game_dir, persistent_custom_mods_dir,
    prepare_instance_configs, prune_persistent_pack_version_label, resolve_pack_root,
};
use crate::paths::{sanitize_name, validate_instance_id, LauncherPaths};
use crate::settings::{load_instance_settings, save_instance_settings};

/// Mirrors `saveAndRefreshSize`.
pub async fn save_and_refresh_size(
    paths: &LauncherPaths,
    id: &str,
    settings: &mut InstanceSettings,
) -> Result<(), anyhow::Error> {
    let instance = paths.instance_dir(id)?;
    settings.cached_size_bytes = dir_size(&instance).await;
    save_instance_settings(paths, id, settings).await
}

/// Mirrors `refreshSizes`.
pub async fn refresh_sizes(
    paths: &LauncherPaths,
    ids: Option<&[String]>,
) -> Result<HashMap<String, u64>, anyhow::Error> {
    let targets: Vec<String> = match ids {
        Some(list) => list
            .iter()
            .map(|id| crate::paths::sanitize_name(id.trim()))
            .collect(),
        None => known_instance_ids(paths).await?.into_iter().collect(),
    };
    let mut sizes = HashMap::new();
    for id in targets {
        let _lease = crate::instance_guard::reserve_instances(paths, &[&id])?;
        if is_already_running(paths, &id).await? {
            anyhow::bail!("Cannot refresh size while instance is running");
        }
        let bytes = refresh_size_cache(paths, &id).await?;
        sizes.insert(id, bytes);
    }
    Ok(sizes)
}

/// Caller coordinates the instance operation/lifetime. Game-exit handlers
/// already own that lifetime and must not acquire a second instance lease.
pub(crate) async fn refresh_size_cache(paths: &LauncherPaths, id: &str) -> anyhow::Result<u64> {
    let bytes = dir_size(&paths.instance_dir(id)?).await;
    let latest_paths = paths.clone();
    let target = id.to_owned();
    // Read the latest settings inside the transaction; a directory walk must
    // never overwrite preferences saved while the measurement was running.
    crate::profile_store::mutate(async move {
        let mut latest = load_instance_settings(&latest_paths, &target).await?;
        latest.cached_size_bytes = bytes;
        crate::settings::save_instance_settings_unlocked(&latest_paths, &target, &latest).await
    })
    .await?;
    Ok(bytes)
}

fn progress_ctx(emit: crate::pack_files::EmitProgress, operation: &str, id: &str) -> ProgressCtx {
    ProgressCtx {
        emit,
        operation: operation.to_string(),
        id: Some(id.to_string()),
    }
}

const MAINTENANCE_ROLLBACK_DIR: &str = "maintenance-rollback";

/// What a pack update or reinstall actually changed on disk.
#[derive(Debug, Clone)]
pub struct MaintainOutcome {
    /// The installed instance. A new-instance update reports the new id.
    pub instance_id: String,
    /// Pre-update world backup, when worlds existed and one was written.
    pub backup: Option<PathBuf>,
}

const UPDATE_BACKUPS_DIR: &str = "update-backups";
const UPDATE_BACKUP_KEEP: usize = 2;

/// Directory holding pre-update world backups for one instance. Backups live
/// outside the instance so the update swap cannot move or delete them.
pub fn update_backups_dir(paths: &LauncherPaths, id: &str) -> PathBuf {
    paths.base().join(UPDATE_BACKUPS_DIR).join(id)
}

/// Formats `seconds` since the Unix epoch as `YYYY-MM-DD_HHMM` in UTC.
fn utc_stamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rem = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}_{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60
    )
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 → (y, m, d).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Copy `.minecraft/saves` aside before an in-place update replaces the
/// instance. The pack cannot be rolled back once an update commits, and a
/// newer pack version can upgrade or damage a world, so the copy is the only
/// way back to the pre-update world state.
async fn backup_worlds_before_update(
    paths: &LauncherPaths,
    id: &str,
    from_version: &str,
    to_version: &str,
    ctx: &ProgressCtx,
    stage: &str,
) -> Result<Option<PathBuf>, anyhow::Error> {
    let instance = paths.instance_dir(id)?;
    let pack_root = resolve_pack_root(&instance).await;
    let saves = minecraft_game_dir(&pack_root).join("saves");
    if !exists(&saves).await {
        return Ok(None);
    }
    let mut entries = tokio::fs::read_dir(&saves)
        .await
        .context("Could not read the instance's saves directory")?;
    if entries.next_entry().await?.is_none() {
        return Ok(None);
    }
    ctx.progress(stage, 0.01, |p| {
        p.log_line = Some("Backing up worlds before the update…".to_string())
    });
    let root = update_backups_dir(paths, id);
    tokio::fs::create_dir_all(&root).await?;
    let stamp = utc_stamp(now_secs());
    let base = format!("{stamp}-{}", sanitize_name(to_version));
    let mut name = base.clone();
    let mut counter = 1;
    while tokio::fs::try_exists(root.join(&name))
        .await
        .unwrap_or(false)
    {
        counter += 1;
        name = format!("{base}-{counter}");
    }
    let partial = root.join(format!(".{name}.partial"));
    remove_if_exists(&partial).await?;
    let destination = root.join(&name);
    let result = async {
        let stage_line = stage.to_string();
        let progress_ctx = ctx.clone();
        copy_tree_with_progress(&saves, &partial.join("saves"), move |copied, total| {
            progress_ctx.progress(&stage_line, 0.01, |p| {
                p.downloaded_mb = Some(copied as f64 / 1_048_576.0);
                p.total_mb = Some(total as f64 / 1_048_576.0);
            });
        })
        .await?;
        write_json(
            &partial.join("manifest.json"),
            &serde_json::json!({
                "format": 1,
                "instance": id,
                "from_version": from_version,
                "to_version": to_version,
                "created": utc_stamp(now_secs()),
            }),
        )
        .await?;
        tokio::fs::rename(&partial, &destination).await?;
        Ok::<(), anyhow::Error>(())
    }
    .await;
    if let Err(error) = result {
        let _ = remove_if_exists(&partial).await;
        return Err(error.context("Could not back up worlds before the update"));
    }
    prune_update_backups(&root).await;
    ctx.progress(stage, 0.015, |p| {
        p.log_line = Some(format!("Worlds backed up to {}", destination.display()))
    });
    Ok(Some(destination))
}

/// Keep the newest [`UPDATE_BACKUP_KEEP`] backups. Only complete backup
/// directories carrying a manifest are removed, so this never touches an
/// interrupted copy or an unrelated folder.
async fn prune_update_backups(root: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(root).await else {
        return;
    };
    let mut complete = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if !tokio::fs::try_exists(entry.path().join("manifest.json"))
            .await
            .unwrap_or(false)
        {
            continue;
        }
        complete.push((name, entry.path()));
    }
    complete.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, stale) in complete.into_iter().skip(UPDATE_BACKUP_KEEP) {
        let _ = remove_if_exists(&stale).await;
    }
}

fn rollback_root(paths: &LauncherPaths) -> PathBuf {
    paths.base().join(MAINTENANCE_ROLLBACK_DIR)
}

fn rollback_dir(paths: &LauncherPaths, id: &str) -> PathBuf {
    rollback_root(paths).join(id)
}

fn rollback_ready_path(paths: &LauncherPaths, id: &str) -> PathBuf {
    rollback_root(paths).join(format!("{id}.ready"))
}

async fn rename_with_retry(source: &Path, destination: &Path) -> Result<(), anyhow::Error> {
    let mut last_error = None;
    for attempt in 0..20 {
        match tokio::fs::rename(source, destination).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                last_error = Some(error);
                if attempt < 19 {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    }
    Err(last_error
        .unwrap_or_else(|| std::io::Error::other("rename did not run"))
        .into())
}

/// Restore the previous instance if an update was interrupted before its
/// completion marker was written. Safe to call on every startup.
pub async fn recover_interrupted_update(
    paths: &LauncherPaths,
    id: &str,
) -> Result<bool, anyhow::Error> {
    let rollback = rollback_dir(paths, id);
    let ready = rollback_ready_path(paths, id);
    if !exists(&rollback).await {
        remove_if_exists(&ready).await?;
        return Ok(false);
    }
    let instance = paths.instance_dir(id)?;
    if exists(&ready).await && exists(&instance).await {
        // The new instance was fully committed; only cleanup was interrupted.
        remove_if_exists(&rollback).await?;
        remove_if_exists(&ready).await?;
        return Ok(true);
    }
    // Anything else means the previous instance must come back.
    remove_if_exists(&instance).await?;
    if let Some(parent) = instance.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    rename_with_retry(&rollback, &instance).await.with_context(|| {
        format!(
            "Could not restore the previous instance from {}",
            rollback.display()
        )
    })?;
    let _ = remove_if_exists(&ready).await;
    Ok(true)
}

/// Recover every interrupted update before instance state is loaded.
pub async fn recover_interrupted_maintenance(
    paths: &LauncherPaths,
) -> Result<Vec<String>, anyhow::Error> {
    crate::mod_toggles::recover_interrupted_disables_all(paths).await?;
    let _ = crate::pack_cache::cleanup_stale_tmp(paths).await;
    let root = rollback_root(paths);
    if !exists(&root).await {
        return Ok(Vec::new());
    }
    let mut recovered = Vec::new();
    let mut entries = tokio::fs::read_dir(&root).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".ready") {
            if !exists(&rollback_dir(paths, id)).await {
                let _ = remove_if_exists(&entry.path()).await;
            }
            continue;
        }
        if !entry.file_type().await?.is_dir() {
            continue;
        }
        let Ok(id) = validate_instance_id(&name) else {
            continue;
        };
        if id != name {
            continue;
        }
        if recover_interrupted_update(paths, &id).await? {
            recovered.push(id);
        }
    }
    Ok(recovered)
}

struct InstanceRollback {
    instance: PathBuf,
    rollback: PathBuf,
    ready: PathBuf,
    committed: bool,
}

impl InstanceRollback {
    async fn begin(paths: &LauncherPaths, id: &str) -> Result<Self, anyhow::Error> {
        let instance = paths.instance_dir(id)?;
        anyhow::ensure!(exists(&instance).await, "instance not found");
        let root = rollback_root(paths);
        tokio::fs::create_dir_all(&root).await?;
        let rollback = root.join(id);
        let ready = rollback_ready_path(paths, id);
        anyhow::ensure!(
            !exists(&rollback).await,
            "Recovery data from a previous update exists: {}. Restart the launcher to recover it.",
            rollback.display()
        );
        remove_if_exists(&ready).await?;
        rename_with_retry(&instance, &rollback)
            .await
            .context("Could not move the current instance into the update rollback area; close any apps using it and retry")?;
        if let Err(error) = tokio::fs::create_dir_all(&instance).await {
            let _ = rename_with_retry(&rollback, &instance).await;
            return Err(error.into());
        }
        Ok(Self {
            instance,
            rollback,
            ready,
            committed: false,
        })
    }

    fn previous(&self) -> &Path {
        &self.rollback
    }

    async fn commit(mut self) -> Result<(), anyhow::Error> {
        write_json(&self.ready, &serde_json::json!({"format": 1})).await?;
        self.committed = true;
        // The marker makes cleanup resumable; a locked rollback directory is
        // not a reason to fail a completed update.
        if remove_if_exists(&self.rollback).await.is_ok() {
            let _ = remove_if_exists(&self.ready).await;
        }
        Ok(())
    }

    async fn restore(mut self) -> Result<(), anyhow::Error> {
        self.committed = true;
        remove_if_exists(&self.instance).await?;
        rename_with_retry(&self.rollback, &self.instance)
            .await
            .context("Could not restore the previous instance")?;
        let _ = remove_if_exists(&self.ready).await;
        Ok(())
    }
}

impl Drop for InstanceRollback {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_dir_all(&self.instance);
            let _ = std::fs::rename(&self.rollback, &self.instance);
            let _ = std::fs::remove_file(&self.ready);
        }
    }
}

/// Mirrors `downloadInstall`.
pub async fn download_install(
    paths: &LauncherPaths,
    raw_id: &str,
    pack_version: &str,
    java_type: &str,
    name: Option<&str>,
    group: Option<&str>,
    emit: crate::pack_files::EmitProgress,
) -> Result<(), anyhow::Error> {
    let id = validate_instance_id(raw_id)?;
    let _lease = crate::instance_guard::reserve_instances(paths, &[&id])?;
    let instance = paths.instance_dir(&id)?;
    let known = known_instance_ids(paths).await?;
    if known.contains(&id) {
        anyhow::bail!("an instance with that id already exists");
    }
    tokio::fs::create_dir_all(paths.instances_dir()).await?;
    tokio::fs::create_dir(&instance).await?;
    let java_type = canonical_pack_java_type(java_type).unwrap_or("java17+");
    let ctx = progress_ctx(emit, "install", &id);
    let result = async {
        let staging = download_and_extract_to_staging(
            paths,
            &ctx,
            pack_version,
            java_type,
            &instance,
            "install",
        )
        .await?;
        install_staging_contents(&staging, &instance).await?;
        remove_if_exists(&staging).await?;
        flatten_nested_pack(&instance).await?;
        prepare_instance_configs(&instance, true).await?;
        save_pack_version_markers(&instance).await?;
        let custom_icon = install_default_instance_icon(&instance).await?;
        let mut settings = InstanceSettings::default();
        let trimmed_name = name.unwrap_or_default().trim();
        settings.name = if trimmed_name.is_empty() {
            format!("GTNH {pack_version}")
        } else {
            trimmed_name.to_string()
        };
        settings.pack_version = pack_version.to_string();
        settings.pack_java_type = java_type.to_string();
        settings.custom_icon = Some(custom_icon);
        save_and_refresh_size(paths, &id, &mut settings).await?;
        if let Some(group) = group.filter(|g| !g.is_empty()) {
            set_instance_group(paths, &id, group, &known_instance_ids(paths).await?).await?;
        }
        ctx.progress("done", 1.0, |_| {});
        Ok::<(), anyhow::Error>(())
    }
    .await;
    if result.is_err() {
        remove_if_exists(&instance).await?;
    }
    result
}

/// Mirrors `previewUpdate` (cleans the `.update-preview` dir afterwards).
pub async fn preview_update(
    paths: &LauncherPaths,
    raw_id: &str,
    pack_version: &str,
    java_type: Option<&str>,
    emit: crate::pack_files::EmitProgress,
) -> Result<UpdateModPreview, anyhow::Error> {
    let id = validate_instance_id(raw_id)?;
    let _lease = crate::instance_guard::reserve_instances(paths, &[&id])?;
    recover_interrupted_update(paths, &id).await?;
    crate::mod_toggles::recover_interrupted_disables(paths, &id).await?;
    if is_already_running(paths, &id).await? {
        anyhow::bail!("cannot analyze an update while instance is running");
    }
    let known = known_instance_ids(paths).await?;
    if !known.contains(&id) {
        anyhow::bail!("instance not found");
    }
    let instance = paths.instance_dir(&id)?;
    let settings = load_instance_settings(paths, &id).await?;
    let previous_java = resolve_previous_java_type(paths, &id, &settings).await;
    let java_type = resolve_target_java_type(java_type, previous_java, &settings);
    let ctx = progress_ctx(emit, "preview", &id);
    ctx.progress("preview", 0.0, |p| {
        p.log_line = Some(format!(
            "Preparing mod analysis: {} → {pack_version}",
            if settings.pack_version.is_empty() {
                id.clone()
            } else {
                settings.pack_version.clone()
            }
        ));
    });
    let preview_dir = instance.join(".update-preview");
    remove_if_exists(&preview_dir).await?;
    let result = build_update_preview(paths, &ctx, &instance, pack_version, java_type).await;
    remove_if_exists(&preview_dir).await?;
    result
}

/// Mirrors `updateInstance`.
pub async fn update_instance(
    paths: &LauncherPaths,
    raw_id: &str,
    pack_version: &str,
    java_type: Option<&str>,
    keep_mod_identities: &[String],
    emit: crate::pack_files::EmitProgress,
) -> Result<MaintainOutcome, anyhow::Error> {
    update_instance_with_catalog(
        paths,
        raw_id,
        pack_version,
        java_type,
        keep_mod_identities,
        emit,
        None,
    )
    .await
}

pub(crate) async fn update_instance_with_catalog(
    paths: &LauncherPaths,
    raw_id: &str,
    pack_version: &str,
    java_type: Option<&str>,
    keep_mod_identities: &[String],
    emit: crate::pack_files::EmitProgress,
    catalog_override: Option<&HashMap<String, GtnhVersion>>,
) -> Result<MaintainOutcome, anyhow::Error> {
    let id = validate_instance_id(raw_id)?;
    let _lease = crate::instance_guard::reserve_instances(paths, &[&id])?;
    recover_interrupted_update(paths, &id).await?;
    crate::mod_toggles::recover_interrupted_disables(paths, &id).await?;
    if is_already_running(paths, &id).await? {
        anyhow::bail!("cannot update while instance is running");
    }
    crate::minecraft_files::stop_instance_watches(paths, &id).await?;
    let settings = load_instance_settings(paths, &id).await?;
    let previous_java = resolve_previous_java_type(paths, &id, &settings).await;
    let java_type = resolve_target_java_type(java_type, previous_java, &settings);
    let keep: HashSet<String> = keep_mod_identities.iter().cloned().collect();
    let backup = reinstall_core_with_catalog(
        paths,
        &id,
        pack_version,
        java_type,
        Some(&keep),
        "update-pack",
        emit,
        catalog_override,
    )
    .await?;
    Ok(MaintainOutcome {
        instance_id: id,
        backup,
    })
}

/// Mirrors `reinstallInstance`.
pub async fn reinstall_instance(
    paths: &LauncherPaths,
    raw_id: &str,
    pack_version: &str,
    java_type: Option<&str>,
    emit: crate::pack_files::EmitProgress,
) -> Result<MaintainOutcome, anyhow::Error> {
    let id = validate_instance_id(raw_id)?;
    let _lease = crate::instance_guard::reserve_instances(paths, &[&id])?;
    recover_interrupted_update(paths, &id).await?;
    crate::mod_toggles::recover_interrupted_disables(paths, &id).await?;
    if is_already_running(paths, &id).await? {
        anyhow::bail!("cannot reinstall while instance is running");
    }
    crate::minecraft_files::stop_instance_watches(paths, &id).await?;
    let settings = load_instance_settings(paths, &id).await?;
    let previous_java = resolve_previous_java_type(paths, &id, &settings).await;
    let java_type = resolve_target_java_type(java_type, previous_java, &settings);
    let backup = reinstall_core_with_catalog(
        paths,
        &id,
        pack_version,
        java_type,
        None,
        "reinstall",
        emit,
        None,
    )
    .await?;
    Ok(MaintainOutcome {
        instance_id: id,
        backup,
    })
}

fn resolve_target_java_type(
    requested: Option<&str>,
    previous_resolved: Option<&'static str>,
    settings: &InstanceSettings,
) -> &'static str {
    if let Some(requested) = requested {
        return canonical_pack_java_type(requested).unwrap_or("java17+");
    }
    previous_resolved
        .or_else(|| canonical_pack_java_type(&settings.pack_java_type))
        .unwrap_or("java17+")
}

/// Resolve the installed pack's canonical Java variant. For imported instances,
/// prefers verified installed metadata over catalog defaults; otherwise
/// respects an explicit valid `pack_java_type` in `instance.json`, falls back
/// to inspecting installed MultiMC metadata, and returns `None` when provenance
/// cannot be determined reliably.
async fn resolve_previous_java_type(
    paths: &LauncherPaths,
    id: &str,
    settings: &InstanceSettings,
) -> Option<&'static str> {
    let instance = paths.instance_dir(id).ok()?;
    if settings.imported {
        if let Some(detected) = infer_instance_java_type(&instance).await {
            return Some(detected);
        }
    }
    if let Ok(settings_path) = paths.settings_path(id) {
        if let Some(raw) = crate::fs_utils::read_json_value(&settings_path).await {
            if let Some(explicit) = raw.get("pack_java_type").and_then(|v| v.as_str()) {
                if let Some(canonical) = canonical_pack_java_type(explicit) {
                    return Some(canonical);
                }
            }
        }
    }
    infer_instance_java_type(&instance).await
}

/// Prepare a baseline config/script snapshot using the exact same config
/// seeding and rewrites (`prepare_instance_configs`) applied during install.
async fn prepare_baseline_snapshot(pack_root: &Path, destination: &Path) -> anyhow::Result<()> {
    copy_pack_config_trees(pack_root, destination).await?;
    prepare_instance_configs(destination, true).await?;
    let _ = remove_if_exists(&destination.join("config")).await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn reinstall_core_with_catalog(
    paths: &LauncherPaths,
    id: &str,
    pack_version: &str,
    java_type: &str,
    keep_mods: Option<&HashSet<String>>,
    operation: &str,
    emit: crate::pack_files::EmitProgress,
    catalog_override: Option<&HashMap<String, GtnhVersion>>,
) -> Result<Option<PathBuf>, anyhow::Error> {
    let known = known_instance_ids(paths).await?;
    if !known.contains(id) {
        anyhow::bail!("instance not found");
    }
    let instance = paths.instance_dir(id)?;
    let preserve = instance.join(PRESERVE_DIR_NAME);
    if tokio::fs::try_exists(&preserve).await? {
        anyhow::bail!(
            "Recovery data from a previous reinstall exists: {}",
            preserve.display()
        );
    }
    let ctx = progress_ctx(emit, operation, id);
    // Acquire a complete target pack before modifying the installed instance.
    // Staging lives outside the instance so the rollback swap cannot remove it.
    let staging_parent = paths.base().join("maintenance-staging").join(id);
    tokio::fs::create_dir_all(&staging_parent).await?;
    let (staging, previous_baseline) = if operation == "update-pack" {
        let previous = load_instance_settings(paths, id).await?;
        acquire_update_packs(
            paths,
            id,
            &previous,
            pack_version,
            java_type,
            &staging_parent,
            operation,
            &ctx,
            catalog_override,
        )
        .await?
    } else {
        let staging = download_and_extract_to_staging_with_catalog(
            paths,
            &ctx,
            catalog_override,
            pack_version,
            java_type,
            &staging_parent,
            operation,
        )
        .await?;
        (staging, None)
    };
    let result = apply_reinstall_staging(
        paths,
        id,
        pack_version,
        java_type,
        keep_mods,
        operation,
        &ctx,
        &staging,
        previous_baseline.as_deref(),
    )
    .await;
    if result.is_ok() {
        // The update is already committed; a locked staging directory must not
        // turn a completed update into an error.
        if let Err(error) = remove_if_exists(&staging_parent).await {
            ctx.progress("done", 1.0, |p| {
                p.log_line = Some(format!(
                    "Warning: could not remove staging directory {}: {error:#}",
                    staging_parent.display()
                ))
            });
        }
    } else {
        let baseline_root = staging_parent.join("previous-pack");
        if let Err(error) = remove_if_exists(&baseline_root).await {
            ctx.progress("updating", 0.0, |p| {
                p.log_line = Some(format!(
                    "Warning: could not clean temporary baseline {}: {error:#}",
                    baseline_root.display()
                ))
            });
        }
    }
    result
}

/// Acquire both the target pack staging directory and an operation-owned
/// prepared config/script baseline for the previous pack.
///
/// Reuses the target staging when the previous and target packs resolve to the
/// same version and Java variant, snapshots cached baselines before target
/// acquisition so TTL expiration cannot drop them, and retains extracted
/// baseline configs even if pack-cache publication fails.
#[allow(clippy::too_many_arguments)]
async fn acquire_update_packs(
    paths: &LauncherPaths,
    source_id: &str,
    previous: &InstanceSettings,
    target_version: &str,
    target_java_type: &str,
    staging_parent: &Path,
    operation: &str,
    ctx: &ProgressCtx,
    catalog_override: Option<&HashMap<String, GtnhVersion>>,
) -> Result<(PathBuf, Option<PathBuf>), anyhow::Error> {
    let target_java = canonical_pack_java_type(target_java_type).unwrap_or("java17+");
    let prev_version = previous.pack_version.trim();
    let prev_java = resolve_previous_java_type(paths, source_id, previous).await;
    let baseline_root = staging_parent.join("previous-pack");
    let baseline_dir = baseline_root.join("baseline");

    // Same-pack update or repair: snapshot any cached previous artifact first
    // so a republished URL cannot replace the installed baseline before
    // comparison. On a cold cache, acquire once and reuse target staging.
    if !prev_version.is_empty() && prev_version == target_version && prev_java == Some(target_java)
    {
        let cached_baseline = match snapshot_cached_pack_configs(
            paths,
            prev_version,
            target_java,
            &baseline_dir,
        )
        .await
        {
            Ok(true) => match prepare_instance_configs(&baseline_dir, true).await {
                Ok(()) => {
                    let _ = remove_if_exists(&baseline_dir.join("config")).await;
                    Some(baseline_dir.clone())
                }
                Err(_) => {
                    let _ = remove_if_exists(&baseline_dir).await;
                    None
                }
            },
            _ => None,
        };
        let staging = download_and_extract_to_staging_with_catalog(
            paths,
            ctx,
            catalog_override,
            target_version,
            target_java,
            staging_parent,
            operation,
        )
        .await?;
        let baseline = match cached_baseline {
            Some(existing) => Some(existing),
            None => match prepare_baseline_snapshot(&staging, &baseline_dir).await {
                Ok(()) => Some(baseline_dir),
                Err(error) => {
                    ctx.progress("downloading", 0.0, |p| {
                        p.log_line = Some(format!(
                            "Warning: could not prepare baseline from pack {prev_version} ({error:#}); keeping user configs"
                        ))
                    });
                    None
                }
            },
        };
        return Ok((staging, baseline));
    }

    let mut fetched_catalog: Option<HashMap<String, GtnhVersion>> = None;
    let mut baseline: Option<PathBuf> = None;

    if !prev_version.is_empty() {
        match prev_java {
            None => {
                ctx.progress("downloading", 0.0, |p| {
                    p.log_line = Some(format!(
                        "Previous pack Java variant is unknown for {prev_version}; keeping user configs while updating pack version markers and microblocks"
                    ))
                });
            }
            Some(prev_java) => {
                let cached = match snapshot_cached_pack_configs(
                    paths,
                    prev_version,
                    prev_java,
                    &baseline_dir,
                )
                .await
                {
                    Ok(true) => {
                        match prepare_instance_configs(&baseline_dir, true).await {
                            Ok(()) => {
                                let _ = remove_if_exists(&baseline_dir.join("config")).await;
                                baseline = Some(baseline_dir.clone());
                                true
                            }
                            Err(error) => {
                                ctx.progress("downloading", 0.0, |p| {
                                    p.log_line = Some(format!(
                                        "Warning: cached baseline {prev_version} could not be prepared ({error:#}); re-fetching"
                                    ))
                                });
                                let _ = remove_if_exists(&baseline_dir).await;
                                false
                            }
                        }
                    }
                    Ok(false) => false,
                    Err(error) => {
                        ctx.progress("downloading", 0.0, |p| {
                            p.log_line = Some(format!(
                                "Warning: cached baseline {prev_version} could not be read ({error:#}); re-fetching"
                            ))
                        });
                        let _ = remove_if_exists(&baseline_dir).await;
                        false
                    }
                };
                if !cached {
                    ctx.progress("downloading", 0.0, |p| {
                        p.log_line = Some(format!(
                            "Fetching baseline pack {prev_version} ({prev_java}) to compare your configs against"
                        ))
                    });
                    let catalog_ready = if catalog_override.is_some() {
                        Ok(())
                    } else {
                        ctx.progress("downloading", 0.0, |p| {
                            p.log_line = Some("Fetching the GTNH pack catalog…".to_string())
                        });
                        match fetch_gtnh_versions().await {
                            Ok(catalog) => {
                                fetched_catalog = Some(catalog);
                                Ok(())
                            }
                            Err(error) => Err(error),
                        }
                    };
                    let active_catalog = catalog_override.or(fetched_catalog.as_ref());
                    let baseline_work = baseline_root.join("work");
                    let acquired = match catalog_ready {
                        Ok(()) => {
                            download_and_extract_to_staging_with_catalog(
                                paths,
                                ctx,
                                active_catalog,
                                prev_version,
                                prev_java,
                                &baseline_work,
                                "baseline",
                            )
                            .await
                        }
                        Err(error) => Err(error),
                    };
                    match acquired {
                        Ok(extracted) => {
                            match prepare_baseline_snapshot(&extracted, &baseline_dir).await {
                                Ok(()) => baseline = Some(baseline_dir.clone()),
                                Err(error) => {
                                    ctx.progress("downloading", 0.0, |p| {
                                        p.log_line = Some(format!(
                                            "Warning: could not prepare baseline {prev_version} ({error:#}); keeping user configs while updating pack version markers and microblocks"
                                        ))
                                    });
                                }
                            }
                        }
                        Err(error) => {
                            ctx.progress("downloading", 0.0, |p| {
                                p.log_line = Some(format!(
                                    "Baseline pack {prev_version} is unavailable ({error:#}); keeping user configs while updating pack version markers and microblocks"
                                ))
                            });
                        }
                    }
                    let _ = remove_if_exists(&baseline_work).await;
                }
            }
        }
    }

    let active_catalog = catalog_override.or(fetched_catalog.as_ref());
    let staging = match download_and_extract_to_staging_with_catalog(
        paths,
        ctx,
        active_catalog,
        target_version,
        target_java,
        staging_parent,
        operation,
    )
    .await
    {
        Ok(staging) => staging,
        Err(error) => {
            if let Err(clean_err) = remove_if_exists(&baseline_root).await {
                ctx.progress("downloading", 0.0, |p| {
                    p.log_line = Some(format!(
                        "Warning: could not remove temporary baseline {}: {clean_err:#}",
                        baseline_root.display()
                    ))
                });
            }
            return Err(error);
        }
    };
    Ok((staging, baseline))
}

#[allow(clippy::too_many_arguments)]
async fn apply_reinstall_staging(
    paths: &LauncherPaths,
    id: &str,
    pack_version: &str,
    java_type: &str,
    keep_mods: Option<&HashSet<String>>,
    operation: &str,
    ctx: &ProgressCtx,
    staging: &Path,
    previous_baseline: Option<&Path>,
) -> anyhow::Result<Option<PathBuf>> {
    let instance = paths.instance_dir(id)?;
    let preserve = instance.join(PRESERVE_DIR_NAME);
    // Validate before touching the installed instance.
    let pack: serde_json::Value =
        serde_json::from_slice(&tokio::fs::read(staging.join("mmc-pack.json")).await?)?;
    if !pack.is_object() {
        anyhow::bail!("Target pack manifest is invalid");
    }
    if exists(&preserve).await {
        anyhow::bail!(
            "Recovery data from a previous reinstall exists. Restore it before retrying: {}",
            preserve.display()
        );
    }
    recover_interrupted_update(paths, id).await?;
    let previous_settings = load_instance_settings(paths, id).await?;
    let previous_pack = if operation == "update-pack" {
        previous_baseline
    } else {
        None
    };
    let disabled = disabled_identities(&previous_settings.disabled_mods);
    let stage = if operation == "update-pack" {
        "updating"
    } else {
        "reinstalling"
    };
    // A committed update cannot be rolled back, so keep a copy of the worlds
    // outside the instance before the swap replaces them.
    let backup = backup_worlds_before_update(
        paths,
        id,
        &previous_settings.pack_version,
        pack_version,
        ctx,
        stage,
    )
    .await?;
    // The old instance becomes the rollback copy. Nothing is deleted until the
    // new instance has been installed, restored, and saved.
    ctx.progress(stage, 0.02, |p| {
        p.log_line = Some("Preparing a rollback copy of the previous instance…".to_string())
    });
    let rollback = InstanceRollback::begin(paths, id).await?;
    ctx.progress(stage, 0.05, |p| {
        p.log_line = Some("Rollback copy ready; starting the pack swap".to_string())
    });
    let result = async {
        ctx.progress(stage, 0.10, |p| {
            p.log_line = Some("Copying fresh pack files into the instance…".to_string())
        });
        install_staging_contents(staging, &instance).await?;
        // Staging cleanup is best effort; a locked file must not undo a
        // successfully installed instance.
        let _ = remove_if_exists(staging).await;
        ctx.progress(stage, 0.55, |p| {
            p.log_line = Some("Fresh pack files installed".to_string())
        });
        flatten_nested_pack(&instance).await?;
        prepare_instance_configs(&instance, true).await?;
        save_pack_version_markers(&instance).await?;
        ctx.progress(stage, 0.62, |p| {
            p.log_line = Some("Pack layout normalized and configs seeded".to_string())
        });
        ctx.progress(stage, 0.68, |p| {
            p.log_line = Some("Restoring saves, options, and launcher data…".to_string())
        });
        restore_player_data_from_instance_options(
            &instance,
            rollback.previous(),
            operation != "update-pack",
        )
        .await?;
        ctx.progress(stage, 0.74, |p| {
            p.log_line = Some("Player data restored".to_string())
        });
        if operation == "update-pack" {
            ctx.progress(stage, 0.78, |p| {
                p.log_line = Some("Merging modified configs and scripts…".to_string())
            });
            let restored =
                restore_modified_configs(&instance, rollback.previous(), previous_pack).await?;
            ctx.progress(stage, 0.82, |p| {
                p.log_line = Some(if previous_pack.is_some() {
                    format!("Restored {restored} modified config/script file(s)")
                } else {
                    format!(
                        "Restored {restored} config/script file(s); the previous pack baseline was unavailable"
                    )
                })
            });
        }
        if let Some(keep) = keep_mods {
            ctx.progress(stage, 0.86, |p| {
                p.log_line = Some("Applying custom mod selections…".to_string())
            });
            let removed =
                remove_custom_mods_except(&persistent_custom_mods_dir(&instance), keep).await?;
            ctx.progress(stage, 0.88, |p| {
                p.log_line = Some(if removed > 0 {
                    format!("Removed {removed} custom mod(s) not selected to keep")
                } else {
                    "All custom mods kept".to_string()
                })
            });
        }
        ctx.progress(stage, 0.90, |p| {
            p.log_line = Some("Applying persistent launcher overlays…".to_string())
        });
        apply_persistent_custom_mods_excluding(&instance, &disabled).await?;
        prune_persistent_pack_version_label(&instance).await?;
        apply_persistent_minecraft_with_baseline(&instance, previous_pack).await?;
        ctx.progress(stage, 0.92, |p| {
            p.log_line = Some("Applying disabled-mod state…".to_string())
        });
        let disabled_count =
            apply_disabled_mods(&instance, &previous_settings.disabled_mods).await?;
        ctx.progress(stage, 0.94, |p| {
            p.log_line = Some(if disabled_count > 0 {
                format!("Kept {disabled_count} mod(s) disabled")
            } else {
                "Launcher overlays applied".to_string()
            })
        });
        ctx.progress(stage, 0.97, |p| {
            p.log_line = Some("Saving instance settings and refreshing size…".to_string())
        });
        let mut settings = load_instance_settings(paths, id).await?;
        settings.pack_version = pack_version.to_string();
        settings.pack_java_type = java_type.to_string();
        save_and_refresh_size(paths, id, &mut settings).await?;
        ctx.progress(stage, 0.99, |p| {
            p.log_line = Some("Settings saved and size refreshed".to_string())
        });
        Ok::<(), anyhow::Error>(())
    }
    .await;
    match result {
        Ok(()) => {
            rollback.commit().await?;
            let done_line = if operation == "update-pack" {
                "Update complete"
            } else {
                "Clean reinstall complete"
            };
            ctx.progress("done", 1.0, |p| p.log_line = Some(done_line.to_string()));
            Ok(backup)
        }
        Err(error) => match rollback.restore().await {
            Ok(()) => Err(error),
            Err(restore_error) => Err(error.context(format!(
                "The previous instance could not be restored automatically: {restore_error:#}"
            ))),
        },
    }
}

/// Install a pack version into a brand-new instance while carrying the source
/// instance's saves, settings, and add-ons into it. The source instance is
/// only read, so a pack series change leaves the previous version playable.
pub async fn install_update_as_new_instance(
    paths: &LauncherPaths,
    raw_id: &str,
    pack_version: &str,
    java_type: Option<&str>,
    keep_mod_identities: &[String],
    emit: crate::pack_files::EmitProgress,
) -> Result<MaintainOutcome, anyhow::Error> {
    install_update_as_new_instance_with_catalog(
        paths,
        raw_id,
        pack_version,
        java_type,
        keep_mod_identities,
        emit,
        None,
    )
    .await
}

pub(crate) async fn install_update_as_new_instance_with_catalog(
    paths: &LauncherPaths,
    raw_id: &str,
    pack_version: &str,
    java_type: Option<&str>,
    keep_mod_identities: &[String],
    emit: crate::pack_files::EmitProgress,
    catalog_override: Option<&HashMap<String, GtnhVersion>>,
) -> Result<MaintainOutcome, anyhow::Error> {
    let source_id = validate_instance_id(raw_id)?;
    // Reserve the source before recovery or status checks so a concurrent
    // in-place update on the source cannot have its rollback swapped underneath it.
    let _source_lease = crate::instance_guard::reserve_instances(paths, &[&source_id])?;
    recover_interrupted_update(paths, &source_id).await?;
    crate::mod_toggles::recover_interrupted_disables(paths, &source_id).await?;
    if is_already_running(paths, &source_id).await? {
        anyhow::bail!("cannot install a new instance while the source instance is running");
    }
    let known = known_instance_ids(paths).await?;
    if !known.contains(&source_id) {
        anyhow::bail!("instance not found");
    }
    let source_settings = load_instance_settings(paths, &source_id).await?;
    let previous_java = resolve_previous_java_type(paths, &source_id, &source_settings).await;
    let java_type = resolve_target_java_type(java_type, previous_java, &source_settings);
    let (new_id, new_name, _new_lease) =
        claim_unused_update_instance(paths, &source_settings, &source_id, pack_version, &known)
            .await?;
    tokio::fs::create_dir_all(paths.instances_dir()).await?;
    let instance = paths.instance_dir(&new_id)?;
    tokio::fs::create_dir(&instance)
        .await
        .map_err(|e| anyhow::anyhow!("Cannot create the new instance directory: {e}"))?;
    // Progress belongs to the source instance: that is the operation the UI
    // started and the only id it knows before this call returns.
    let ctx = progress_ctx(emit, "update-pack", &source_id);
    let staging_parent = paths.base().join("maintenance-staging").join(&new_id);
    let result = async {
        tokio::fs::create_dir_all(&staging_parent).await?;
        let (staging, previous_baseline) = acquire_update_packs(
            paths,
            &source_id,
            &source_settings,
            pack_version,
            java_type,
            &staging_parent,
            "update-pack",
            &ctx,
            catalog_override,
        )
        .await?;
        let applied = apply_new_instance_staging(
            paths,
            &source_id,
            &new_id,
            &new_name,
            pack_version,
            java_type,
            keep_mod_identities,
            &ctx,
            &staging,
            previous_baseline.as_deref(),
        )
        .await;
        if applied.is_ok() {
            // Cleanup is best effort: a locked staging file must not undo a
            // fully installed instance.
            if let Err(error) = remove_if_exists(&staging_parent).await {
                ctx.progress("done", 1.0, |p| {
                    p.log_line = Some(format!(
                        "Warning: could not remove staging directory {}: {error:#}",
                        staging_parent.display()
                    ))
                });
            }
        }
        applied
    }
    .await;
    if let Err(mut error) = result {
        let mut leftovers = Vec::new();
        if let Err(clean_err) = remove_if_exists(&instance).await {
            leftovers.push(format!("{} ({clean_err:#})", instance.display()));
        }
        if let Err(clean_err) = remove_if_exists(&staging_parent).await {
            leftovers.push(format!("{} ({clean_err:#})", staging_parent.display()));
        }
        if !leftovers.is_empty() {
            error = error.context(format!(
                "Cleanup could not remove leftover path(s): {}",
                leftovers.join(", ")
            ));
        }
        return Err(error);
    }
    Ok(MaintainOutcome {
        instance_id: new_id,
        backup: None,
    })
}

/// Derive a display name and unused instance id for the new-version instance:
/// `GTNH 2.8.4` becomes `GTNH 2.9.0` when the name already carries the old
/// version, otherwise the new version is appended.
async fn claim_unused_update_instance(
    paths: &LauncherPaths,
    source_settings: &InstanceSettings,
    source_id: &str,
    pack_version: &str,
    known: &HashSet<String>,
) -> Result<(String, String, crate::instance_guard::InstanceLease), anyhow::Error> {
    let trimmed = source_settings.name.trim();
    let source_name = if trimmed.is_empty() {
        source_id
    } else {
        trimmed
    };
    let current = source_settings.pack_version.trim();
    let new_name = if !current.is_empty() && source_name.contains(current) {
        source_name.replace(current, pack_version)
    } else {
        format!("{source_name} {pack_version}")
    };
    let base = validate_instance_id(&new_name)?;
    for n in 0..10_000 {
        let candidate = if n == 0 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        if candidate != source_id
            && !known.contains(&candidate)
            && !tokio::fs::try_exists(paths.instance_dir(&candidate)?).await?
        {
            if let Ok(lease) = crate::instance_guard::reserve_instances(paths, &[&candidate]) {
                if !tokio::fs::try_exists(paths.instance_dir(&candidate)?).await? {
                    return Ok((candidate, new_name, lease));
                }
            }
        }
    }
    anyhow::bail!("Could not find an available instance name for {pack_version}")
}

#[cfg(test)]
async fn unused_update_instance(
    paths: &LauncherPaths,
    source_settings: &InstanceSettings,
    source_id: &str,
    pack_version: &str,
    known: &HashSet<String>,
) -> Result<(String, String), anyhow::Error> {
    let (id, name, _lease) =
        claim_unused_update_instance(paths, source_settings, source_id, pack_version, known)
            .await?;
    Ok((id, name))
}

#[allow(clippy::too_many_arguments)]
async fn apply_new_instance_staging(
    paths: &LauncherPaths,
    source_id: &str,
    new_id: &str,
    new_name: &str,
    pack_version: &str,
    java_type: &str,
    keep_mod_identities: &[String],
    ctx: &ProgressCtx,
    staging: &Path,
    previous_baseline: Option<&Path>,
) -> anyhow::Result<()> {
    let source = paths.instance_dir(source_id)?;
    let instance = paths.instance_dir(new_id)?;
    // Validate before creating anything that would need cleanup.
    let pack: serde_json::Value =
        serde_json::from_slice(&tokio::fs::read(staging.join("mmc-pack.json")).await?)?;
    if !pack.is_object() {
        anyhow::bail!("Target pack manifest is invalid");
    }
    let source_settings = load_instance_settings(paths, source_id).await?;
    let previous_pack = previous_baseline;
    let disabled = disabled_identities(&source_settings.disabled_mods);
    let keep: HashSet<String> = keep_mod_identities.iter().cloned().collect();

    ctx.progress("updating", 0.10, |p| {
        p.log_line = Some("Copying fresh pack files into the new instance…".to_string())
    });
    install_staging_contents(staging, &instance).await?;
    flatten_nested_pack(&instance).await?;
    prepare_instance_configs(&instance, true).await?;
    save_pack_version_markers(&instance).await?;

    ctx.progress("updating", 0.55, |p| {
        p.log_line = Some("Copying saves, configs, and launcher data…".to_string())
    });
    restore_player_data_from_instance_options(&instance, &source, false).await?;
    let restored = restore_modified_configs(&instance, &source, previous_pack).await?;
    ctx.progress("updating", 0.70, |p| {
        p.log_line = Some(if previous_pack.is_some() {
            format!("Restored {restored} modified config/script file(s)")
        } else {
            format!("Restored {restored} config/script file(s); the previous pack baseline was unavailable")
        })
    });

    let removed = remove_custom_mods_except(&persistent_custom_mods_dir(&instance), &keep).await?;
    if removed > 0 {
        ctx.progress("updating", 0.78, |p| {
            p.log_line = Some(format!(
                "Removed {removed} custom mod(s) not selected to keep"
            ))
        });
    }
    apply_persistent_custom_mods_excluding(&instance, &disabled).await?;
    prune_persistent_pack_version_label(&instance).await?;
    apply_persistent_minecraft_with_baseline(&instance, previous_pack).await?;
    let disabled_count = apply_disabled_mods(&instance, &source_settings.disabled_mods).await?;
    ctx.progress("updating", 0.86, |p| {
        p.log_line = Some(if disabled_count > 0 {
            format!("Kept {disabled_count} mod(s) disabled")
        } else {
            "Launcher overlays applied".to_string()
        })
    });

    let mut settings = load_instance_settings(paths, new_id).await?;
    settings.name = new_name.to_string();
    settings.pack_version = pack_version.to_string();
    settings.pack_java_type = java_type.to_string();
    settings.imported = false;
    settings.imported_gtnh = false;
    if resolve_icon_path(&instance, settings.custom_icon.as_deref())
        .await
        .is_none()
    {
        settings.custom_icon = Some(install_default_instance_icon(&instance).await?);
    }
    ctx.progress("updating", 0.94, |p| {
        p.log_line = Some("Saving the new instance's settings…".to_string())
    });
    save_and_refresh_size(paths, new_id, &mut settings).await?;

    // Inheriting the source group is a convenience; a failure here must not
    // discard an otherwise complete instance.
    match known_instance_ids(paths).await {
        Ok(known) => {
            if known.contains(new_id) && known.contains(source_id) {
                let group = crate::groups::get_instance_group(paths, source_id, &known)
                    .await
                    .unwrap_or_default();
                if !group.is_empty() {
                    let _ = set_instance_group(paths, new_id, &group, &known).await;
                }
            }
        }
        Err(error) => {
            ctx.progress("updating", 0.96, |p| {
                p.log_line = Some(format!(
                    "Warning: could not inherit source group: {error:#}"
                ))
            });
        }
    }
    ctx.progress("updating", 0.99, |p| {
        p.log_line = Some("New instance ready".to_string())
    });
    Ok(())
}

/// Convenience for UIs/CLIs: current instances with refreshed sizes.
pub async fn list_instances_with_sizes(
    paths: &LauncherPaths,
) -> Result<Vec<crate::instances::InstanceInfo>, anyhow::Error> {
    refresh_sizes(paths, None).await?;
    load_instances(paths).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn size_refresh_preserves_metadata_saved_while_its_write_is_queued() {
        let paths = LauncherPaths::new(
            std::env::temp_dir().join(format!("industrialis-size-race-{}", uuid::Uuid::new_v4())),
        );
        let instance = paths.instance_dir("pack").unwrap();
        std::fs::create_dir_all(instance.join(".minecraft")).unwrap();
        std::fs::write(instance.join("mmc-pack.json"), "{}").unwrap();
        let settings_path = paths.settings_path("pack").unwrap();
        std::fs::write(&settings_path, r#"{"name":"Before","extension":true}"#).unwrap();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = tokio::sync::oneshot::channel();
        let held = tokio::spawn(crate::profile_store::mutate(async move {
            started.send(()).unwrap();
            wait.await.unwrap();
            Ok(())
        }));
        ready.await.unwrap();
        let target = paths.clone();
        let refreshing =
            tokio::spawn(async move { refresh_sizes(&target, Some(&["pack".into()])).await });
        // Keep the writer queued while a legitimate preference save completes.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(!refreshing.is_finished());
        std::fs::write(
            &settings_path,
            r#"{"name":"Newest","jvm_args":"-Dlatest=true","extension":true}"#,
        )
        .unwrap();
        release.send(()).unwrap();
        held.await.unwrap().unwrap();
        let sizes = refreshing.await.unwrap().unwrap();
        let saved = load_instance_settings(&paths, "pack").await.unwrap();
        assert_eq!(saved.name, "Newest");
        assert_eq!(saved.jvm_args, "-Dlatest=true");
        assert_eq!(saved.extra_fields["extension"], true);
        assert_eq!(saved.cached_size_bytes, sizes["pack"]);
        assert!(saved.cached_size_bytes > 0);
        let lease = crate::instance_guard::reserve_instances(&paths, &["pack"]).unwrap();
        let before = std::fs::read(&settings_path).unwrap();
        assert!(refresh_sizes(&paths, Some(&["pack".into()])).await.is_err());
        assert_eq!(std::fs::read(&settings_path).unwrap(), before);
        drop(lease);
        std::fs::remove_dir_all(paths.base()).unwrap();
    }
    use crate::groups::get_instance_group;
    use crate::icons::{install_default_instance_icon, resolve_icon_path};
    use crate::instances::known_instance_ids;
    use crate::pack_files::install_staging_contents;
    use crate::pack_prep::{apply_persistent_minecraft, prepare_instance_configs};
    use std::collections::HashSet;

    fn temp_paths(name: &str) -> LauncherPaths {
        let dir = std::env::temp_dir().join(format!(
            "industrialis-install-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        LauncherPaths::new(dir)
    }

    #[tokio::test]
    async fn editor_saved_forge_values_survive_updates_and_clean_reinstalls() {
        let paths = temp_paths("editor-overlay");
        let instance = paths.instance_dir("gtnh").unwrap();
        // Deliberately outside migration's specially preserved Pollution.cfg path:
        // this proves the editor overlay, rather than the legacy allowlist, wins.
        let rel = "config/example/Pollution.cfg";
        let game_file = instance.join(".minecraft").join(rel);
        tokio::fs::create_dir_all(game_file.parent().unwrap())
            .await
            .unwrap();
        let original = "# Keep this comment\ngeneral {\n B:enabled=true\n I:amount=80\n}\n";
        tokio::fs::write(&game_file, original).await.unwrap();
        tokio::fs::write(instance.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        save_instance_settings(&paths, "gtnh", &InstanceSettings::default())
            .await
            .unwrap();
        // Same lossless value edit and persistent save used by both native editors.
        let changed = industrialis_core::forge_config::update(original, 0, "false").unwrap();
        crate::minecraft_files::write_file(
            &paths,
            "gtnh",
            rel,
            changed.clone(),
            true,
            Some(original.into()),
        )
        .await
        .unwrap();
        for (operation, version) in [("update-pack", "2.9.0"), ("reinstall", "2.9.1")] {
            let staging = paths.base().join(format!("staging-{operation}"));
            let fresh = staging.join(".minecraft").join(rel);
            tokio::fs::create_dir_all(fresh.parent().unwrap())
                .await
                .unwrap();
            tokio::fs::write(staging.join("mmc-pack.json"), "{}")
                .await
                .unwrap();
            tokio::fs::write(fresh, "general {\n B:enabled=true\n I:amount=120\n}\n")
                .await
                .unwrap();
            let ctx = progress_ctx(std::sync::Arc::new(|_| {}), operation, "gtnh");
            apply_reinstall_staging(
                &paths, "gtnh", version, "java17+", None, operation, &ctx, &staging, None,
            )
            .await
            .unwrap();
            assert_eq!(
                tokio::fs::read_to_string(&game_file).await.unwrap(),
                changed
            );
            assert_eq!(
                tokio::fs::read_to_string(instance.join("persistent-minecraft").join(rel))
                    .await
                    .unwrap(),
                changed
            );
            assert_eq!(
                load_instance_settings(&paths, "gtnh")
                    .await
                    .unwrap()
                    .pack_version,
                version
            );
        }
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    #[tokio::test]
    async fn staged_update_preserves_player_data_settings_and_selected_mods() {
        let paths = temp_paths("update-staged");
        let instance = paths.instance_dir("gtnh").unwrap();
        let staging = paths.base().join("target-pack");
        for path in [
            instance.join(".minecraft/saves/world"),
            instance.join("persistent-minecraft/mods"),
            staging.join(".minecraft/mods"),
        ] {
            tokio::fs::create_dir_all(path).await.unwrap();
        }
        tokio::fs::write(instance.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(instance.join(".minecraft/saves/world/level.dat"), "save")
            .await
            .unwrap();
        tokio::fs::write(instance.join(".minecraft/options.txt"), "options")
            .await
            .unwrap();
        tokio::fs::write(
            instance.join("persistent-minecraft/mods/keep-1.0.jar"),
            "keep",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join("persistent-minecraft/mods/drop-1.0.jar"),
            "drop",
        )
        .await
        .unwrap();
        tokio::fs::write(staging.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(staging.join(".minecraft/mods/new-2.0.jar"), "new")
            .await
            .unwrap();
        let mut settings = InstanceSettings::default();
        settings.name = "Configured".into();
        settings.override_env = true;
        settings.env_vars.insert("TEST".into(), "value".into());
        settings.total_play_seconds = 100;
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();
        let resource_bytes = crate::content_archive::fixture(&[
            ("pack.mcmeta", br#"{"pack":{"pack_format":1}}"#),
            ("LICENSE.txt", b"third-party credits"),
        ]);
        crate::content::install_bytes(
            &paths,
            "gtnh",
            crate::content::ContentKind::ResourcePack,
            "textures.zip".into(),
            resource_bytes,
            Some(crate::content::SourceRecord {
                project: "fixture".into(),
                release: "fixture-release".into(),
                url: "fixture".into(),
                archive_sha256: "fixture".into(),
                pack_series: None,
                provider: None,
                project_id: None,
                version_id: None,
            }),
        )
        .await
        .unwrap();
        let resource_installed =
            std::fs::read(instance.join(".minecraft/resourcepacks/textures.zip")).unwrap();
        let ctx = progress_ctx(std::sync::Arc::new(|_| {}), "update-pack", "gtnh");
        apply_reinstall_staging(
            &paths,
            "gtnh",
            "2.9.0",
            "java17+",
            Some(&HashSet::from(["keep".into()])),
            "update-pack",
            &ctx,
            &staging,
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/saves/world/level.dat"))
                .await
                .unwrap(),
            "save"
        );
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/options.txt"))
                .await
                .unwrap(),
            "options"
        );
        assert!(instance.join(".minecraft/mods/new-2.0.jar").exists());
        assert!(instance.join(".minecraft/mods/keep-1.0.jar").exists());
        assert_eq!(
            std::fs::read(instance.join(".minecraft/resourcepacks/textures.zip")).unwrap(),
            resource_installed
        );
        let resources =
            crate::content::list(&paths, "gtnh", crate::content::ContentKind::ResourcePack)
                .await
                .unwrap();
        assert!(resources[0].managed);
        assert_eq!(
            resources[0].source.as_ref().unwrap().release,
            "fixture-release"
        );
        assert!(!instance
            .join("persistent-minecraft/mods/drop-1.0.jar")
            .exists());
        let saved = load_instance_settings(&paths, "gtnh").await.unwrap();
        assert_eq!(saved.pack_version, "2.9.0");
        assert_eq!(saved.name, "Configured");
        assert_eq!(saved.total_play_seconds, 100);
        assert_eq!(saved.env_vars["TEST"], "value");
        assert!(!instance.join(PRESERVE_DIR_NAME).exists());
    }

    #[tokio::test]
    async fn updates_and_reinstalls_keep_disabled_mods_disabled() {
        use industrialis_core::instance_settings::DisabledMod;

        let paths = temp_paths("disabled-mods");
        let instance = paths.instance_dir("gtnh").unwrap();
        tokio::fs::create_dir_all(instance.join(".minecraft/mods"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(instance.join("persistent-minecraft/mods"))
            .await
            .unwrap();
        tokio::fs::write(instance.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/mods/DefaultServerList-1.0.jar"),
            "old",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join("persistent-minecraft/mods/DefaultServerList-1.0.jar"),
            "old custom",
        )
        .await
        .unwrap();
        let disabled = DisabledMod {
            identity: "defaultserverlist".into(),
            filename: "DefaultServerList-1.0.jar".into(),
        };
        let mut settings = InstanceSettings::default();
        settings.pack_version = "2.8.0".into();
        settings.disabled_mods = vec![disabled.clone()];
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();

        for operation in ["update-pack", "reinstall"] {
            let staging = paths.base().join(format!("target-pack-{operation}"));
            tokio::fs::create_dir_all(staging.join(".minecraft/mods"))
                .await
                .unwrap();
            tokio::fs::write(staging.join("mmc-pack.json"), "{}")
                .await
                .unwrap();
            tokio::fs::write(
                staging.join(".minecraft/mods/DefaultServerList-2.0.jar"),
                "new",
            )
            .await
            .unwrap();
            tokio::fs::write(staging.join(".minecraft/mods/keep-me.jar"), "keep")
                .await
                .unwrap();
            let ctx = progress_ctx(std::sync::Arc::new(|_| {}), operation, "gtnh");
            apply_reinstall_staging(
                &paths, "gtnh", "2.9.0", "java17+", None, operation, &ctx, &staging, None,
            )
            .await
            .unwrap();
            assert!(instance
                .join(".minecraft/mods/DefaultServerList-2.0.jar.disabled")
                .exists());
            assert!(!instance
                .join(".minecraft/mods/DefaultServerList-2.0.jar")
                .exists());
            assert!(instance
                .join("persistent-minecraft/mods/DefaultServerList-1.0.jar.disabled")
                .exists());
            assert!(instance.join(".minecraft/mods/keep-me.jar").exists());
            assert_eq!(
                load_instance_settings(&paths, "gtnh")
                    .await
                    .unwrap()
                    .disabled_mods,
                vec![disabled.clone()]
            );
        }
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    #[tokio::test]
    async fn invalid_staging_or_existing_recovery_data_never_wipes_instance() {
        let paths = temp_paths("update-rejected");
        let instance = paths.instance_dir("gtnh").unwrap();
        let staging = paths.base().join("bad-pack");
        tokio::fs::create_dir_all(&instance).await.unwrap();
        tokio::fs::create_dir_all(&staging).await.unwrap();
        tokio::fs::write(instance.join("sentinel.txt"), "original")
            .await
            .unwrap();
        let ctx = progress_ctx(std::sync::Arc::new(|_| {}), "reinstall", "gtnh");
        assert!(apply_reinstall_staging(
            &paths,
            "gtnh",
            "target",
            "java8",
            None,
            "reinstall",
            &ctx,
            &staging,
            None,
        )
        .await
        .is_err());
        assert_eq!(
            tokio::fs::read_to_string(instance.join("sentinel.txt"))
                .await
                .unwrap(),
            "original"
        );
        tokio::fs::write(staging.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        let preserve = instance.join(PRESERVE_DIR_NAME);
        tokio::fs::create_dir_all(&preserve).await.unwrap();
        tokio::fs::write(preserve.join("recovery.txt"), "previous backup")
            .await
            .unwrap();
        assert!(apply_reinstall_staging(
            &paths,
            "gtnh",
            "target",
            "java8",
            None,
            "reinstall",
            &ctx,
            &staging,
            None,
        )
        .await
        .is_err());
        assert_eq!(
            tokio::fs::read_to_string(instance.join("sentinel.txt"))
                .await
                .unwrap(),
            "original"
        );
        assert_eq!(
            tokio::fs::read_to_string(preserve.join("recovery.txt"))
                .await
                .unwrap(),
            "previous backup"
        );
    }

    /// Offline tail of `download_install`: staging → instance → configs →
    /// icon → settings → group → sizes (everything after the download).
    #[tokio::test]
    async fn install_file_flow_without_network() {
        let paths = temp_paths("flow");
        let instance = paths.instance_dir("gtnh").unwrap();
        let staging = paths.base().join("staging");
        tokio::fs::create_dir_all(staging.join("config"))
            .await
            .unwrap();
        tokio::fs::write(staging.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(staging.join("config").join("pack.cfg"), "pack")
            .await
            .unwrap();

        install_staging_contents(&staging, &instance).await.unwrap();
        flatten_nested_pack(&instance).await.unwrap();
        prepare_instance_configs(&instance, true).await.unwrap();
        let icon = install_default_instance_icon(&instance).await.unwrap();

        let mut settings = InstanceSettings::default();
        settings.name = "GTNH 2.8.0".to_string();
        settings.pack_version = "2.8.0".to_string();
        settings.pack_java_type = "java17+".to_string();
        settings.custom_icon = Some(icon);
        save_and_refresh_size(&paths, "gtnh", &mut settings)
            .await
            .unwrap();
        assert!(settings.cached_size_bytes > 0);

        let known = known_instance_ids(&paths).await.unwrap();
        assert!(known.contains("gtnh"));
        set_instance_group(&paths, "gtnh", "favorites", &known)
            .await
            .unwrap();

        let list = load_instances(&paths).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].settings.name, "GTNH 2.8.0");
        assert_eq!(list[0].group, "favorites");
        assert!(list[0].size_bytes > 0);
        let icon_path = resolve_icon_path(&instance, list[0].settings.custom_icon.as_deref())
            .await
            .unwrap();
        assert!(icon_path.exists());
        assert!(instance
            .join(".minecraft")
            .join("config")
            .join("pack.cfg")
            .exists());

        // Refresh persists what it reports: a reloaded listing agrees with it.
        // (The earlier snapshot legitimately excludes instance.json itself —
        // size is measured before the first save, exactly like the TS
        // `saveAndRefreshSize`.)
        let sizes = refresh_sizes(&paths, None).await.unwrap();
        let relist = load_instances(&paths).await.unwrap();
        assert_eq!(sizes.get("gtnh"), Some(&relist[0].size_bytes));
        assert!(relist[0].size_bytes >= list[0].size_bytes);

        // Unknown ids are rejected like the TS `validateInstanceId` path.
        assert!(paths.instance_dir("").is_err());
        let empty: HashSet<String> = HashSet::new();
        assert_eq!(
            get_instance_group(&paths, "gtnh", &empty).await.unwrap(),
            ""
        );
    }

    #[tokio::test]
    async fn interrupted_update_restores_the_previous_instance() {
        let paths = temp_paths("recover-interrupted");
        let instance = paths.instance_dir("gtnh").unwrap();
        tokio::fs::create_dir_all(&instance).await.unwrap();
        tokio::fs::write(instance.join("sentinel.txt"), "original")
            .await
            .unwrap();
        let rollback_root = paths.base().join("maintenance-rollback");
        tokio::fs::create_dir_all(&rollback_root).await.unwrap();
        tokio::fs::rename(&instance, rollback_root.join("gtnh"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(&instance).await.unwrap();
        tokio::fs::write(instance.join("partial.txt"), "partial")
            .await
            .unwrap();

        let recovered = recover_interrupted_maintenance(&paths).await.unwrap();
        assert_eq!(recovered, vec!["gtnh".to_string()]);
        assert_eq!(
            tokio::fs::read_to_string(instance.join("sentinel.txt"))
                .await
                .unwrap(),
            "original"
        );
        assert!(!instance.join("partial.txt").exists());
        assert!(!rollback_root.join("gtnh").exists());
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    #[tokio::test]
    async fn committed_update_cleanup_preserves_the_new_instance() {
        let paths = temp_paths("recover-committed");
        let instance = paths.instance_dir("gtnh").unwrap();
        tokio::fs::create_dir_all(&instance).await.unwrap();
        tokio::fs::write(instance.join("old.txt"), "old")
            .await
            .unwrap();
        let rollback_root = paths.base().join("maintenance-rollback");
        tokio::fs::create_dir_all(&rollback_root).await.unwrap();
        tokio::fs::rename(&instance, rollback_root.join("gtnh"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(&instance).await.unwrap();
        tokio::fs::write(instance.join("new.txt"), "new").await.unwrap();
        crate::fs_utils::write_json(
            &rollback_root.join("gtnh.ready"),
            &serde_json::json!({"format": 1}),
        )
        .await
        .unwrap();

        let recovered = recover_interrupted_maintenance(&paths).await.unwrap();
        assert_eq!(recovered, vec!["gtnh".to_string()]);
        assert_eq!(
            tokio::fs::read_to_string(instance.join("new.txt"))
                .await
                .unwrap(),
            "new"
        );
        assert!(!instance.join("old.txt").exists());
        assert!(!rollback_root.join("gtnh").exists());
        assert!(!rollback_root.join("gtnh.ready").exists());
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    #[tokio::test]
    async fn update_preserves_modified_configs_and_uses_new_defaults_elsewhere() {
        let paths = temp_paths("update-configs");
        let instance = paths.instance_dir("gtnh").unwrap();
        let old_pack = paths.base().join("old-pack");
        let staging = paths.base().join("new-pack");
        for dir in [
            old_pack.join("config"),
            staging.join("config"),
            instance.join(".minecraft/config"),
        ] {
            tokio::fs::create_dir_all(dir).await.unwrap();
        }
        tokio::fs::write(old_pack.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(old_pack.join("config/edited.cfg"), "old default")
            .await
            .unwrap();
        tokio::fs::write(old_pack.join("config/untouched.cfg"), "old default")
            .await
            .unwrap();
        tokio::fs::write(staging.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(staging.join("config/edited.cfg"), "new default")
            .await
            .unwrap();
        tokio::fs::write(staging.join("config/untouched.cfg"), "new default")
            .await
            .unwrap();
        tokio::fs::write(instance.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(instance.join(".minecraft/config/edited.cfg"), "user value")
            .await
            .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/untouched.cfg"),
            "old default",
        )
        .await
        .unwrap();
        tokio::fs::write(instance.join(".minecraft/config/created.cfg"), "user created")
            .await
            .unwrap();
        let mut settings = InstanceSettings::default();
        settings.pack_version = "2.8.0".into();
        settings.pack_java_type = "java17+".into();
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();
        crate::pack_cache::store_pack_cache(
            &paths,
            "2.8.0",
            "java17+",
            "https://example.test/old.zip",
            &old_pack,
        )
        .await
        .unwrap();

        let baseline = paths.base().join("prepared-baseline");
        prepare_baseline_snapshot(&old_pack, &baseline)
            .await
            .unwrap();
        let ctx = progress_ctx(std::sync::Arc::new(|_| {}), "update-pack", "gtnh");
        apply_reinstall_staging(
            &paths,
            "gtnh",
            "2.9.0",
            "java17+",
            None,
            "update-pack",
            &ctx,
            &staging,
            Some(&baseline),
        )
        .await
        .unwrap();

        let config = instance.join(".minecraft/config");
        assert_eq!(
            tokio::fs::read_to_string(config.join("edited.cfg"))
                .await
                .unwrap(),
            "user value"
        );
        assert_eq!(
            tokio::fs::read_to_string(config.join("untouched.cfg"))
                .await
                .unwrap(),
            "new default"
        );
        assert_eq!(
            tokio::fs::read_to_string(config.join("created.cfg"))
                .await
                .unwrap(),
            "user created"
        );
        assert_eq!(
            load_instance_settings(&paths, "gtnh")
                .await
                .unwrap()
                .pack_version,
            "2.9.0"
        );
        assert!(!paths
            .base()
            .join("maintenance-rollback")
            .join("gtnh")
            .exists());
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    #[test]
    fn formats_utc_backup_stamps() {
        assert_eq!(utc_stamp(0), "1970-01-01_0000");
        assert_eq!(utc_stamp(1_767_225_600), "2026-01-01_0000");
        assert_eq!(utc_stamp(1_767_229_380), "2026-01-01_0103");
    }

    #[tokio::test]
    async fn backs_up_worlds_before_an_update_and_keeps_the_newest_two() {
        let paths = temp_paths("update-backup");
        let world = paths
            .instance_dir("gtnh")
            .unwrap()
            .join(".minecraft/saves/world");
        tokio::fs::create_dir_all(&world).await.unwrap();
        tokio::fs::write(world.join("level.dat"), "world")
            .await
            .unwrap();
        let ctx = progress_ctx(std::sync::Arc::new(|_| {}), "update-pack", "gtnh");
        let first = backup_worlds_before_update(&paths, "gtnh", "2.8.4", "2.9.0", &ctx, "updating")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            tokio::fs::read_to_string(first.join("saves/world/level.dat"))
                .await
                .unwrap(),
            "world"
        );
        let manifest = crate::fs_utils::read_json_value(&first.join("manifest.json"))
            .await
            .unwrap();
        assert_eq!(manifest["from_version"], "2.8.4");
        assert_eq!(manifest["to_version"], "2.9.0");
        // A second backup in the same minute gets a suffix instead of replacing.
        let second =
            backup_worlds_before_update(&paths, "gtnh", "2.8.4", "2.9.0", &ctx, "updating")
                .await
                .unwrap()
                .unwrap();
        assert_ne!(first, second);
        assert!(first.exists());
        let third = backup_worlds_before_update(&paths, "gtnh", "2.9.0", "2.9.1", &ctx, "updating")
            .await
            .unwrap()
            .unwrap();
        assert!(!first.exists());
        assert!(second.exists());
        assert!(third.exists());
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    #[tokio::test]
    async fn names_a_new_version_instance_after_the_source() {
        let paths = temp_paths("update-name");
        let known = HashSet::new();
        let settings = InstanceSettings {
            name: "GTNH 2.8.4".into(),
            pack_version: "2.8.4".into(),
            ..InstanceSettings::default()
        };
        let (id, name) = unused_update_instance(&paths, &settings, "gtnh", "2.9.0", &known)
            .await
            .unwrap();
        assert_eq!(name, "GTNH 2.9.0");
        assert_eq!(id, "GTNH_2.9.0");
        // A taken name gets a numeric suffix instead of colliding.
        std::fs::create_dir_all(paths.instance_dir(&id).unwrap()).unwrap();
        let (next, _) = unused_update_instance(&paths, &settings, "gtnh", "2.9.0", &known)
            .await
            .unwrap();
        assert_eq!(next, "GTNH_2.9.0-1");
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    #[tokio::test]
    async fn installs_an_update_as_a_new_instance_and_leaves_the_source_intact() {
        let paths = temp_paths("update-new-instance");
        let source = paths.instance_dir("gtnh").unwrap();
        tokio::fs::create_dir_all(source.join(".minecraft/saves/world"))
            .await
            .unwrap();
        tokio::fs::write(source.join(".minecraft/saves/world/level.dat"), "world")
            .await
            .unwrap();
        tokio::fs::create_dir_all(source.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::write(source.join(".minecraft/config/custom.cfg"), "user value")
            .await
            .unwrap();
        tokio::fs::create_dir_all(source.join("persistent-minecraft/mods"))
            .await
            .unwrap();
        tokio::fs::write(source.join("persistent-minecraft/mods/extra.jar"), "mod")
            .await
            .unwrap();
        tokio::fs::write(source.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        let settings = InstanceSettings {
            name: "GTNH 2.8.4".into(),
            pack_version: "2.8.4".into(),
            pack_java_type: "java17+".into(),
            disabled_mods: vec![industrialis_core::instance_settings::DisabledMod {
                identity: "pack".into(),
                filename: "pack.jar".into(),
            }],
            ..InstanceSettings::default()
        };
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();

        let staging = paths.base().join("staging-new");
        tokio::fs::create_dir_all(staging.join(".minecraft/mods"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(staging.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::write(staging.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(staging.join(".minecraft/mods/pack.jar"), "pack")
            .await
            .unwrap();
        tokio::fs::write(staging.join(".minecraft/config/pack.cfg"), "pack default")
            .await
            .unwrap();

        let new_id = "GTNH_2.9.0";
        tokio::fs::create_dir_all(paths.instance_dir(new_id).unwrap())
            .await
            .unwrap();
        let ctx = progress_ctx(std::sync::Arc::new(|_| {}), "update-pack", "gtnh");
        apply_new_instance_staging(
            &paths,
            "gtnh",
            new_id,
            "GTNH 2.9.0",
            "2.9.0",
            "java17+",
            &[],
            &ctx,
            &staging,
            None,
        )
        .await
        .unwrap();

        // The source instance keeps its pack, world, and custom mod.
        assert_eq!(
            tokio::fs::read_to_string(source.join(".minecraft/saves/world/level.dat"))
                .await
                .unwrap(),
            "world"
        );
        assert!(source.join("persistent-minecraft/mods/extra.jar").exists());
        assert_eq!(
            load_instance_settings(&paths, "gtnh")
                .await
                .unwrap()
                .pack_version,
            "2.8.4"
        );

        let installed = paths.instance_dir(new_id).unwrap();
        assert_eq!(
            tokio::fs::read_to_string(installed.join(".minecraft/saves/world/level.dat"))
                .await
                .unwrap(),
            "world"
        );
        assert_eq!(
            tokio::fs::read_to_string(installed.join(".minecraft/config/custom.cfg"))
                .await
                .unwrap(),
            "user value"
        );
        assert!(!installed.join(".minecraft/mods/pack.jar").exists());
        assert!(installed.join(".minecraft/mods/pack.jar.disabled").exists());
        // Custom mods not selected to keep are dropped from the new instance.
        assert!(!installed
            .join("persistent-minecraft/mods/extra.jar")
            .exists());
        assert!(!installed.join(".minecraft/mods/extra.jar").exists());
        let saved = load_instance_settings(&paths, new_id).await.unwrap();
        assert_eq!(saved.name, "GTNH 2.9.0");
        assert_eq!(saved.pack_version, "2.9.0");
        assert!(!saved.imported);
        std::fs::remove_dir_all(paths.base()).unwrap();
    }

    fn build_pack_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut archive = zip::ZipWriter::new(&mut cursor);
            for (path, bytes) in entries {
                archive
                    .start_file(*path, zip::write::SimpleFileOptions::default())
                    .unwrap();
                std::io::Write::write_all(&mut archive, bytes).unwrap();
            }
            archive.finish().unwrap();
        }
        cursor.into_inner()
    }

    struct PackServer {
        address: std::net::SocketAddr,
        requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl PackServer {
        fn start(routes: HashMap<String, Vec<u8>>) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let req_clone = requests.clone();
            let stop_clone = shutdown.clone();
            let handle = std::thread::spawn(move || {
                while !stop_clone.load(std::sync::atomic::Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut socket, _)) => {
                            let _ = socket.set_nonblocking(false);
                            let _ = socket.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                            let _ = socket.set_write_timeout(Some(std::time::Duration::from_secs(2)));
                            let mut request = Vec::new();
                            let mut buf = [0u8; 1024];
                            while request.len() < 16_384 {
                                match std::io::Read::read(&mut socket, &mut buf) {
                                    Ok(0) | Err(_) => break,
                                    Ok(n) => {
                                        request.extend_from_slice(&buf[..n]);
                                        if request.windows(4).any(|w| w == b"\r\n\r\n") {
                                            break;
                                        }
                                    }
                                }
                            }
                            let req_str = String::from_utf8_lossy(&request);
                            let path = req_str
                                .lines()
                                .next()
                                .and_then(|l| l.split_whitespace().nth(1))
                                .unwrap_or("/")
                                .to_string();
                            req_clone.lock().unwrap().push(path.clone());
                            if let Some(body) = routes.get(&path) {
                                let header = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    body.len()
                                );
                                let _ = std::io::Write::write_all(&mut socket, header.as_bytes());
                                let _ = std::io::Write::write_all(&mut socket, body);
                            } else {
                                let header = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                let _ = std::io::Write::write_all(&mut socket, header.as_bytes());
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                address,
                requests,
                shutdown,
                handle: Some(handle),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://{}{}", self.address, path)
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Drop for PackServer {
        fn drop(&mut self) {
            self.shutdown
                .store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn test_catalog_entry(java8_url: String, java17_url: String) -> GtnhVersion {
        GtnhVersion {
            title: "GTNH".into(),
            description: "test".into(),
            release_date: "2026/01/01".into(),
            max_java_version: 25,
            mmc: crate::pack_files::GtnhMmcUrls {
                java8_url,
                java17_2x_url: java17_url,
            },
            client: crate::pack_files::GtnhClientUrls {
                java8_url: String::new(),
            },
        }
    }

    #[tokio::test]
    async fn update_in_place_cold_cache_fetches_baseline_and_survives_persistent_overlay_and_launch(
    ) {
        let old_zip = build_pack_zip(&[
            (
                "mmc-pack.json",
                br#"{"components":[{"uid":"org.lwjgl3"}]}"#,
            ),
            (
                ".minecraft/config/GTNewHorizons/dreamcraft.cfg",
                b"general {\r\n    B:UserTweak=false\r\n    S:ModPackVersion=2.9.0\r\n}\r\n",
            ),
            (
                ".minecraft/config/txloader/load/mainmenu/version.txt",
                b"GTNH 2.9.0",
            ),
            (
                ".minecraft/config/microblocks.cfg",
                b"\"minecraft:stone\":0\n",
            ),
            (
                ".minecraft/config/untouched.cfg",
                b"old_default=true\n",
            ),
            (
                ".minecraft/config/gadomancy.cfg",
                b"general {\n    B:ancientStoneRecipes=false\n}\n",
            ),
        ]);
        let new_zip = build_pack_zip(&[
            (
                "mmc-pack.json",
                br#"{"components":[{"uid":"org.lwjgl3"}]}"#,
            ),
            (
                ".minecraft/config/GTNewHorizons/dreamcraft.cfg",
                b"general {\r\n    B:UserTweak=false\r\n    S:ModPackVersion=2.9.2\r\n}\r\n",
            ),
            (
                ".minecraft/config/txloader/load/mainmenu/version.txt",
                b"GTNH 2.9.2",
            ),
            (
                ".minecraft/config/microblocks.cfg",
                b"\"minecraft:stone\":0\n\"etfuturum:black_glazed_terracotta\"\n",
            ),
            (
                ".minecraft/config/untouched.cfg",
                b"new_default=true\n",
            ),
            (
                ".minecraft/config/gadomancy.cfg",
                b"general {\n    B:ancientStoneRecipes=false\n    B:newGadomancy=true\n}\n",
            ),
        ]);

        let server = PackServer::start(HashMap::from([
            ("/2.9.0-17.zip".to_string(), old_zip),
            ("/2.9.2-17.zip".to_string(), new_zip),
        ]));
        let catalog = HashMap::from([
            (
                "2.9.0".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.0-17.zip")),
            ),
            (
                "2.9.2".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.2-17.zip")),
            ),
        ]);

        let paths = temp_paths("cold-cache-full");
        let instance = paths.instance_dir("gtnh").unwrap();
        for dir in [
            instance.join(".minecraft/config/GTNewHorizons"),
            instance.join(".minecraft/config/txloader/load/mainmenu"),
            instance.join("persistent-minecraft/config/GTNewHorizons"),
            instance.join("persistent-minecraft/config/txloader/load/mainmenu"),
        ] {
            tokio::fs::create_dir_all(dir).await.unwrap();
        }
        tokio::fs::write(
            instance.join("mmc-pack.json"),
            br#"{"components":[{"uid":"org.lwjgl3"}]}"#,
        )
        .await
        .unwrap();
        // Simulate an editor-persisted dreamcraft.cfg and version.txt from 2.9.0.
        let edited_dreamcraft =
            "general {\r\n    B:UserTweak=true\r\n    S:ModPackVersion=2.9.0\r\n}\r\n";
        tokio::fs::write(
            instance.join(".minecraft/config/GTNewHorizons/dreamcraft.cfg"),
            edited_dreamcraft,
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join("persistent-minecraft/config/GTNewHorizons/dreamcraft.cfg"),
            edited_dreamcraft,
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/txloader/load/mainmenu/version.txt"),
            "GTNH 2.9.0",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join("persistent-minecraft/config/txloader/load/mainmenu/version.txt"),
            "GTNH 2.9.0",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/microblocks.cfg"),
            "\"minecraft:stone\":0\n",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/untouched.cfg"),
            "old_default=true\r\n",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/gadomancy.cfg"),
            "general {\n    B:ancientStoneRecipes=true\n}\n",
        )
        .await
        .unwrap();
        let settings = InstanceSettings {
            name: "GTNH".into(),
            pack_version: "2.9.0".into(),
            pack_java_type: "java17+".into(),
            ..InstanceSettings::default()
        };
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();

        update_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.2",
            None,
            &[],
            std::sync::Arc::new(|_| {}),
            Some(&catalog),
        )
        .await
        .unwrap();

        // Simulate subsequent launch re-applying the persistent overlay.
        apply_persistent_minecraft(&instance).await.unwrap();

        assert_eq!(
            tokio::fs::read_to_string(
                instance.join(".minecraft/config/GTNewHorizons/dreamcraft.cfg")
            )
            .await
            .unwrap(),
            "general {\r\n    B:UserTweak=true\r\n    S:ModPackVersion=2.9.2\r\n}\r\n"
        );
        assert_eq!(
            tokio::fs::read_to_string(
                instance.join(".minecraft/config/txloader/load/mainmenu/version.txt")
            )
            .await
            .unwrap(),
            "GTNH 2.9.2"
        );
        assert!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/microblocks.cfg"))
                .await
                .unwrap()
                .contains("\"etfuturum:black_glazed_terracotta\"")
        );
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/untouched.cfg"))
                .await
                .unwrap(),
            "new_default=true\n"
        );
        assert!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/gadomancy.cfg"))
                .await
                .unwrap()
                .contains("B:newGadomancy=true")
        );
        let _ = std::fs::remove_dir_all(paths.base());
    }

    #[tokio::test]
    async fn update_retains_extracted_baseline_even_when_cache_write_fails() {
        let old_zip = build_pack_zip(&[
            ("mmc-pack.json", b"{}"),
            (".minecraft/config/untouched.cfg", b"old"),
        ]);
        let new_zip = build_pack_zip(&[
            ("mmc-pack.json", b"{}"),
            (".minecraft/config/untouched.cfg", b"new"),
        ]);
        let server = PackServer::start(HashMap::from([
            ("/2.9.0.zip".to_string(), old_zip),
            ("/2.9.2.zip".to_string(), new_zip),
        ]));
        let catalog = HashMap::from([
            (
                "2.9.0".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.0.zip")),
            ),
            (
                "2.9.2".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.2.zip")),
            ),
        ]);

        let paths = temp_paths("cache-write-fails");
        tokio::fs::create_dir_all(paths.base()).await.unwrap();
        // Block pack-cache creation with a regular file so store_pack_cache fails.
        tokio::fs::write(paths.pack_cache_root(), b"blocked")
            .await
            .unwrap();
        let instance = paths.instance_dir("gtnh").unwrap();
        tokio::fs::create_dir_all(instance.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::write(instance.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(instance.join(".minecraft/config/untouched.cfg"), "old")
            .await
            .unwrap();
        let settings = InstanceSettings {
            name: "GTNH".into(),
            pack_version: "2.9.0".into(),
            pack_java_type: "java17+".into(),
            ..InstanceSettings::default()
        };
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();

        update_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.2",
            Some("java17+"),
            &[],
            std::sync::Arc::new(|_| {}),
            Some(&catalog),
        )
        .await
        .unwrap();

        // Untouched config took the 2.9.2 default despite cache publication failing.
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/untouched.cfg"))
                .await
                .unwrap(),
            "new"
        );
        let _ = std::fs::remove_dir_all(paths.base());
    }

    #[tokio::test]
    async fn same_version_update_downloads_archive_only_once() {
        let pack_zip = build_pack_zip(&[
            ("mmc-pack.json", b"{}"),
            (".minecraft/config/a.cfg", b"default"),
        ]);
        let server = PackServer::start(HashMap::from([("/2.9.2.zip".to_string(), pack_zip)]));
        let catalog = HashMap::from([(
            "2.9.2".to_string(),
            test_catalog_entry(String::new(), server.url("/2.9.2.zip")),
        )]);

        let paths = temp_paths("same-version-once");
        let instance = paths.instance_dir("gtnh").unwrap();
        tokio::fs::create_dir_all(instance.join(".minecraft/config"))
            .await
            .unwrap();
        tokio::fs::write(instance.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(instance.join(".minecraft/config/a.cfg"), "user edit")
            .await
            .unwrap();
        let settings = InstanceSettings {
            name: "GTNH".into(),
            pack_version: "2.9.2".into(),
            pack_java_type: "java17+".into(),
            ..InstanceSettings::default()
        };
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();

        update_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.2",
            Some("java17+"),
            &[],
            std::sync::Arc::new(|_| {}),
            Some(&catalog),
        )
        .await
        .unwrap();

        assert_eq!(server.requests(), vec!["/2.9.2.zip".to_string()]);
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/a.cfg"))
                .await
                .unwrap(),
            "user edit"
        );
        let _ = std::fs::remove_dir_all(paths.base());
    }

    #[tokio::test]
    async fn update_as_new_uses_inferred_java8_baseline_and_failure_keeps_source_intact() {
        let old_java8_zip = build_pack_zip(&[
            (
                "mmc-pack.json",
                br#"{"components":[{"uid":"net.minecraft"},{"uid":"org.lwjgl"}]}"#,
            ),
            (".minecraft/config/untouched.cfg", b"java8-default"),
            (".minecraft/config/edited.cfg", b"java8-default"),
        ]);
        let new_java17_zip = build_pack_zip(&[
            (
                "mmc-pack.json",
                br#"{"components":[{"uid":"net.minecraft"},{"uid":"org.lwjgl3"}]}"#,
            ),
            (".minecraft/config/untouched.cfg", b"java17-default"),
            (".minecraft/config/edited.cfg", b"java17-default"),
        ]);
        let server = PackServer::start(HashMap::from([
            ("/2.8.0-java8.zip".to_string(), old_java8_zip),
            ("/2.9.2-java17.zip".to_string(), new_java17_zip),
        ]));
        let catalog = HashMap::from([
            (
                "2.8.0".to_string(),
                test_catalog_entry(
                    server.url("/2.8.0-java8.zip"),
                    server.url("/2.8.0-java17-wrong.zip"),
                ),
            ),
            (
                "2.9.2".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.2-java17.zip")),
            ),
            (
                "2.9.9".to_string(),
                test_catalog_entry(String::new(), server.url("/missing-404.zip")),
            ),
        ]);

        let paths = temp_paths("java8-to-17-new");
        let source = paths.instance_dir("gtnh").unwrap();
        tokio::fs::create_dir_all(source.join(".minecraft/config"))
            .await
            .unwrap();
        // Legacy Java 8 mmc-pack.json and empty pack_java_type in instance.json.
        tokio::fs::write(
            source.join("mmc-pack.json"),
            br#"{"components":[{"uid":"net.minecraft"},{"uid":"org.lwjgl"}]}"#,
        )
        .await
        .unwrap();
        tokio::fs::write(source.join(".minecraft/config/untouched.cfg"), "java8-default")
            .await
            .unwrap();
        tokio::fs::write(source.join(".minecraft/config/edited.cfg"), "user-value")
            .await
            .unwrap();
        tokio::fs::write(
            source.join("instance.json"),
            r#"{"name":"GTNH 2.8.0","pack_version":"2.8.0","pack_java_type":""}"#,
        )
        .await
        .unwrap();

        let outcome = install_update_as_new_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.2",
            Some("java17+"),
            &[],
            std::sync::Arc::new(|_| {}),
            Some(&catalog),
        )
        .await
        .unwrap();

        // Confirmed Java 8 baseline archive was requested, not Java 17+.
        assert_eq!(
            server.requests(),
            vec![
                "/2.8.0-java8.zip".to_string(),
                "/2.9.2-java17.zip".to_string()
            ]
        );
        let installed = paths.instance_dir(&outcome.instance_id).unwrap();
        assert_eq!(
            tokio::fs::read_to_string(installed.join(".minecraft/config/untouched.cfg"))
                .await
                .unwrap(),
            "java17-default"
        );
        assert_eq!(
            tokio::fs::read_to_string(installed.join(".minecraft/config/edited.cfg"))
                .await
                .unwrap(),
            "user-value"
        );

        // Failed update-as-new leaves the source completely intact and removes the failed target.
        let err = install_update_as_new_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.9",
            Some("java17+"),
            &[],
            std::sync::Arc::new(|_| {}),
            Some(&catalog),
        )
        .await;
        assert!(err.is_err());
        assert_eq!(
            tokio::fs::read_to_string(source.join(".minecraft/config/untouched.cfg"))
                .await
                .unwrap(),
            "java8-default"
        );
        assert!(!paths.instance_dir("GTNH_2.9.9").unwrap().exists());
        let _ = std::fs::remove_dir_all(paths.base());
    }

    #[tokio::test]
    async fn update_as_new_rejects_concurrent_in_place_update_without_touching_rollback() {
        let paths = temp_paths("concurrent-rollback-guard");
        let instance = paths.instance_dir("gtnh").unwrap();
        let rollback = rollback_dir(&paths, "gtnh");
        tokio::fs::create_dir_all(&instance).await.unwrap();
        tokio::fs::create_dir_all(&rollback).await.unwrap();
        tokio::fs::write(instance.join("in-progress.txt"), "swap")
            .await
            .unwrap();
        tokio::fs::write(rollback.join("original.txt"), "original")
            .await
            .unwrap();

        // Simulate an active in-place update holding the source instance lease.
        let _lease = crate::instance_guard::reserve_instances(&paths, &["gtnh"]).unwrap();
        let err = install_update_as_new_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.2",
            Some("java17+"),
            &[],
            std::sync::Arc::new(|_| {}),
            None,
        )
        .await;
        assert!(err.is_err());
        // Rollback and in-progress instance directories must remain untouched.
        assert!(rollback.join("original.txt").exists());
        assert!(instance.join("in-progress.txt").exists());
        drop(_lease);
        let _ = std::fs::remove_dir_all(paths.base());
    }

    #[tokio::test]
    async fn nested_instance_update_backs_up_and_restores_worlds() {
        let old_zip = build_pack_zip(&[
            ("mmc-pack.json", b"{}"),
            (".minecraft/config/a.cfg", b"old"),
        ]);
        let new_zip = build_pack_zip(&[
            ("mmc-pack.json", b"{}"),
            (".minecraft/config/a.cfg", b"new"),
        ]);
        let server = PackServer::start(HashMap::from([
            ("/2.9.0.zip".to_string(), old_zip),
            ("/2.9.2.zip".to_string(), new_zip),
        ]));
        let catalog = HashMap::from([
            (
                "2.9.0".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.0.zip")),
            ),
            (
                "2.9.2".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.2.zip")),
            ),
        ]);

        let paths = temp_paths("nested-worlds");
        let instance = paths.instance_dir("gtnh").unwrap();
        let nested = instance.join("GTNH-2.9.0");
        tokio::fs::create_dir_all(nested.join(".minecraft/saves/myworld"))
            .await
            .unwrap();
        tokio::fs::write(nested.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(
            nested.join(".minecraft/saves/myworld/level.dat"),
            "precious-world",
        )
        .await
        .unwrap();
        let settings = InstanceSettings {
            name: "GTNH".into(),
            pack_version: "2.9.0".into(),
            pack_java_type: "java17+".into(),
            ..InstanceSettings::default()
        };
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();

        let outcome = update_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.2",
            Some("java17+"),
            &[],
            std::sync::Arc::new(|_| {}),
            Some(&catalog),
        )
        .await
        .unwrap();

        let backup = outcome.backup.expect("nested worlds must be backed up");
        assert_eq!(
            tokio::fs::read_to_string(backup.join("saves/myworld/level.dat"))
                .await
                .unwrap(),
            "precious-world"
        );
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/saves/myworld/level.dat"))
                .await
                .unwrap(),
            "precious-world"
        );
        let _ = std::fs::remove_dir_all(paths.base());
    }

    #[tokio::test]
    async fn editor_saves_and_launch_overlays_enforce_version_markers_and_drop_retired_microblocks()
    {
        let old_zip = build_pack_zip(&[
            ("mmc-pack.json", b"{}"),
            (
                ".minecraft/config/GTNewHorizons/dreamcraft.cfg",
                b"general {\n    B:UserTweak=false\n    S:ModPackVersion=2.9.0\n}\n",
            ),
            (
                ".minecraft/config/txloader/load/mainmenu/version.txt",
                b"GTNH 2.9.0",
            ),
            (
                ".minecraft/config/DreamCoreMod.properties",
                b"displayedModpackVersion=2.9.0\notherProp=1\n",
            ),
            (
                ".minecraft/config/microblocks.cfg",
                b"\"oldmod:retired\":0\n\"minecraft:stone\":0\n",
            ),
            (".minecraft/config/tectech.cfg", b"old-tectech"),
        ]);
        let new_zip = build_pack_zip(&[
            ("mmc-pack.json", b"{}"),
            (
                ".minecraft/config/GTNewHorizons/dreamcraft.cfg",
                b"general {\n    B:UserTweak=false\n    S:ModPackVersion=2.9.2\n}\n",
            ),
            (
                ".minecraft/config/txloader/load/mainmenu/version.txt",
                b"GTNH 2.9.2",
            ),
            (
                ".minecraft/config/DreamCoreMod.properties",
                b"displayedModpackVersion=2.9.2\notherProp=1\n",
            ),
            (
                ".minecraft/config/microblocks.cfg",
                b"\"minecraft:stone\":0\n\"etfuturum:black_glazed_terracotta\"\n",
            ),
            (".minecraft/config/tectech.cfg", b"new-tectech"),
        ]);
        let server = PackServer::start(HashMap::from([
            ("/2.9.0.zip".to_string(), old_zip),
            ("/2.9.2.zip".to_string(), new_zip),
        ]));
        let catalog = HashMap::from([
            (
                "2.9.0".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.0.zip")),
            ),
            (
                "2.9.2".to_string(),
                test_catalog_entry(String::new(), server.url("/2.9.2.zip")),
            ),
        ]);

        let paths = temp_paths("markers-and-microblocks");
        let instance = paths.instance_dir("gtnh").unwrap();
        for dir in [
            instance.join(".minecraft/config/GTNewHorizons"),
            instance.join(".minecraft/config/txloader/load/mainmenu"),
            instance.join("persistent-minecraft/config"),
        ] {
            tokio::fs::create_dir_all(dir).await.unwrap();
        }
        tokio::fs::write(instance.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/GTNewHorizons/dreamcraft.cfg"),
            "general {\n    B:UserTweak=false\n    S:ModPackVersion=2.9.0\n}\n",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/txloader/load/mainmenu/version.txt"),
            "GTNH 2.9.0",
        )
        .await
        .unwrap();
        tokio::fs::write(
            instance.join(".minecraft/config/DreamCoreMod.properties"),
            "# runtime header\ndisplayedModpackVersion=2.9.0\notherProp=2\n",
        )
        .await
        .unwrap();
        // Persistent microblocks has retired old-pack entry + custom user entry.
        let mb = "\"oldmod:retired\":0\n\"minecraft:stone\":0\n\"mymod:custom\":0\n";
        tokio::fs::write(instance.join(".minecraft/config/microblocks.cfg"), mb)
            .await
            .unwrap();
        tokio::fs::write(
            instance.join("persistent-minecraft/config/microblocks.cfg"),
            mb,
        )
        .await
        .unwrap();
        // Untouched tectech.cfg (a PRESERVE_CONFIGS entry) should update to 2.9.2.
        tokio::fs::write(
            instance.join(".minecraft/config/tectech.cfg"),
            "old-tectech",
        )
        .await
        .unwrap();
        let settings = InstanceSettings {
            name: "GTNH".into(),
            pack_version: "2.9.0".into(),
            pack_java_type: "java17+".into(),
            ..InstanceSettings::default()
        };
        save_instance_settings(&paths, "gtnh", &settings)
            .await
            .unwrap();

        update_instance_with_catalog(
            &paths,
            "gtnh",
            "2.9.2",
            Some("java17+"),
            &[],
            std::sync::Arc::new(|_| {}),
            Some(&catalog),
        )
        .await
        .unwrap();

        // Untouched PRESERVE_CONFIGS entry updated to new pack default.
        assert_eq!(
            tokio::fs::read_to_string(instance.join(".minecraft/config/tectech.cfg"))
                .await
                .unwrap(),
            "new-tectech"
        );
        // CoreMod display version updated while user's otherProp=2 survived.
        let coremod =
            tokio::fs::read_to_string(instance.join(".minecraft/config/DreamCoreMod.properties"))
                .await
                .unwrap();
        assert!(coremod.contains("displayedModpackVersion=2.9.2"));
        assert!(coremod.contains("otherProp=2"));

        // Persistent microblocks dropped retired old-pack entry and kept custom entry.
        let live_mb = tokio::fs::read_to_string(instance.join(".minecraft/config/microblocks.cfg"))
            .await
            .unwrap();
        assert!(live_mb.contains("\"etfuturum:black_glazed_terracotta\""));
        assert!(live_mb.contains("\"mymod:custom\":0"));
        assert!(!live_mb.contains("\"oldmod:retired\":0"));

        // Editor save cannot edit version.txt and cannot downgrade ModPackVersion.
        assert!(crate::minecraft_files::write_file(
            &paths,
            "gtnh",
            "config/txloader/load/mainmenu/version.txt",
            "GTNH 2.9.0".into(),
            true,
            None,
        )
        .await
        .is_err());
        crate::minecraft_files::write_file(
            &paths,
            "gtnh",
            "config/GTNewHorizons/dreamcraft.cfg",
            "general {\n    B:UserTweak=true\n    S:ModPackVersion=2.9.0\n}\n".into(),
            true,
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            tokio::fs::read_to_string(
                instance.join(".minecraft/config/GTNewHorizons/dreamcraft.cfg")
            )
            .await
            .unwrap(),
            "general {\n    B:UserTweak=true\n    S:ModPackVersion=2.9.2\n}\n"
        );

        // Even if live files were tampered externally, launch-time overlay replay
        // heals them from the immutable pack markers snapshot.
        tokio::fs::write(
            instance.join(".minecraft/config/txloader/load/mainmenu/version.txt"),
            "TAMPERED",
        )
        .await
        .unwrap();
        apply_persistent_minecraft(&instance).await.unwrap();
        assert_eq!(
            tokio::fs::read_to_string(
                instance.join(".minecraft/config/txloader/load/mainmenu/version.txt")
            )
            .await
            .unwrap(),
            "GTNH 2.9.2"
        );
        let _ = std::fs::remove_dir_all(paths.base());
    }
}
