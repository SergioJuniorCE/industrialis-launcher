//! Resource-pack thumbnails, shared by the installed list and the Modernity
//! window. Rows show a neutral tile until an image arrives, or when there is none.
use super::LauncherRoot;
use crate::{
    theme::ActiveTheme,
    ui::{icon, tint},
};
use gpui::{div, img, prelude::*, px, Context, Div, FontWeight, Image, ImageFormat, ObjectFit};
use industrialis_backend::{
    content::{ContentEntry, ContentKind},
    modernity, pack_icons,
};
use std::{collections::HashMap, sync::Arc};

/// Images by archive checksum. `None` is requested, or has no usable thumbnail.
#[derive(Default)]
pub(super) struct PackIcons(HashMap<String, Option<Arc<Image>>>);

impl PackIcons {
    pub(super) fn get(&self, key: &str) -> Option<Arc<Image>> {
        self.0.get(key).cloned().flatten()
    }
    fn insert(&mut self, key: String, png: Vec<u8>) {
        let image = Image::from_bytes(ImageFormat::Png, png);
        self.0.insert(key, Some(Arc::new(image)));
    }
}

/// A release file and its installed copy share one image.
pub(super) fn installed_key(id: &str, entry: &ContentEntry) -> String {
    match &entry.source {
        Some(source) => source.archive_sha256.to_lowercase(),
        None => format!("{id}/{}/{}", entry.filename, entry.size_bytes),
    }
}

fn tile(side: f32) -> Div {
    div()
        .size(px(side))
        .flex_shrink_0()
        .rounded(px(8.0))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
}

pub(super) fn pack_icon(theme: &ActiveTheme, image: Option<Arc<Image>>, side: f32) -> Div {
    let tile = tile(side).bg(tint(theme.muted_foreground(), 0.12));
    match image {
        Some(image) => tile.child(
            img(image)
                .size_full()
                .rounded(px(8.0))
                .object_fit(ObjectFit::Contain),
        ),
        None => tile
            .text_color(theme.muted_foreground())
            .child(icon("image", side * 0.45)),
    }
}

/// Stands in for artwork like a logo does, so it keeps its color in every theme.
pub(super) fn initials_icon(initials: &'static str, side: f32) -> Div {
    tile(side)
        .bg(gpui::rgb(0x4f46e5))
        .text_color(gpui::rgb(0xffffff))
        .text_size(px(side * 0.32))
        .font_weight(FontWeight::BOLD)
        .child(initials)
}

impl LauncherRoot {
    /// Fetch thumbnails for the release shown to `id`. A missing one is not an
    /// error; checking for a new build asks for it again.
    pub(super) fn load_release_icons(&mut self, id: &str, cx: &mut Context<Self>) {
        let ui = &mut self.content_ui;
        let Some(catalog) = ui.states.get(id).and_then(|s| s.modernity.catalog.as_ref()) else {
            return;
        };
        let assets: Vec<_> = catalog
            .assets
            .iter()
            .filter(|asset| asset.kind == ContentKind::ResourcePack)
            .filter(|asset| ui.icons.get(&asset.sha256.to_lowercase()).is_none())
            .cloned()
            .collect();
        if assets.is_empty() {
            return;
        }
        let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
        self.data
            .rt
            .spawn(modernity::icons(assets, move |asset, png| {
                let _ = send.send((asset.sha256.to_lowercase(), png));
            }));
        cx.spawn(async move |view, cx| {
            while let Some((key, png)) = receive.recv().await {
                let _ = view.update(cx, |v, cx| {
                    v.content_ui.icons.insert(key, png);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Read thumbnails of installed packs from disk, once per file.
    pub(super) fn load_installed_icons(&mut self, id: &str, cx: &mut Context<Self>) {
        let ui = &mut self.content_ui;
        let Some(state) = ui.states.get(id) else {
            return;
        };
        let mut wanted = Vec::new();
        for entry in &state.entries {
            let key = installed_key(id, entry);
            if !ui.icons.0.contains_key(&key) {
                ui.icons.0.insert(key.clone(), None);
                wanted.push((key, entry.filename.clone()));
            }
        }
        if wanted.is_empty() {
            return;
        }
        let (paths, rt, id) = (self.data.paths.clone(), self.data.rt.clone(), id.to_owned());
        cx.spawn(async move |view, cx| {
            for (key, filename) in wanted {
                let (paths, id) = (paths.clone(), id.clone());
                let result = rt
                    .spawn(async move { pack_icons::installed(&paths, &id, &filename).await })
                    .await;
                if let Ok(Ok(Some(png))) = result {
                    let _ = view.update(cx, |v, cx| {
                        v.content_ui.icons.insert(key, png);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{content::AddOnTab, instance_settings::DetailTab, test_support::Fixture};
    use gpui::TestAppContext;
    use std::io::{Cursor, Write};

    #[gpui::test]
    async fn installed_packs_show_the_thumbnail_from_their_archive(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["pack"]);
        let dir = fixture
            .paths
            .instance_dir("pack")
            .unwrap()
            .join(".minecraft/resourcepacks");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, entry) in [("art.zip", "pack.png"), ("plain.zip", "pack.mcmeta")] {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file(entry, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(include_bytes!("../../assets/brand.png"))
                .unwrap();
            std::fs::write(dir.join(name), zip.finish().unwrap().into_inner()).unwrap();
        }
        let (_window, root) = fixture.open(cx, |v| {
            v.selected_id = Some("pack".into());
            v.instance_ui.detail_tab = DetailTab::Mods;
            v.content_ui.tab = AddOnTab::ResourcePacks;
        });
        let shown = |v: &LauncherRoot, name: &str| {
            let entries = &v.content_ui.states.get("pack")?.entries;
            let entry = entries.iter().find(|entry| entry.filename == name)?;
            v.content_ui.icons.get(&installed_key("pack", entry))
        };
        fixture
            .until(cx, &root, |v| shown(v, "art.zip").is_some())
            .await;
        assert!(root.read_with(cx, |v, _| shown(v, "plain.zip").is_none()));
        fixture.cleanup();
    }
}
