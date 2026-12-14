//! Local copies of user-selected instance header artwork.
use crate::paths::LauncherPaths;
use anyhow::{ensure, Result};
use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

pub fn path(paths: &LauncherPaths, key: &str) -> Option<PathBuf> {
    (key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| paths.base().join("backgrounds").join(format!("{key}.jpg")))
}

fn prepare(source: &Path) -> Result<Vec<u8>> {
    const MAX: u64 = 32 * 1024 * 1024;
    let file = std::fs::File::open(source)?;
    ensure!(file.metadata()?.is_file(), "Choose an image file");
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX, "Choose an image under 32 MB");
    let reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    ensure!(
        matches!(
            reader.format(),
            Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)
        ),
        "Choose a JPEG, PNG or WebP image"
    );
    let (w, h) = reader.into_dimensions()?;
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 40_000_000,
        "Choose an image up to 40 megapixels"
    );
    let mut image = image::load_from_memory(&bytes)?;
    if w > 3840 || h > 2160 {
        image = image.thumbnail(3840, 2160);
    }
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92)
        .encode_image(&image.into_rgb8())?;
    Ok(jpeg)
}

pub async fn import(paths: LauncherPaths, source: PathBuf) -> Result<String> {
    let _lease = crate::lifecycle::admit(&paths)?;
    let jpeg = tokio::task::spawn_blocking(move || prepare(&source)).await??;
    let key = format!("{:x}", Sha256::digest(&jpeg));
    let target = path(&paths, &key).expect("SHA-256 hex digest");
    crate::profile_store::mutate(async move {
        tokio::fs::create_dir_all(paths.base().join("backgrounds")).await?;
        tokio::task::spawn_blocking(move || crate::fs_utils::write_atomic(&target, &jpeg)).await?
    })
    .await?;
    Ok(key)
}
