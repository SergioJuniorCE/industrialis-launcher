//! Port of `electron/backend/pack-cache.ts`: TTL pack archive cache.
//!
//! The TS backend resolves the cache root globally; here every function takes
//! the staging parent (install/update) or an explicit root so tests stay
//! hermetic. Layout: `<root>/pack-cache/<version>__<javaType>/{meta.json,pack/}`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tokio::sync::RwLock;

use crate::fs_utils::{copy_tree, exists, read_json_value, remove_if_exists, write_json};
use crate::paths::{sanitize_name, LauncherPaths};

const TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

fn cache_lock() -> &'static Arc<RwLock<()>> {
    static LOCK: OnceLock<Arc<RwLock<()>>> = OnceLock::new();
    LOCK.get_or_init(|| Arc::new(RwLock::new(())))
}

fn is_cache_timestamp_valid(cached_at_secs: i64, now: i64) -> bool {
    now.checked_sub(cached_at_secs)
        .is_some_and(|age| (0..=TTL_SECONDS).contains(&age))
}

/// Normalize known GTNH Java variant strings so cache keys, archive selection,
/// and settings stay consistent. Returns `None` for empty or unrecognized values.
pub fn canonical_pack_java_type(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "java8" | "java_8" | "java-8" | "8" => Some("java8"),
        "java17+" | "java17" | "java17_2x" | "java17-21" | "java17-25" | "java21" | "java25"
        | "17+" => Some("java17+"),
        _ => None,
    }
}

pub fn pack_cache_key(version: &str, java_type: &str) -> String {
    format!("{}__{}", sanitize_name(version), sanitize_name(java_type))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheMeta {
    pack_version: String,
    java_type: String,
    download_url: String,
    cached_at_secs: i64,
    last_used_at_secs: i64,
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn cache_root(paths: &LauncherPaths) -> PathBuf {
    paths.pack_cache_root()
}

fn entry_dir(paths: &LauncherPaths, key: &str) -> PathBuf {
    cache_root(paths).join(key)
}

async fn entry_valid(entry: &Path, url: &str) -> bool {
    let Some(meta_value) = read_json_value(&entry.join("meta.json")).await else {
        return false;
    };
    let Ok(meta): Result<CacheMeta, _> = serde_json::from_value(meta_value) else {
        return false;
    };
    meta.download_url == url
        && is_cache_timestamp_valid(meta.cached_at_secs, now_secs())
        && exists(&entry.join("pack")).await
}

/// Remove orphaned `.tmp` staging directories left behind by a crashed cache
/// publication. Safe to call during profile startup recovery before any pack
/// downloads start.
pub async fn cleanup_stale_tmp(paths: &LauncherPaths) -> Result<(), anyhow::Error> {
    let _guard = cache_lock().write().await;
    remove_if_exists(&cache_root(paths).join(".tmp")).await
}

async fn evict_expired_pack_cache_unlocked(paths: &LauncherPaths) -> Result<(), anyhow::Error> {
    let root = cache_root(paths);
    if !exists(&root).await {
        return Ok(());
    }
    let now = now_secs();
    let mut entries = tokio::fs::read_dir(&root).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Skip staging/internal directories such as `.tmp` so eviction never
        // deletes an in-progress cache publication.
        if name.starts_with('.') {
            continue;
        }
        if !tokio::fs::symlink_metadata(entry.path())
            .await
            .map(|m| m.is_dir())
            .unwrap_or(false)
        {
            continue;
        }
        let target = entry.path();
        let expired = match read_json_value(&target.join("meta.json")).await {
            Some(v) => serde_json::from_value::<CacheMeta>(v)
                .map(|m| !is_cache_timestamp_valid(m.cached_at_secs, now))
                .unwrap_or(true),
            None => true,
        };
        if expired {
            remove_if_exists(&target).await?;
        }
    }
    Ok(())
}

pub async fn evict_expired_pack_cache(paths: &LauncherPaths) -> Result<(), anyhow::Error> {
    let _guard = cache_lock().write().await;
    evict_expired_pack_cache_unlocked(paths).await
}

pub async fn lookup_pack_cache(
    paths: &LauncherPaths,
    version: &str,
    java_type: &str,
    url: &str,
) -> Result<Option<PathBuf>, anyhow::Error> {
    let _guard = cache_lock().write().await;
    // Cache maintenance is an optimization; never let it block an install.
    let _ = evict_expired_pack_cache_unlocked(paths).await;
    let entry = entry_dir(paths, &pack_cache_key(version, java_type));
    if !entry_valid(&entry, url).await {
        if exists(&entry).await {
            remove_if_exists(&entry).await?;
        }
        return Ok(None);
    }
    if let Some(meta_value) = read_json_value(&entry.join("meta.json")).await {
        if let Ok(mut meta) = serde_json::from_value::<CacheMeta>(meta_value) {
            meta.last_used_at_secs = now_secs();
            write_json(&entry.join("meta.json"), &serde_json::to_value(&meta)?).await?;
        }
    }
    Ok(Some(entry.join("pack")))
}

/// Look up a cached pack and copy a stable snapshot into `staging` while
/// holding a shared cache lock, so concurrent eviction or publication cannot
/// replace the entry mid-copy.
pub async fn lookup_and_copy_cached_pack(
    paths: &LauncherPaths,
    version: &str,
    java_type: &str,
    url: &str,
    staging: &Path,
) -> Result<bool, anyhow::Error> {
    {
        let _guard = cache_lock().write().await;
        let _ = evict_expired_pack_cache_unlocked(paths).await;
        let entry = entry_dir(paths, &pack_cache_key(version, java_type));
        if !entry_valid(&entry, url).await {
            if exists(&entry).await {
                remove_if_exists(&entry).await?;
            }
            return Ok(false);
        }
        if let Some(meta_value) = read_json_value(&entry.join("meta.json")).await {
            if let Ok(mut meta) = serde_json::from_value::<CacheMeta>(meta_value) {
                meta.last_used_at_secs = now_secs();
                let _ = write_json(&entry.join("meta.json"), &serde_json::to_value(&meta)?).await;
            }
        }
    }
    let guard = Arc::clone(cache_lock()).read_owned().await;
    let entry = entry_dir(paths, &pack_cache_key(version, java_type));
    if !entry_valid(&entry, url).await {
        return Ok(false);
    }
    let source = entry.join("pack");
    let staging = staging.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        if staging.exists() {
            std::fs::remove_dir_all(&staging)?;
        }
        copy_tree_sync(&source, &staging)
    })
    .await??;
    Ok(true)
}

fn copy_tree_sync(source: &Path, destination: &Path) -> Result<(), anyhow::Error> {
    let mut stack = vec![(source.to_path_buf(), destination.to_path_buf())];
    while let Some((from, to)) = stack.pop() {
        let meta = std::fs::symlink_metadata(&from)?;
        if meta.is_symlink() {
            continue;
        }
        if meta.is_dir() {
            std::fs::create_dir_all(&to)?;
            for entry in std::fs::read_dir(&from)? {
                let entry = entry?;
                stack.push((entry.path(), to.join(entry.file_name())));
            }
        } else if meta.is_file() {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

async fn find_cached_pack_unlocked(
    paths: &LauncherPaths,
    version: &str,
    java_type: &str,
) -> Option<PathBuf> {
    let entry = entry_dir(paths, &pack_cache_key(version, java_type));
    let meta_value = read_json_value(&entry.join("meta.json")).await?;
    let meta: CacheMeta = serde_json::from_value(meta_value).ok()?;
    (meta.pack_version == version
        && meta.java_type == java_type
        && is_cache_timestamp_valid(meta.cached_at_secs, now_secs())
        && exists(&entry.join("pack")).await)
        .then(|| entry.join("pack"))
}

/// Returns the cached pack for a version without requiring its download URL.
/// Updates use this to compare the installed configs against the pack they
/// came from, so only files the user actually changed are restored.
pub async fn find_cached_pack(
    paths: &LauncherPaths,
    version: &str,
    java_type: &str,
) -> Option<PathBuf> {
    let _guard = cache_lock().read().await;
    find_cached_pack_unlocked(paths, version, java_type).await
}

/// Copy only the config and script trees from a cached pack into an
/// operation-owned directory while holding the shared cache lock for the
/// lifetime of the blocking copy worker.
pub async fn snapshot_cached_pack_configs(
    paths: &LauncherPaths,
    version: &str,
    java_type: &str,
    destination: &Path,
) -> Result<bool, anyhow::Error> {
    let guard = Arc::clone(cache_lock()).read_owned().await;
    let Some(pack) = find_cached_pack_unlocked(paths, version, java_type).await else {
        return Ok(false);
    };
    let destination = destination.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        copy_pack_config_trees_sync(&pack, &destination)
    })
    .await??;
    Ok(true)
}

fn copy_pack_config_trees_sync(pack: &Path, destination: &Path) -> Result<(), anyhow::Error> {
    if destination.exists() {
        std::fs::remove_dir_all(destination)?;
    }
    std::fs::create_dir_all(destination)?;
    for rel in [
        "config",
        "scripts",
        ".minecraft/config",
        ".minecraft/scripts",
    ] {
        let src = pack.join(rel);
        if src.exists() {
            let dst = destination.join(rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            copy_tree_sync(&src, &dst)?;
        }
    }
    Ok(())
}

/// Copy config and script trees from `pack` (both root and `.minecraft/`
/// layouts) into `destination`.
pub async fn copy_pack_config_trees(pack: &Path, destination: &Path) -> Result<(), anyhow::Error> {
    let pack = pack.to_path_buf();
    let destination = destination.to_path_buf();
    tokio::task::spawn_blocking(move || copy_pack_config_trees_sync(&pack, &destination)).await?
}

pub async fn store_pack_cache(
    paths: &LauncherPaths,
    version: &str,
    java_type: &str,
    url: &str,
    staging: &Path,
) -> Result<(), anyhow::Error> {
    if !exists(staging).await {
        anyhow::bail!("cannot cache pack: staging directory missing");
    }
    let key = pack_cache_key(version, java_type);
    let entry = entry_dir(paths, &key);
    {
        let _guard = cache_lock().read().await;
        if entry_valid(&entry, url).await {
            return Ok(());
        }
    }
    let tmp_root = cache_root(paths).join(".tmp");
    tokio::fs::create_dir_all(&tmp_root).await?;
    let temp = tmp_root.join(format!("{key}-{}", uuid::Uuid::new_v4()));
    let populate = async {
        copy_tree(staging, &temp.join("pack")).await?;
        let timestamp = now_secs();
        write_json(
            &temp.join("meta.json"),
            &serde_json::to_value(&CacheMeta {
                pack_version: version.to_string(),
                java_type: java_type.to_string(),
                download_url: url.to_string(),
                cached_at_secs: timestamp,
                last_used_at_secs: timestamp,
            })?,
        )
        .await?;
        Ok::<(), anyhow::Error>(())
    }
    .await;
    if let Err(error) = populate {
        let _ = remove_if_exists(&temp).await;
        return Err(error);
    }

    let _guard = cache_lock().write().await;
    if entry_valid(&entry, url).await {
        let _ = remove_if_exists(&temp).await;
        return Ok(());
    }
    let publish = async {
        remove_if_exists(&entry).await?;
        if let Some(parent) = entry.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::rename(&temp, &entry).await?;
        Ok::<(), anyhow::Error>(())
    }
    .await;
    if let Err(error) = publish {
        let _ = remove_if_exists(&temp).await;
        return Err(error);
    }
    Ok(())
}

pub async fn copy_cached_pack_to_staging(
    cache_pack: &Path,
    staging: &Path,
) -> Result<(), anyhow::Error> {
    remove_if_exists(staging).await?;
    copy_tree(cache_pack, staging).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths(name: &str) -> LauncherPaths {
        let dir = std::env::temp_dir().join(format!(
            "industrialis-cache-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        LauncherPaths::new(dir)
    }

    #[tokio::test]
    async fn stores_hits_and_evicts() {
        let paths = temp_paths("cycle");
        let staging = paths.base().join("staging");
        tokio::fs::create_dir_all(staging.join("mods"))
            .await
            .unwrap();
        tokio::fs::write(staging.join("mmc-pack.json"), "{}")
            .await
            .unwrap();

        assert_eq!(
            lookup_pack_cache(&paths, "2.8.0", "java17+", "https://x/pack.zip")
                .await
                .unwrap(),
            None
        );
        store_pack_cache(&paths, "2.8.0", "java17+", "https://x/pack.zip", &staging)
            .await
            .unwrap();
        let hit = lookup_pack_cache(&paths, "2.8.0", "java17+", "https://x/pack.zip")
            .await
            .unwrap()
            .unwrap();
        assert!(hit.join("mmc-pack.json").exists());

        // A changed URL invalidates the entry.
        assert_eq!(
            lookup_pack_cache(&paths, "2.8.0", "java17+", "https://x/other.zip")
                .await
                .unwrap(),
            None
        );

        // Expired entries are evicted.
        store_pack_cache(&paths, "2.8.0", "java17+", "https://x/other.zip", &staging)
            .await
            .unwrap();
        let entry = entry_dir(&paths, &pack_cache_key("2.8.0", "java17+"));
        let mut meta: serde_json::Value = serde_json::from_str(
            &tokio::fs::read_to_string(entry.join("meta.json"))
                .await
                .unwrap(),
        )
        .unwrap();
        meta["cached_at_secs"] = serde_json::json!(0);
        tokio::fs::write(
            entry.join("meta.json"),
            serde_json::to_string(&meta).unwrap(),
        )
        .await
        .unwrap();
        evict_expired_pack_cache(&paths).await.unwrap();
        assert!(!entry.exists());
    }

    #[tokio::test]
    async fn finds_a_cached_pack_without_the_download_url() {
        let paths = temp_paths("find");
        let staging = paths.base().join("staging");
        tokio::fs::create_dir_all(&staging).await.unwrap();
        tokio::fs::write(staging.join("mmc-pack.json"), "{}")
            .await
            .unwrap();
        store_pack_cache(&paths, "2.8.0", "java17+", "https://x/pack.zip", &staging)
            .await
            .unwrap();
        let expected = entry_dir(&paths, &pack_cache_key("2.8.0", "java17+")).join("pack");
        assert_eq!(
            find_cached_pack(&paths, "2.8.0", "java17+").await,
            Some(expected)
        );
        assert!(find_cached_pack(&paths, "2.8.0", "java8").await.is_none());
        assert!(find_cached_pack(&paths, "2.9.0", "java17+")
            .await
            .is_none());
    }

    #[test]
    fn cache_keys_are_filename_safe() {
        assert_eq!(
            pack_cache_key("2.9.0-beta-1", "java17+"),
            "2.9.0-beta-1__java17+"
        );
        assert_eq!(pack_cache_key("a/b", "c d"), "a_b__c_d");
    }

    #[test]
    fn canonicalizes_known_java_variants_and_rejects_unknown() {
        assert_eq!(canonical_pack_java_type("java8"), Some("java8"));
        assert_eq!(canonical_pack_java_type(" Java_8 "), Some("java8"));
        assert_eq!(canonical_pack_java_type("java17+"), Some("java17+"));
        assert_eq!(canonical_pack_java_type("Java17"), Some("java17+"));
        assert_eq!(canonical_pack_java_type("java21"), Some("java17+"));
        assert_eq!(canonical_pack_java_type(""), None);
        assert_eq!(canonical_pack_java_type("custom-jvm"), None);
    }

    #[tokio::test]
    async fn concurrent_same_series_cache_writes_do_not_collide_or_mix_packs() {
        let paths = temp_paths("concurrent-series");
        let variants = [
            ("2.9.0", "java17+", "https://x/2.9.0-17.zip", "v290-17"),
            ("2.9.2", "java17+", "https://x/2.9.2-17.zip", "v292-17"),
            ("2.9.0", "java8", "https://x/2.9.0-8.zip", "v290-8"),
        ];
        let mut stagings = Vec::new();
        for (ver, java, _, marker) in &variants {
            let dir = paths.base().join(format!("src-{marker}"));
            tokio::fs::create_dir_all(dir.join(".minecraft/config"))
                .await
                .unwrap();
            tokio::fs::write(dir.join("mmc-pack.json"), "{}")
                .await
                .unwrap();
            tokio::fs::write(dir.join(".minecraft/config/id.txt"), marker)
                .await
                .unwrap();
            tokio::fs::write(dir.join(format!("{marker}.only")), marker)
                .await
                .unwrap();
            stagings.push((*ver, *java, dir));
        }

        let barrier = Arc::new(tokio::sync::Barrier::new(variants.len() + 1));
        let mut tasks = Vec::new();
        for (index, (ver, java, url, _)) in variants.iter().enumerate() {
            let p = paths.clone();
            let src = stagings[index].2.clone();
            let (ver, java, url) = (ver.to_string(), java.to_string(), url.to_string());
            let gate = barrier.clone();
            tasks.push(tokio::spawn(async move {
                gate.wait().await;
                store_pack_cache(&p, &ver, &java, &url, &src).await
            }));
        }
        // Run eviction concurrently with publication.
        let p_evict = paths.clone();
        let gate = barrier.clone();
        tasks.push(tokio::spawn(async move {
            gate.wait().await;
            evict_expired_pack_cache(&p_evict).await
        }));

        for task in tasks {
            task.await.unwrap().unwrap();
        }

        for (ver, java, _, marker) in &variants {
            let cached = find_cached_pack(&paths, ver, java).await.unwrap();
            assert_eq!(
                tokio::fs::read_to_string(cached.join(".minecraft/config/id.txt"))
                    .await
                    .unwrap(),
                *marker
            );
            assert!(cached.join(format!("{marker}.only")).exists());
            for (_, _, _, other) in &variants {
                if other != marker {
                    assert!(
                        !cached.join(format!("{other}.only")).exists(),
                        "pack {ver}/{java} leaked {other}.only"
                    );
                }
            }
        }
        let _ = std::fs::remove_dir_all(paths.base());
    }

    #[test]
    fn rejects_future_and_overflowing_cache_timestamps() {
        let now = 1_700_000_000_i64;
        assert!(is_cache_timestamp_valid(now, now));
        assert!(is_cache_timestamp_valid(now - TTL_SECONDS, now));
        assert!(!is_cache_timestamp_valid(now - TTL_SECONDS - 1, now));
        assert!(!is_cache_timestamp_valid(now + 1, now));
        assert!(!is_cache_timestamp_valid(i64::MIN, now));
        assert!(!is_cache_timestamp_valid(i64::MAX, now));
    }
}
