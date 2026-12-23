//! Resource-pack thumbnails: the `pack.png` that Minecraft shows for a pack.
//! They are display-only. Nothing read here is ever installed.
use crate::{content::ContentKind, minecraft_files::scoped, paths::LauncherPaths};
use anyhow::{ensure, Context};
use image::{imageops::FilterType, ImageFormat, ImageReader};
use std::io::{Cursor, Read};

const ENTRY: &str = "pack.png";
/// Enough for 48 px on a display with 200% scaling.
const SIDE: u32 = 96;
const MAX_SOURCE_SIDE: u32 = 2048;
const MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024;

/// Decode a `pack.png` and return it as a small PNG.
fn thumbnail(raw: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut reader = ImageReader::with_format(Cursor::new(raw), ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    reader.limits(limits);
    let image = reader.decode()?;
    let side = image.width().max(image.height());
    // Item-sized art keeps its hard pixel edges.
    let filter = if side <= 32 {
        FilterType::Nearest
    } else {
        FilterType::Triangle
    };
    let mut png = Vec::new();
    image
        .resize(SIDE, SIDE, filter)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok(png)
}

/// Offset of the central directory, from the end-of-archive record in `tail`.
pub(crate) fn directory_offset(tail: &[u8]) -> Option<u64> {
    let at = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let offset = tail.get(at + 16..at + 20)?;
    Some(u32::from_le_bytes(offset.try_into().ok()?).into())
}

/// Read `pack.png` from the bytes just before an archive's central directory.
/// Release archives store it last, so a large pack needs no full download.
pub(crate) fn from_archive_end(entries: &[u8]) -> Option<Vec<u8>> {
    let at = entries.windows(30 + ENTRY.len()).rposition(|w| {
        w.starts_with(b"PK\x03\x04")
            && w[26..28] == (ENTRY.len() as u16).to_le_bytes()
            && w[30..] == *ENTRY.as_bytes()
    })?;
    let header = &entries[at..];
    let short = |i: usize| usize::from(u16::from_le_bytes([header[i], header[i + 1]]));
    let data = header.get(30 + short(26) + short(28)..)?;
    let mut raw = Vec::new();
    match short(8) {
        // PNG decoding stops at the image's own end marker.
        0 => raw.extend_from_slice(data),
        8 => {
            flate2::read::DeflateDecoder::new(data)
                .take(MAX_SOURCE_BYTES)
                .read_to_end(&mut raw)
                .ok()?;
        }
        _ => return None,
    }
    thumbnail(&raw).ok()
}

/// The thumbnail of a pack in an instance, or `None` when it has none.
pub async fn installed(
    paths: &LauncherPaths,
    id: &str,
    filename: &str,
) -> anyhow::Result<Option<Vec<u8>>> {
    let (paths, id, filename) = (paths.clone(), id.to_owned(), filename.to_owned());
    tokio::task::spawn_blocking(move || {
        let rel = format!("{}/{filename}", ContentKind::ResourcePack.directory());
        let path = ["persistent-minecraft", ".minecraft"]
            .into_iter()
            .filter_map(|root| scoped(&paths, &id, root, &rel, false).ok())
            .find(|path| path.exists())
            .context("Resource pack not found")?;
        let mut raw = Vec::new();
        if path.is_dir() {
            let icon = path.join(ENTRY);
            if !icon.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
                return Ok(None);
            }
            std::fs::File::open(icon)?
                .take(MAX_SOURCE_BYTES)
                .read_to_end(&mut raw)?;
        } else {
            let mut archive = zip::ZipArchive::new(std::fs::File::open(path)?)?;
            let Ok(icon) = archive.by_name(ENTRY) else {
                return Ok(None);
            };
            icon.take(MAX_SOURCE_BYTES).read_to_end(&mut raw)?;
        }
        ensure!(!raw.is_empty(), "Empty pack thumbnail");
        thumbnail(&raw).map(Some)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, CompressionMethod};

    fn png(side: u32) -> Vec<u8> {
        let mut raw = Vec::new();
        image::RgbaImage::from_fn(side, side, |x, _| {
            image::Rgba(if x < side / 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            })
        })
        .write_to(&mut Cursor::new(&mut raw), ImageFormat::Png)
        .unwrap();
        raw
    }
    fn pack(entries: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, raw) in entries {
            let options = SimpleFileOptions::default().compression_method(method);
            zip.start_file(*name, options).unwrap();
            zip.write_all(raw).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_the_last_entry_without_the_rest_of_the_archive() {
        let icon = png(16);
        let filler = vec![7; 4096];
        for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
            let raw = pack(
                &[("assets/a/pack.png", &filler), ("pack.png", &icon)],
                method,
            );
            let end = directory_offset(&raw).unwrap() as usize;
            // Only a slice that starts inside the preceding entry.
            let start = end - (icon.len() + 60).min(end);
            let image = image::load_from_memory(&from_archive_end(&raw[start..end]).unwrap())
                .unwrap()
                .into_rgba8();
            assert_eq!(image.dimensions(), (SIDE, SIDE));
            // Pixel art is enlarged without blending the two halves.
            assert_eq!(image.get_pixel(SIDE / 2 - 1, 0).0, [255, 0, 0, 255]);
            assert_eq!(image.get_pixel(SIDE / 2, 0).0, [0, 0, 255, 255]);
        }
        let without = pack(&[("assets/a/pack.png", &icon)], CompressionMethod::Deflated);
        assert!(from_archive_end(&without).is_none());
        let broken = pack(&[("pack.png", b"not a png")], CompressionMethod::Stored);
        assert!(from_archive_end(&broken).is_none());
        assert!(directory_offset(b"no archive").is_none());
        assert!(thumbnail(&png(MAX_SOURCE_SIDE + 1)).is_err());
    }

    #[tokio::test]
    async fn installed_packs_use_their_own_thumbnail() {
        let paths = LauncherPaths::new(
            std::env::temp_dir().join(format!("industrialis-pack-icons-{}", uuid::Uuid::new_v4())),
        );
        let game = paths.instance_dir("pack").unwrap().join(".minecraft");
        let dir = game.join("resourcepacks");
        std::fs::create_dir_all(dir.join("Folder")).unwrap();
        std::fs::write(dir.join("Folder/pack.png"), png(64)).unwrap();
        let zip = |entries: &[(&str, &[u8])]| pack(entries, CompressionMethod::Deflated);
        std::fs::write(
            dir.join("first.zip"),
            zip(&[("pack.png", &png(16)), ("b", b"b")]),
        )
        .unwrap();
        std::fs::write(dir.join("plain.zip"), zip(&[("b", b"b")])).unwrap();
        for name in ["Folder", "first.zip"] {
            assert!(installed(&paths, "pack", name).await.unwrap().is_some());
        }
        assert!(installed(&paths, "pack", "plain.zip")
            .await
            .unwrap()
            .is_none());
        assert!(installed(&paths, "pack", "gone.zip").await.is_err());
        std::fs::remove_dir_all(paths.base()).unwrap();
    }
}
