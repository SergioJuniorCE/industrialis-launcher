//! GitHub release provider. Asset identity, compatibility and checksums are resolved
//! before installation; third-party downloads never go through the pack updater.
use crate::{
    content::{self, ContentKind, PendingContent, SourceRecord},
    pack_icons,
    paths::LauncherPaths,
};
use anyhow::{ensure, Context};
use serde::Deserialize;
use std::time::Duration;
pub const PROJECT_URL: &str = "https://github.com/ModernityGTNH/Modernity-GTNH";
const RELEASES_API: &str =
    "https://api.github.com/repos/ModernityGTNH/Modernity-GTNH/releases?per_page=30";

#[derive(Clone, Debug)]
pub struct ReleaseAsset {
    pub name: String,
    pub kind: ContentKind,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub release: String,
    pub series: String,
}
#[derive(Clone, Debug)]
pub struct ReleaseCatalog {
    pub tag: String,
    pub page: String,
    pub assets: Vec<ReleaseAsset>,
    /// Release files the launcher cannot verify or does not know how to install.
    pub unsupported: Vec<String>,
}

/// What a release file is for. Declared in the order they are shown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetGroup {
    Main,
    ConnectedTextures,
    UiStyle,
    BeeStyle,
    Textures,
    Other,
}
impl AssetGroup {
    pub const ALL: [Self; 6] = [
        Self::Main,
        Self::ConnectedTextures,
        Self::UiStyle,
        Self::BeeStyle,
        Self::Textures,
        Self::Other,
    ];
    /// Files in these groups replace each other, so only one belongs in a setup.
    pub fn pick_one(self) -> bool {
        !matches!(self, Self::Textures | Self::Other)
    }
}

/// Readable identity for a release file, derived from its name alone.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetInfo {
    pub group: AssetGroup,
    pub title: String,
    /// `None` for a file this launcher version has no description for.
    pub description: Option<&'static str>,
    /// The GTNH version a MyCTMLib JAR names as its target, such as `2.9.2`.
    pub built_for: Option<String>,
}

/// Classify a release file. Unknown add-ons still join the group their name
/// points at, so a third UI or bee style keeps the pick-one rule.
pub fn describe(name: &str) -> AssetInfo {
    let info = |group, title: &str, description| AssetInfo {
        group,
        title: title.into(),
        description,
        built_for: None,
    };
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    if let Some(rest) = stem.strip_prefix("MyCTMLib-") {
        let (version, target) = rest.split_once('-').unwrap_or((rest, ""));
        return AssetInfo {
            built_for: gtnh_target(target),
            ..info(
                AssetGroup::ConnectedTextures,
                &format!("MyCTMLib {version}"),
                Some("Mod that joins block textures."),
            )
        };
    }
    let Some(rest) = stem.strip_prefix("Modernity-") else {
        return info(AssetGroup::Other, &readable(stem), None);
    };
    let main = rest.strip_prefix("GTNH-").unwrap_or(rest);
    if main.starts_with(|c: char| c.is_ascii_digit()) {
        return info(
            AssetGroup::Main,
            "Modernity",
            Some("Modern blocks, items and effects."),
        );
    }
    match rest {
        "GTNH-UI" => info(
            AssetGroup::UiStyle,
            "Modernity UI",
            Some("AE2-style screens, inspired by Minecraft 1.21."),
        ),
        "GTNH-Dark-UI" => info(
            AssetGroup::UiStyle,
            "Modernity Dark UI",
            Some("Dark AE2-style screens."),
        ),
        "GTNHAddon-Just-Productive-Bees" => info(
            AssetGroup::BeeStyle,
            "Productive Bees",
            Some("Modern bees inspired by Productive Bees."),
        ),
        "GTNHAddon-Just-Forestry-Bees" => info(
            AssetGroup::BeeStyle,
            "Forestry Bees",
            Some("Classic Forestry bees instead of 3D models."),
        ),
        "GTNHAddon-OutlinedOres" => info(
            AssetGroup::Textures,
            "Outlined Ores",
            Some("Clearer border colors that make ores stand out."),
        ),
        "GTNHAddon-GTNHColorComponent" => info(
            AssetGroup::Textures,
            "GTNH Component Colors",
            Some("Component colors that match GTNH instead of GTM."),
        ),
        "GTNHAddon-NoMixinColorGCHeavyMaterial" => info(
            AssetGroup::Textures,
            "Solid Heavy Duty Plates",
            Some("Flat colors for GalaxySpace plates and ingots."),
        ),
        "GTNHAddon-GTNLResonaticCircuit" => info(
            AssetGroup::Textures,
            "GTNL Resonatic Circuits",
            Some("Alternative circuits for the GT Not Leisure mod."),
        ),
        "GTNHAddon-Medium-Large-Turbine" => info(
            AssetGroup::Textures,
            "Medium Large Turbine",
            Some("Improved large turbines that can share walls."),
        ),
        _ => {
            let title = readable(
                rest.strip_prefix("GTNHAddon-")
                    .or_else(|| rest.strip_prefix("GTNH-"))
                    .unwrap_or(rest),
            );
            let last = title.rsplit(' ').next().unwrap_or_default();
            let group = match last {
                "UI" => AssetGroup::UiStyle,
                "Bees" => AssetGroup::BeeStyle,
                _ => AssetGroup::Other,
            };
            info(group, &title, None)
        }
    }
}

fn mod_version(name: &str) -> Vec<u32> {
    let version = name.split('-').nth(1).unwrap_or_default();
    let version = version.strip_suffix(".jar").unwrap_or(version);
    version.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

/// `292` and `29x` are how MyCTMLib spells GTNH 2.9.2 and any 2.9.
fn gtnh_target(suffix: &str) -> Option<String> {
    match suffix.as_bytes() {
        [b'2', minor, b'x'] if minor.is_ascii_digit() => Some(format!("2.{}", *minor as char)),
        [b'2', minor, patch] if minor.is_ascii_digit() && patch.is_ascii_digit() => {
            Some(format!("2.{}.{}", *minor as char, *patch as char))
        }
        _ => None,
    }
}

/// `GTNHColor-Component` to `GTNH Color Component`.
fn readable(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut words = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '-' || c == '_' {
            words.push(' ');
            continue;
        }
        let starts_word = i > 0
            && c.is_ascii_uppercase()
            && (chars[i - 1].is_ascii_lowercase()
                || (chars[i - 1].is_ascii_uppercase()
                    && chars.get(i + 1).is_some_and(char::is_ascii_lowercase)));
        if starts_word {
            words.push(' ');
        }
        words.push(c);
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The build date in a weekly tag: `weekly-29x-2026-12-21` is `21 Dec 2026`.
pub fn build_date(tag: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = tag.rsplitn(4, '-');
    let day: u32 = parts.next()?.parse().ok()?;
    let month: usize = parts.next()?.parse().ok()?;
    let year: u32 = parts.next()?.parse().ok()?;
    let month = MONTHS.get(month.checked_sub(1)?)?;
    (year >= 2000 && (1..=31).contains(&day)).then(|| format!("{day} {month} {year}"))
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

pub fn pack_series(version: &str) -> anyhow::Result<String> {
    let pieces: Vec<_> = version.split('.').collect();
    ensure!(pieces.len() >= 2 && pieces[0] == "2" && ["8", "9"].contains(&pieces[1]), "Modernity weekly builds are available for GTNH 2.8 and 2.9. Set the instance pack version before browsing.");
    Ok(format!("2.{}", pieces[1]))
}
/// Weekly tags spell the series `weekly-29x-` since November 2026 and
/// `weekly-2.9.x-` before that. Undated or unknown spellings never match.
fn is_series_tag(tag: &str, series: &str) -> bool {
    tag.starts_with(&format!("weekly-{series}.x-"))
        || tag.starts_with(&format!("weekly-{}x-", series.replace('.', "")))
}
/// Shared third-party download policy: HTTPS only, GitHub hosts only, bounded
/// redirects. The recommended add-on catalog reuses it so both providers accept
/// the same URLs and refuse the same ones.
pub(crate) fn client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent("IndustrialisLauncher/third-party-content")
        .timeout(Duration::from_secs(180))
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let host = attempt.url().host_str().unwrap_or_default();
            if attempt.previous().len() >= 5
                || attempt.url().scheme() != "https"
                || ![
                    "github.com",
                    "api.github.com",
                    "release-assets.githubusercontent.com",
                    "objects.githubusercontent.com",
                ]
                .contains(&host)
            {
                attempt.error("Unexpected third-party download redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()?)
}
pub(crate) async fn bounded(response: reqwest::Response, limit: u64) -> anyhow::Result<Vec<u8>> {
    bounded_with(response, limit, |_| {}).await
}
async fn bounded_with(
    mut response: reqwest::Response,
    limit: u64,
    mut received: impl FnMut(u64),
) -> anyhow::Result<Vec<u8>> {
    ensure!(
        response.status().is_success(),
        "GitHub returned HTTP {}. Try again later or import a downloaded file.",
        response.status()
    );
    ensure!(
        response.content_length().is_none_or(|s| s <= limit),
        "Download exceeds its size limit"
    );
    let mut raw = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            raw.len() as u64 + chunk.len() as u64 <= limit,
            "Download exceeds its size limit"
        );
        raw.extend_from_slice(&chunk);
        received(raw.len() as u64);
    }
    Ok(raw)
}
pub async fn catalog(pack_version: &str) -> anyhow::Result<ReleaseCatalog> {
    let series = pack_series(pack_version)?;
    let raw = bounded(client()?.get(RELEASES_API).send().await?, 4 * 1024 * 1024).await?;
    parse_catalog(&raw, &series)
}
fn parse_catalog(raw: &[u8], series: &str) -> anyhow::Result<ReleaseCatalog> {
    let releases: Vec<Release> =
        serde_json::from_slice(raw).context("Invalid GitHub release catalog")?;
    let release = releases
        .into_iter()
        .filter(|r| !r.draft && is_series_tag(&r.tag_name, series) && r.published_at.is_some())
        .max_by(|a, b| a.published_at.cmp(&b.published_at))
        .context("No Modernity release matches this GTNH version")?;
    ensure!(
        release
            .tag_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'),
        "Invalid release tag"
    );
    let mut assets = Vec::new();
    let mut unsupported = Vec::new();
    for asset in release.assets {
        let kind = if asset.name.starts_with("Modernity-") && asset.name.ends_with(".zip") {
            ContentKind::ResourcePack
        } else if asset.name.starts_with("MyCTMLib-") && asset.name.ends_with(".jar") {
            ContentKind::Mod
        } else {
            unsupported.push(asset.name);
            continue;
        };
        let digest = asset
            .digest
            .and_then(|s| s.strip_prefix("sha256:").map(str::to_owned));
        let Some(sha256) =
            digest.filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            unsupported.push(asset.name);
            continue;
        };
        let item = ReleaseAsset {
            name: asset.name,
            kind,
            url: asset.browser_download_url,
            sha256,
            size: asset.size,
            release: release.tag_name.clone(),
            series: series.to_owned(),
        };
        validate_asset(&item)?;
        assets.push(item);
    }
    // Several versions of the MyCTMLib mod may be offered: newest first.
    assets.sort_by_cached_key(|asset| match asset.kind {
        ContentKind::ResourcePack => (false, std::cmp::Reverse(Vec::new())),
        ContentKind::Mod => (true, std::cmp::Reverse(mod_version(&asset.name))),
    });
    ensure!(
        !assets.is_empty(),
        "No checksum-verified Modernity assets are available"
    );
    Ok(ReleaseCatalog {
        page: format!("{PROJECT_URL}/releases/tag/{}", release.tag_name),
        tag: release.tag_name,
        assets,
        unsupported,
    })
}
fn validate_asset(asset: &ReleaseAsset) -> anyhow::Result<()> {
    ensure!(
        asset
            .release
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || [b'-', b'.'].contains(&b)),
        "Invalid release tag"
    );
    let recognized = match asset.kind {
        ContentKind::ResourcePack => {
            asset.name.starts_with("Modernity-") && asset.name.ends_with(".zip")
        }
        ContentKind::Mod => asset.name.starts_with("MyCTMLib-") && asset.name.ends_with(".jar"),
    };
    ensure!(recognized, "Release asset does not match its content type");
    ensure!(
        ["2.8", "2.9"].contains(&asset.series.as_str())
            && is_series_tag(&asset.release, &asset.series),
        "Release does not match the instance pack series"
    );
    ensure!(
        asset
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || [b'-', b'_', b'.'].contains(&b)),
        "Invalid release asset filename"
    );
    ensure!(
        asset.url
            == format!(
                "{PROJECT_URL}/releases/download/{}/{}",
                asset.release, asset.name
            ),
        "Unexpected release asset URL"
    );
    ensure!(
        asset.size > 0
            && asset.size <= crate::content_archive::MAX_ARCHIVE
            && asset.sha256.len() == 64
            && asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid release checksum or size"
    );
    Ok(())
}
/// Download progress for one file of an [`install`] call.
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub index: usize,
    pub received: u64,
}

/// Install the chosen files as one set. Everything is downloaded and verified
/// before the first write, and a failed write rolls the whole set back.
pub async fn install(
    paths: &LauncherPaths,
    id: &str,
    assets: Vec<ReleaseAsset>,
    mut progress: impl FnMut(Progress),
) -> anyhow::Result<usize> {
    for asset in &assets {
        validate_asset(asset)?;
    }
    ensure!(
        assets.iter().map(|asset| asset.size).sum::<u64>() <= content::MAX_INSTALL_BYTES,
        "The selected files exceed the 512 MB install limit"
    );
    let client = client()?;
    let mut pending = Vec::with_capacity(assets.len());
    for (index, asset) in assets.into_iter().enumerate() {
        progress(Progress { index, received: 0 });
        let response = client.get(&asset.url).send().await?;
        let raw = bounded_with(response, asset.size, |received| {
            progress(Progress { index, received })
        })
        .await?;
        verify_download(&asset, &raw)?;
        pending.push((
            asset.kind,
            PendingContent {
                name: asset.name,
                raw,
                source: SourceRecord {
                    project: PROJECT_URL.into(),
                    release: asset.release,
                    url: asset.url,
                    archive_sha256: asset.sha256,
                    pack_series: Some(asset.series),
                    provider: Some("modernity".into()),
                    project_id: None,
                    version_id: None,
                },
            },
        ));
    }
    content::install_mixed_batch(paths, id, pending).await
}

/// Enough for the archive's index of most files, and for any thumbnail.
const ICON_WINDOW: u64 = 128 * 1024;

/// Fetch the packs' own thumbnails, reporting each one as it arrives. Only the
/// end of an archive is read; files without a thumbnail there are skipped.
pub async fn icons(assets: Vec<ReleaseAsset>, mut found: impl FnMut(&ReleaseAsset, Vec<u8>)) {
    let Ok(client) = client() else { return };
    let mut tasks = tokio::task::JoinSet::new();
    for asset in assets {
        let client = client.clone();
        tasks.spawn(async move {
            let png = icon(&client, &asset).await;
            (asset, png)
        });
    }
    while let Some(result) = tasks.join_next().await {
        if let Ok((asset, Ok(Some(png)))) = result {
            found(&asset, png);
        }
    }
}

async fn icon(client: &reqwest::Client, asset: &ReleaseAsset) -> anyhow::Result<Option<Vec<u8>>> {
    validate_asset(asset)?;
    let start = asset.size.saturating_sub(ICON_WINDOW);
    let tail = byte_range(client, asset, start, asset.size).await?;
    let end = pack_icons::directory_offset(&tail)
        .filter(|end| *end < asset.size)
        .context("Invalid archive")?;
    let entries = if end >= start + ICON_WINDOW / 2 || start == 0 {
        let end = usize::try_from(end - start)?;
        tail.get(..end).context("Invalid archive")?.to_vec()
    } else {
        // The index of a large pack is longer than the first read.
        byte_range(client, asset, end.saturating_sub(ICON_WINDOW), end).await?
    };
    Ok(tokio::task::spawn_blocking(move || pack_icons::from_archive_end(&entries)).await?)
}

async fn byte_range(
    client: &reqwest::Client,
    asset: &ReleaseAsset,
    start: u64,
    end: u64,
) -> anyhow::Result<Vec<u8>> {
    let request = client
        .get(&asset.url)
        .header(reqwest::header::RANGE, format!("bytes={start}-{}", end - 1));
    let raw = bounded(request.send().await?, end - start).await?;
    ensure!(raw.len() as u64 == end - start, "Incomplete download");
    Ok(raw)
}

fn verify_download(asset: &ReleaseAsset, raw: &[u8]) -> anyhow::Result<()> {
    ensure!(
        raw.len() as u64 == asset.size && content::digest(raw).eq_ignore_ascii_case(&asset.sha256),
        "Download checksum mismatch; nothing was installed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_changed_asset_bytes_and_missing_checksums() {
        let raw = b"fixture";
        let asset = ReleaseAsset {
            name: "Modernity-2.9.x-abc.zip".into(),
            kind: ContentKind::ResourcePack,
            url: format!(
                "{PROJECT_URL}/releases/download/weekly-2.9.x-2026-10-12/Modernity-2.9.x-abc.zip"
            ),
            sha256: content::digest(raw),
            size: raw.len() as u64,
            release: "weekly-2.9.x-2026-10-12".into(),
            series: "2.9".into(),
        };
        assert!(verify_download(&asset, raw).is_ok());
        assert!(verify_download(&asset, b"changed").is_err());
        assert!(verify_download(&asset, b"truncated").is_err());
        let r = serde_json::json!([{"tag_name":asset.release,"draft":false,"published_at":"2026-10-12","assets":[{"name":asset.name,"browser_download_url":asset.url,"size":asset.size,"digest":null}]}]);
        assert!(parse_catalog(&serde_json::to_vec(&r).unwrap(), "2.9").is_err());
    }
    #[test]
    fn selects_matching_weekly_build_and_includes_optional_mods() {
        let mut r = serde_json::json!([{ "tag_name":"weekly-2.8.x-2026-10-12", "draft":false, "published_at":"2026-10-12", "assets":[] }, { "tag_name":"weekly-2.9.x-2026-10-05", "draft":false, "published_at":"2026-10-05", "assets":[] }]);
        for name in [
            "Modernity-2.9.x-abc.zip",
            "Modernity-GTNHAddon-OutlinedOres.zip",
            "MyCTMLib-1.9.2.jar",
            "MyCTMLib-1.10.0-292.jar",
            "unknown.exe",
        ] {
            r[1]["assets"].as_array_mut().unwrap().push(serde_json::json!({"name":name,"browser_download_url":format!("{PROJECT_URL}/releases/download/weekly-2.9.x-2026-10-05/{name}"),"size":100,"digest":format!("sha256:{}", "a".repeat(64))}));
        }
        let result = parse_catalog(&serde_json::to_vec(&r).unwrap(), "2.9").unwrap();
        assert_eq!(result.tag, "weekly-2.9.x-2026-10-05");
        assert_eq!(result.assets.len(), 4);
        assert_eq!(result.assets[2].name, "MyCTMLib-1.10.0-292.jar");
        assert_eq!(result.unsupported, ["unknown.exe"]);
        assert_eq!(result.assets[2].kind, ContentKind::Mod);
        r[1]["assets"][0]["browser_download_url"] = "https://example.com/untrusted".into();
        assert!(parse_catalog(&serde_json::to_vec(&r).unwrap(), "2.9").is_err());
        assert_eq!(pack_series("2.9.0-RC-2").unwrap(), "2.9");
        assert!(pack_series("2.7.4").is_err());
    }
    #[test]
    fn both_weekly_tag_spellings_match_and_the_newest_build_wins() {
        let release = |tag: &str, date: &str, name: &str| serde_json::json!({"tag_name":tag,"draft":false,"published_at":date,"assets":[{"name":name,"browser_download_url":format!("{PROJECT_URL}/releases/download/{tag}/{name}"),"size":100,"digest":format!("sha256:{}", "a".repeat(64))}]});
        let raw = serde_json::to_vec(&[
            release("weekly-28x-2026-12-28", "2026-12-28", "Modernity-28x-c.zip"),
            release("weekly-29x-2026-12-21", "2026-12-21", "Modernity-29x-b.zip"),
            release(
                "weekly-2.9.x-2026-10-26",
                "2026-10-26",
                "Modernity-2.9.x-a.zip",
            ),
        ])
        .unwrap();
        assert_eq!(
            parse_catalog(&raw, "2.9").unwrap().tag,
            "weekly-29x-2026-12-21"
        );
        assert_eq!(
            parse_catalog(&raw, "2.8").unwrap().tag,
            "weekly-28x-2026-12-28"
        );
        assert!(!is_series_tag("weekly-2026-09-21", "2.9"));
        assert_eq!(build_date("weekly-29x-2026-12-21").unwrap(), "21 Dec 2026");
        assert_eq!(build_date("weekly-2.8.x-2026-10-05").unwrap(), "5 Oct 2026");
        assert_eq!(build_date("weekly-29x"), None);
    }
    #[test]
    fn files_are_grouped_and_named_including_unknown_ones() {
        use AssetGroup::*;
        for (name, group, title) in [
            ("Modernity-29x-3ec37b4.zip", Main, "Modernity"),
            ("Modernity-2.8.x-dcda9a0.zip", Main, "Modernity"),
            ("Modernity-GTNH-2026-09-21.zip", Main, "Modernity"),
            ("Modernity-GTNH-UI.zip", UiStyle, "Modernity UI"),
            ("Modernity-GTNH-Dark-UI.zip", UiStyle, "Modernity Dark UI"),
            (
                "Modernity-GTNHAddon-Just-Forestry-Bees.zip",
                BeeStyle,
                "Forestry Bees",
            ),
            (
                "Modernity-GTNHAddon-OutlinedOres.zip",
                Textures,
                "Outlined Ores",
            ),
            (
                "MyCTMLib-1.5.2-292.jar",
                ConnectedTextures,
                "MyCTMLib 1.5.2",
            ),
            // Not published today: grouped by name, never described.
            ("Modernity-GTNH-Sepia-UI.zip", UiStyle, "Sepia UI"),
            ("Modernity-GTNHAddon-RoundBees.zip", BeeStyle, "Round Bees"),
            ("Modernity-GTNHAddon-ShinyCables.zip", Other, "Shiny Cables"),
        ] {
            let info = describe(name);
            assert_eq!((info.group, info.title.as_str()), (group, title), "{name}");
        }
        assert_eq!(describe("Modernity-GTNH-Sepia-UI.zip").description, None);
        assert_eq!(readable("GTNHColorComponent"), "GTNH Color Component");
        let target = |name| describe(name).built_for;
        assert_eq!(target("MyCTMLib-1.5.2-292.jar").as_deref(), Some("2.9.2"));
        assert_eq!(target("MyCTMLib-1.4.3-29x.jar").as_deref(), Some("2.9"));
        assert_eq!(target("MyCTMLib-1.4.2.jar"), None);
    }
}
