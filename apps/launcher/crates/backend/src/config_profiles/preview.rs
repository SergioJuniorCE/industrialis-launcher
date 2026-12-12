//! Review a concrete instance's edits and keep one reversible in-memory snapshot.
use super::{
    ensure_inside, plan_changes, scoped, split_setting, validate_destination, with_config_write,
    write_changes, ApplyReport, Change, ConfigProfile, LauncherPaths,
};
use anyhow::{ensure, Context};
use std::{fmt, path::Path, sync::Arc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueChange {
    pub root: String,
    pub file: String,
    pub key: String,
    /// One-based, including comments and blank lines.
    pub line: usize,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub changes: Vec<ValueChange>,
    pub report: ApplyReport,
    profile: ConfigProfile,
    snapshot: Undo,
}

/// Bound to the original instance. Clones share the file buffers.
#[derive(Clone)]
pub struct Undo(Arc<[Change]>);

impl fmt::Debug for Undo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Undo")
            .field("files", &self.0.len())
            .finish()
    }
}

fn location<'a>(instance: &Path, path: &'a Path) -> anyhow::Result<(&'a str, String)> {
    let mut parts = path.strip_prefix(instance)?.iter();
    let root = parts
        .next()
        .and_then(|p| p.to_str())
        .context("Missing config root")?;
    ensure!(
        matches!(root, ".minecraft" | "persistent-minecraft"),
        "Unexpected config root"
    );
    let file = parts
        .as_path()
        .to_str()
        .context("Invalid config path")?
        .replace('\\', "/");
    Ok((root, file))
}

/// Read only. Missing settings are reported separately from actual changes.
pub async fn preview(
    paths: &LauncherPaths,
    id: &str,
    profile: ConfigProfile,
) -> anyhow::Result<Preview> {
    let paths = paths.clone();
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        for rule in &profile.overrides {
            ensure!(
                !rule.value.contains(['\r', '\n']),
                "Expected a single-line value for {}",
                rule.key
            );
        }
        let instance = paths.instance_dir(&id)?;
        let (files, report) = plan_changes(&paths, &id, &profile)?;
        let mut changes = Vec::new();
        for change in &files {
            let (root, file) = location(&instance, &change.path)?;
            let old = std::str::from_utf8(&change.old)?;
            let new = std::str::from_utf8(&change.new)?;
            for (index, (before, after)) in old.lines().zip(new.lines()).enumerate() {
                if before == after {
                    continue;
                }
                let (key, before, _) = split_setting(before).context("Invalid original setting")?;
                let (_, after, _) = split_setting(after).context("Invalid updated setting")?;
                changes.push(ValueChange {
                    root: root.into(),
                    file: file.clone(),
                    line: index + 1,
                    key: key.into(),
                    before: before.trim_end().into(),
                    after: after.trim_end().into(),
                });
            }
        }
        Ok(Preview {
            changes,
            report,
            profile,
            snapshot: Undo(files.into()),
        })
    })
    .await?
}

/// Re-plan under the same lease as regular profile writes. This also detects
/// newly generated files, changed overlays and previously missing settings.
pub async fn apply(
    paths: &LauncherPaths,
    id: &str,
    preview: Preview,
) -> anyhow::Result<(ApplyReport, Undo)> {
    with_config_write(paths, id, move |paths, id| {
        let (files, report) = plan_changes(paths, id, &preview.profile)?;
        ensure!(
            files.as_slice() == preview.snapshot.0.as_ref() && report == preview.report,
            "Configuration changed since review. Refresh the preview and try again."
        );
        write_changes(&files)?;
        Ok((report, preview.snapshot))
    })
    .await
}

/// Refuse the entire restore if any destination moved or received later edits.
pub async fn undo(paths: &LauncherPaths, id: &str, undo: Undo) -> anyhow::Result<()> {
    with_config_write(paths, id, move |paths, id| {
        let instance = paths.instance_dir(id)?;
        let mut reverse = Vec::new();
        for change in undo.0.iter() {
            let (root, file) = location(&instance, &change.path)?;
            let path = scoped(paths, id, root, &file, false)?;
            validate_destination(&path)?;
            ensure_inside(paths, id, root, &path)?;
            let old = std::fs::read(&path)?;
            ensure!(
                old == change.new,
                "Cannot undo because {root}/{file} changed after applying tweaks."
            );
            reverse.push(Change {
                path,
                old,
                new: change.old.clone(),
            });
        }
        write_changes(&reverse)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_profiles::ConfigOverride;
    use std::{fs, path::PathBuf};

    const ORIGINAL: &str = "# config\r\n    B:\"Enable feature\" = true  \r\nI:other=7\r\n";
    const OVERLAY: &str = "[player]\nEnable feature: yes\n[admin]\nEnable feature: true\n";

    fn fixture() -> (LauncherPaths, PathBuf, PathBuf, ConfigProfile) {
        let paths = LauncherPaths::new(
            std::env::temp_dir().join(format!("industrialis-preview-{}", uuid::Uuid::new_v4())),
        );
        let dir = paths.instance_dir("pack").unwrap();
        let live = dir.join(".minecraft/config/example.cfg");
        let overlay = dir.join("persistent-minecraft/config/example.cfg");
        for (path, text) in [(&live, ORIGINAL), (&overlay, OVERLAY)] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let profile = ConfigProfile {
            name: "Test".into(),
            overrides: vec![ConfigOverride {
                file: "config/example.cfg".into(),
                key: "Enable feature".into(),
                value: "false".into(),
            }],
        };
        (paths, live, overlay, profile)
    }

    #[tokio::test]
    async fn review_real_values_and_restore_exact_bytes() {
        let (paths, live, overlay, mut profile) = fixture();
        profile.overrides.push(ConfigOverride {
            key: "absent".into(),
            ..profile.overrides[0].clone()
        });
        let review = preview(&paths, "pack", profile).await.unwrap();
        assert_eq!(review.report.skipped.len(), 1);
        assert_eq!(review.report.changed_files, 2);
        assert_eq!(review.changes.len(), 3);
        assert_eq!(
            review.changes[0],
            ValueChange {
                root: ".minecraft".into(),
                file: "config/example.cfg".into(),
                key: "Enable feature".into(),
                before: "true".into(),
                after: "false".into(),
                line: 2,
            }
        );
        assert_eq!(review.changes[1].root, "persistent-minecraft");
        assert_eq!(review.changes[1].before, "yes");
        assert_eq!(review.changes[2].line, 4);
        assert_eq!(fs::read(&live).unwrap(), ORIGINAL.as_bytes());
        assert_eq!(fs::read(&overlay).unwrap(), OVERLAY.as_bytes());
        let (report, token) = apply(&paths, "pack", review.clone()).await.unwrap();
        assert_eq!(report, review.report);
        assert_eq!(
            fs::read_to_string(&live).unwrap(),
            ORIGINAL.replace("true", "false")
        );
        assert_eq!(
            fs::read_to_string(&overlay)
                .unwrap()
                .matches("false")
                .count(),
            2
        );
        assert!(apply(&paths, "pack", review).await.is_err());
        assert!(undo(&paths, "different", token.clone()).await.is_err());
        undo(&paths, "pack", token.clone()).await.unwrap();
        assert_eq!(fs::read(&live).unwrap(), ORIGINAL.as_bytes());
        assert_eq!(fs::read(&overlay).unwrap(), OVERLAY.as_bytes());
        assert!(undo(&paths, "pack", token).await.is_err());
    }

    #[tokio::test]
    async fn stale_review_and_stale_undo_leave_all_files_alone() {
        let (paths, live, overlay, profile) = fixture();
        let review = preview(&paths, "pack", profile.clone()).await.unwrap();
        fs::write(&overlay, format!("{OVERLAY}# later\n")).unwrap();
        assert!(apply(&paths, "pack", review).await.is_err());
        assert_eq!(fs::read_to_string(&live).unwrap(), ORIGINAL);
        let review = preview(&paths, "pack", profile).await.unwrap();
        let (_, token) = apply(&paths, "pack", review).await.unwrap();
        fs::write(&overlay, "manual edits").unwrap();
        assert!(undo(&paths, "pack", token).await.is_err());
        assert_eq!(
            fs::read_to_string(&live).unwrap(),
            ORIGINAL.replace("true", "false")
        );
        assert_eq!(fs::read_to_string(&overlay).unwrap(), "manual edits");
    }

    #[tokio::test]
    async fn only_final_changes_count_and_new_files_invalidate_review() {
        let (paths, _, overlay, mut profile) = fixture();
        fs::remove_file(&overlay).unwrap();
        profile.overrides.push(ConfigOverride {
            value: "true".into(),
            ..profile.overrides[0].clone()
        });
        let review = preview(&paths, "pack", profile).await.unwrap();
        assert!(review.changes.is_empty());
        assert_eq!(review.report.changed_files, 0);
        fs::write(&overlay, OVERLAY).unwrap();
        assert!(apply(&paths, "pack", review).await.is_err());
        assert_eq!(fs::read_to_string(&overlay).unwrap(), OVERLAY);
    }

    #[tokio::test]
    async fn rejects_unsafe_input_and_respects_instance_lease() {
        let (paths, _, _, mut profile) = fixture();
        let review = preview(&paths, "pack", profile.clone()).await.unwrap();
        let _lease = crate::instance_guard::reserve_instances(&paths, &["pack"]).unwrap();
        assert!(apply(&paths, "pack", review).await.is_err());
        profile.overrides[0].value = "false\nB:other=true".into();
        assert!(preview(&paths, "pack", profile.clone()).await.is_err());
        profile.overrides[0].value = "false".into();
        profile.overrides[0].file = "../outside.cfg".into();
        assert!(preview(&paths, "pack", profile).await.is_err());
    }
}
