//! Modernity release picker, a window opened from Add-ons > Resource packs. Files
//! are grouped by purpose, groups whose files replace each other take one choice,
//! and the whole selection is installed as one set.
use super::{
    content::{Change, ContentState},
    pack_icons::{initials_icon, pack_icon},
    Dialog, LauncherRoot,
};
use crate::{
    state::format_bytes,
    theme::{readable_color, ActiveTheme},
    ui::{btn, card, icon, icon_btn, progress_ring, spinner, tint, ButtonVariant},
};
use gpui::{
    accesskit, div, prelude::*, px, AnyElement, Context, Div, FontWeight, Image, KeyDownEvent,
    MouseButton,
};
use industrialis_backend::{
    content::{ContentEntry, ContentKind},
    modernity::{self, AssetGroup, AssetInfo, Progress, ReleaseAsset, ReleaseCatalog},
    pack_files::mod_identity_from_filename,
};

use std::sync::Arc;

const GTNL_PREFIX: &str = "sciencenotleisure";
const ROW_HEIGHT: f32 = 68.0;

#[derive(Default)]
pub(super) struct BrowserState {
    pub(super) catalog: Option<ReleaseCatalog>,
    /// The pack version `catalog` or `error` was requested for.
    pub(super) version: String,
    loading: bool,
    error: Option<String>,
    pub(super) picked: Vec<String>,
    pub(super) install: Option<Install>,
    pub(super) notice: Option<String>,
}

pub(super) struct Install {
    files: Vec<(String, u64)>,
    progress: Progress,
}
impl Install {
    pub(super) fn new(assets: &[ReleaseAsset]) -> Self {
        Self {
            files: assets.iter().map(|a| (a.name.clone(), a.size)).collect(),
            progress: Progress {
                index: 0,
                received: 0,
            },
        }
    }
    pub(super) fn advance(&mut self, progress: Progress) {
        self.progress = progress;
    }
    /// Downloaded share of one file, or `None` when it is not in this install.
    fn share(&self, name: &str) -> Option<f32> {
        let index = self.files.iter().position(|(file, _)| file == name)?;
        Some(match index.cmp(&self.progress.index) {
            std::cmp::Ordering::Less => 1.0,
            std::cmp::Ordering::Equal => {
                self.progress.received as f32 / self.files[index].1.max(1) as f32
            }
            std::cmp::Ordering::Greater => 0.0,
        })
    }
    pub(super) fn summary(&self) -> String {
        let Progress { index, received } = self.progress;
        let Some((name, size)) = self.files.get(index) else {
            return "Installing...".into();
        };
        let count = self.files.len();
        if index + 1 == count && received >= *size {
            return "Checking and saving files...".into();
        }
        let before: u64 = self.files[..index].iter().map(|(_, size)| size).sum();
        let total: u64 = self.files.iter().map(|(_, size)| size).sum();
        format!(
            "Downloading {} ({} of {count}), {}%",
            modernity::describe(name).title,
            index + 1,
            (before + received) * 100 / total.max(1)
        )
    }
}

/// How a release file relates to what the instance already has.
#[derive(Debug, PartialEq)]
enum Presence {
    Absent,
    Installed {
        managed: bool,
    },
    /// Same filename, different bytes: installing would collide.
    Outdated {
        managed: bool,
    },
    /// Another version of the same mod. Only one can be installed.
    OtherVersion(String),
}

fn presence(asset: &ReleaseAsset, packs: &[ContentEntry], mods: &[ContentEntry]) -> Presence {
    let entries = match asset.kind {
        ContentKind::ResourcePack => packs,
        ContentKind::Mod => mods,
    };
    if let Some(entry) = entries
        .iter()
        .find(|entry| entry.filename.eq_ignore_ascii_case(&asset.name))
    {
        let managed = entry.managed;
        let changed = entry
            .source
            .as_ref()
            .is_some_and(|source| !source.archive_sha256.eq_ignore_ascii_case(&asset.sha256));
        return if changed {
            Presence::Outdated { managed }
        } else {
            Presence::Installed { managed }
        };
    }
    if asset.kind == ContentKind::Mod {
        let identity = mod_identity_from_filename(&asset.name);
        if let Some(entry) = entries
            .iter()
            .find(|entry| mod_identity_from_filename(&entry.filename) == identity)
        {
            return Presence::OtherVersion(entry.filename.clone());
        }
    }
    Presence::Absent
}

/// An installed pack that belongs to the same pick-one group.
fn installed_alternative(info: &AssetInfo, name: &str, packs: &[ContentEntry]) -> Option<String> {
    if !info.group.pick_one() {
        return None;
    }
    packs
        .iter()
        .filter(|entry| !entry.filename.eq_ignore_ascii_case(name))
        .map(|entry| modernity::describe(&entry.filename))
        .find(|other| other.group == info.group)
        .map(|other| other.title)
}

/// A readable name for an installed pack; other packs keep their filename.
pub(super) fn installed_title(entry: &ContentEntry) -> String {
    if entry.filename.starts_with("Modernity-") {
        modernity::describe(&entry.filename).title
    } else {
        entry.filename.clone()
    }
}

fn group_label(group: AssetGroup) -> (&'static str, &'static str) {
    match group {
        AssetGroup::Main => ("Main pack", "Keep it below the other packs in Minecraft."),
        AssetGroup::ConnectedTextures => (
            "Connected textures",
            "A mod that joins block textures. Pick one version.",
        ),
        AssetGroup::UiStyle => ("Interface style", "Pick one."),
        AssetGroup::BeeStyle => ("Bee style", "Pick one."),
        AssetGroup::Textures => ("Texture extras", "Pick any."),
        AssetGroup::Other => ("Other files", "See the release notes."),
    }
}

/// The selection control: round where only one choice is allowed.
fn choice_mark(theme: &ActiveTheme, round: bool, checked: bool) -> Div {
    let mark = div()
        .size(px(18.0))
        .flex_shrink_0()
        .border_1()
        .border_color(if checked {
            readable_color(theme.primary(), theme.card(), 3.0)
        } else {
            theme.control_border(theme.card())
        })
        .flex()
        .items_center()
        .justify_center();
    if round {
        mark.rounded_full().when(checked, |mark| {
            mark.child(div().size(px(8.0)).rounded_full().bg(readable_color(
                theme.primary(),
                theme.card(),
                3.0,
            )))
        })
    } else {
        mark.rounded(px(4.0)).when(checked, |mark| {
            mark.bg(theme.primary())
                .text_color(theme.primary_foreground())
                .child(icon("check", 12.0))
        })
    }
}

fn muted(theme: &ActiveTheme) -> Div {
    div()
        .text_size(px(13.0))
        .text_color(theme.muted_foreground())
}

struct Row<'a> {
    asset: &'a ReleaseAsset,
    info: AssetInfo,
    presence: Presence,
    checked: bool,
    /// First of several versions of the same mod.
    newest: bool,
    note: Option<(String, bool)>,
    icon: Option<Arc<Image>>,
}

impl LauncherRoot {
    pub(super) fn load_modernity(&mut self, id: String, cx: &mut Context<Self>) {
        if self.closing.is_some() {
            return;
        }
        let version = self.pack_version(&id);
        let state = &mut self.content_ui.state(&id).modernity;
        if state.loading {
            return;
        }
        if state.version != version {
            state.catalog = None;
            state.picked.clear();
            state.version = version.clone();
        }
        state.loading = true;
        state.error = None;
        state.notice = None;
        let rt = self.data.rt.clone();
        cx.spawn(async move |view, cx| {
            let result = rt
                .spawn(async move { modernity::catalog(&version).await })
                .await;
            let _ = view.update(cx, |v, cx| {
                let current = v.pack_version(&id);
                let content = v.content_ui.state(&id);
                content.modernity.loading = false;
                // A result for a version the instance has since left is dropped;
                // the next render requests the right one.
                if content.modernity.version == current {
                    match result {
                        Ok(Ok(catalog)) => {
                            content.show_catalog(catalog);
                            v.load_release_icons(&id, cx);
                        }
                        Ok(Err(e)) => content.modernity.error = Some(format!("{e:#}")),
                        Err(e) => content.modernity.error = Some(e.to_string()),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pack_version(&self, id: &str) -> String {
        self.data
            .selected_instance(Some(id))
            .map(|i| i.settings.pack_version.clone())
            .unwrap_or_default()
    }

    pub(super) fn open_modernity(&mut self, id: String, cx: &mut Context<Self>) {
        if self.closing.is_some() {
            return;
        }
        let content = self.content_ui.state(&id);
        content.remove = None;
        content.error = None;
        self.dialog = Some(Dialog::Modernity(id));
        cx.notify();
    }

    /// A window over the launcher: the side panel is too small for a dozen files.
    pub(super) fn modernity_dialog(&mut self, id: &str, cx: &mut Context<Self>) -> Div {
        let content = self.modernity_view(id, cx);
        let theme = &self.theme;
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .px(px(32.0))
            .py(px(24.0))
            .bg(gpui::rgba(0x000000b3))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| v.close_dialog(cx)),
            )
            .on_key_down(cx.listener(|v, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    v.close_dialog(cx);
                }
            }))
            .child(
                div()
                    .debug_selector(|| "modernity-dialog".into())
                    .w_full()
                    .max_w(px(920.0))
                    .h_full()
                    .max_h(px(860.0))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(theme.radius() * (10.0 / 6.0))
                    .bg(theme.popover())
                    .text_color(theme.foreground())
                    .border_1()
                    .border_color(theme.border())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content),
            )
    }

    /// Title, build and window controls; the same in every state.
    fn modernity_header(&self, id: &str, series: Option<&str>, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.content_ui.states[id].modernity;
        let build = state.catalog.as_ref().map(|catalog| {
            modernity::build_date(&catalog.tag).unwrap_or_else(|| catalog.tag.clone())
        });
        let subtitle = match (build, series) {
            (Some(build), Some(series)) => format!("Weekly build, {build}, for GTNH {series}"),
            _ => "Texture pack for GTNH".into(),
        };
        let page = state.catalog.as_ref().map_or_else(
            || format!("{}/releases", modernity::PROJECT_URL),
            |catalog| catalog.page.clone(),
        );
        let logo = state.catalog.as_ref().and_then(|catalog| {
            let is_main = |name: &str| modernity::describe(name).group == AssetGroup::Main;
            let main = catalog.assets.iter().find(|asset| is_main(&asset.name))?;
            self.content_ui.icons.get(&main.sha256.to_lowercase())
        });
        let refresh = id.to_owned();
        div()
            .flex_shrink_0()
            .px_8()
            .py_6()
            .border_b_1()
            .border_color(tint(theme.border(), 0.72))
            .flex()
            .items_center()
            .gap_2()
            .child(pack_icon(theme, logo, 48.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Modernity"),
                    )
                    .child(muted(theme).child(subtitle)),
            )
            .child(
                icon_btn(theme, "external-link", ButtonVariant::Outline)
                    .aria_label("Open release notes")
                    .flex_shrink_0()
                    .on_click(move |_: &gpui::ClickEvent, _, cx| cx.open_url(&page)),
            )
            .children(series.map(|_| {
                if state.loading {
                    btn(theme, "", ButtonVariant::Outline)
                        .aria_label("Checking for a new build")
                        .w(px(32.0))
                        .px_0()
                        .flex_shrink_0()
                        .child(spinner("modernity-refreshing", "refresh-cw", 16.0))
                } else {
                    icon_btn(theme, "refresh-cw", ButtonVariant::Outline)
                        .aria_label("Check for a new build")
                        .debug_selector(|| "modernity-refresh".into())
                        .flex_shrink_0()
                        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                            v.load_modernity(refresh.clone(), cx)
                        }))
                }
            }))
            .child(
                icon_btn(theme, "x", ButtonVariant::Outline)
                    .aria_label("Close")
                    .debug_selector(|| "modernity-close".into())
                    .flex_shrink_0()
                    .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| v.close_dialog(cx))),
            )
    }

    fn modernity_view(&mut self, id: &str, cx: &mut Context<Self>) -> Div {
        let version = self.pack_version(id);
        let supported = modernity::pack_series(&version);
        let content = self.content_ui.state(id);
        if supported.is_ok()
            && content.loaded
            && !content.busy
            && !content.modernity.loading
            && content.modernity.version != version
        {
            self.load_modernity(id.into(), cx);
        }
        let blocked = if self.data.is_running(id) {
            Some("Stop the game to install or remove packs.")
        } else if self.busy.contains(&format!("content:{id}")) {
            Some("Updating packs...")
        } else if self.instance_is_busy(id) {
            Some("Waiting for another task on this instance.")
        } else {
            None
        };
        let theme = self.theme.clone();
        let header = self.modernity_header(id, supported.as_deref().ok(), cx);
        let icons = &self.content_ui.icons;
        let content = &self.content_ui.states[id];
        let state = &content.modernity;
        let frame = div().flex_1().min_h_0().flex().flex_col().child(header);
        if let Err(reason) = supported {
            return frame.child(message(&theme, None, &reason.to_string()));
        }
        let Some(catalog) = state.catalog.as_ref().filter(|_| state.version == version) else {
            return frame.child(match &state.error {
                Some(error) => {
                    let retry = id.to_owned();
                    message(&theme, Some("Couldn't load the Modernity release"), error).child(
                        btn(&theme, "Try again", ButtonVariant::Outline)
                            .debug_selector(|| "modernity-retry".into())
                            .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                                v.load_modernity(retry.clone(), cx)
                            })),
                    )
                }
                None => muted(&theme)
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(spinner("modernity-loading", "loader-circle", 16.0))
                    .child("Loading this week's release..."),
            });
        };

        let busy = blocked.is_some() || content.busy;
        let gtnl = content
            .mods
            .iter()
            .any(|entry| entry.filename.to_lowercase().starts_with(GTNL_PREFIX));
        let series = modernity::pack_series(&version).unwrap_or_default();
        let mut groups = div().flex().flex_col().gap(px(36.0));
        for group in AssetGroup::ALL {
            let rows: Vec<_> = catalog
                .assets
                .iter()
                .map(|asset| (asset, modernity::describe(&asset.name)))
                .filter(|(_, info)| info.group == group)
                .collect();
            if rows.is_empty() {
                continue;
            }
            let (label, hint) = group_label(group);
            // A lone file in a pick-one group is a plain yes or no.
            let round = group.pick_one() && rows.len() > 1;
            let mut list = card(&theme).flex().flex_col().overflow_hidden();
            for (index, (asset, info)) in rows.into_iter().enumerate() {
                let presence = presence(asset, &content.entries, &content.mods);
                let row = Row {
                    note: note(&presence, asset, &info, content, &series, gtnl),
                    newest: round && index == 0,
                    checked: state.picked.contains(&asset.name),
                    icon: icons.get(&asset.sha256.to_lowercase()),
                    presence,
                    info,
                    asset,
                };
                let confirm = content.remove.as_ref() == Some(&asset.name);
                let mut line = div().flex().flex_col().when(index > 0, |line| {
                    line.border_t_1().border_color(tint(theme.border(), 0.7))
                });
                line = line.child(modernity_row(
                    &theme,
                    id,
                    &row,
                    round,
                    busy,
                    state.install.as_ref(),
                    cx,
                ));
                if confirm {
                    line = line.child(remove_confirm(&theme, id, &asset.name, busy, cx));
                }
                list = list.child(line);
            }
            groups = groups.child(
                div()
                    .flex()
                    .items_start()
                    .gap_8()
                    .child(
                        div()
                            .w(px(176.0))
                            .flex_shrink_0()
                            .pt_3()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .child(muted(&theme).child(hint)),
                    )
                    .child(list.flex_1().min_w_0()),
            );
        }
        if !catalog.unsupported.is_empty() {
            groups = groups.child(muted(&theme).child(format!(
                "Only on GitHub: {}. The launcher can't verify or install these.",
                catalog.unsupported.join(", ")
            )));
        }

        let bar = modernity_bar(&theme, id, content, blocked, cx);
        frame
            .child(
                div()
                    .id("modernity-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_8()
                    .py_8()
                    .child(groups),
            )
            .child(bar)
    }

    fn toggle_modernity(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let content = self.content_ui.state(id);
        // A new choice answers the last failure; keep the summary visible.
        content.error = None;
        let state = &mut content.modernity;
        let was_picked = state.picked.iter().any(|picked| picked == name);
        let group = modernity::describe(name).group;
        state.picked.retain(|picked| {
            picked != name && !(group.pick_one() && modernity::describe(picked).group == group)
        });
        if !was_picked {
            state.picked.push(name.into());
        }
        state.notice = None;
        cx.notify();
    }

    fn install_modernity(&mut self, id: &str, cx: &mut Context<Self>) {
        let assets = self.content_ui.state(id).picked_assets();
        if !assets.is_empty() {
            self.change_content(id.into(), Change::Download(assets), cx);
        }
    }
}

impl ContentState {
    /// Show a fetched release. Choices that still exist are kept; with none, the
    /// main pack is preselected because everything else builds on it.
    fn show_catalog(&mut self, catalog: ReleaseCatalog) {
        let is_main = |name: &str| modernity::describe(name).group == AssetGroup::Main;
        let state = &mut self.modernity;
        state
            .picked
            .retain(|name| catalog.assets.iter().any(|asset| asset.name == *name));
        if state.picked.is_empty() && !self.entries.iter().any(|entry| is_main(&entry.filename)) {
            state.picked.extend(
                catalog
                    .assets
                    .iter()
                    .find(|asset| is_main(&asset.name))
                    .map(|asset| asset.name.clone()),
            );
        }
        state.catalog = Some(catalog);
    }

    /// The selection that can be installed now, main pack first.
    fn picked_assets(&self) -> Vec<ReleaseAsset> {
        let Some(catalog) = &self.modernity.catalog else {
            return Vec::new();
        };
        let mut assets: Vec<_> = catalog
            .assets
            .iter()
            .filter(|asset| {
                self.modernity.picked.contains(&asset.name)
                    && presence(asset, &self.entries, &self.mods) == Presence::Absent
            })
            .cloned()
            .collect();
        assets.sort_by_key(|asset| {
            let group = modernity::describe(&asset.name).group;
            AssetGroup::ALL.iter().position(|other| *other == group)
        });
        assets
    }
}

/// Replaces a row's description when its state needs explaining; `true` marks a problem.
fn note(
    presence: &Presence,
    asset: &ReleaseAsset,
    info: &AssetInfo,
    content: &ContentState,
    series: &str,
    gtnl: bool,
) -> Option<(String, bool)> {
    match presence {
        Presence::Installed { .. } => None,
        Presence::Outdated { managed: true } => Some((
            "An older build is installed. Remove it first.".into(),
            false,
        )),
        Presence::Outdated { managed: false } => {
            Some(("A different build is installed.".into(), false))
        }
        Presence::OtherVersion(existing) => Some((
            format!(
                "{} is installed. Remove it in Mods first.",
                modernity::describe(existing).title
            ),
            false,
        )),
        Presence::Absent => {
            if let Some(target) = info
                .built_for
                .as_ref()
                .filter(|target| !target.starts_with(series))
            {
                return Some((
                    format!("Made for GTNH {target}. This instance is on {series}."),
                    true,
                ));
            }
            if let Some(other) = installed_alternative(info, &asset.name, &content.entries) {
                return Some((
                    if info.group == AssetGroup::Main {
                        "Another build is installed. Turn on only one in Minecraft.".into()
                    } else {
                        format!("{other} is installed. Turn on only one in Minecraft.")
                    },
                    false,
                ));
            }
            (asset.name.contains("GTNLResonaticCircuit") && !gtnl).then(|| {
                (
                    "Needs the GT Not Leisure mod, which isn't installed.".into(),
                    false,
                )
            })
        }
    }
}

fn message(theme: &ActiveTheme, title: Option<&str>, text: &str) -> Div {
    div()
        .flex_1()
        .p_8()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .text_center()
        .children(title.map(|title| {
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_string())
        }))
        .child(muted(theme).max_w(px(480.0)).child(text.to_string()))
}

#[allow(clippy::too_many_arguments)]
fn modernity_row(
    theme: &ActiveTheme,
    id: &str,
    row: &Row,
    round: bool,
    busy: bool,
    install: Option<&Install>,
    cx: &mut Context<LauncherRoot>,
) -> AnyElement {
    let name = row.asset.name.clone();
    let title = row.info.title.clone();
    let selectable = row.presence == Presence::Absent;
    let installed = matches!(row.presence, Presence::Installed { .. });
    let share = install.and_then(|install| install.share(&name));
    let lead: AnyElement = match share {
        Some(share) => div()
            .relative()
            .size(px(18.0))
            .flex_shrink_0()
            .child(progress_ring(
                format!("modernity-progress:{name}"),
                share,
                tint(theme.muted_foreground(), 0.35),
                theme.primary(),
            ))
            .into_any_element(),
        None if installed => div()
            .size(px(18.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_color(readable_color(theme.primary(), theme.card(), 3.0))
            .child(icon("check", 16.0))
            .into_any_element(),
        None => choice_mark(theme, round, row.checked)
            .when(!selectable, |mark| mark.opacity(0.4))
            .into_any_element(),
    };
    let mut meta = row
        .info
        .description
        .map(str::to_owned)
        // Say so plainly instead of guessing what an unknown file does.
        .unwrap_or_else(|| name.clone());
    if row.asset.kind == ContentKind::Mod {
        let target = row.info.built_for.as_deref().unwrap_or("any version");
        let newest = if row.newest { "Newest, for" } else { "For" };
        meta = format!("{newest} GTNH {target}");
    }
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .child(title.clone()),
        )
        // A note takes the description's place, so rows keep one height.
        .child(match &row.note {
            Some((note, problem)) => div()
                .text_size(px(13.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(if *problem {
                    readable_color(theme.destructive(), theme.card(), 4.5)
                } else {
                    theme.foreground()
                })
                .child(note.clone()),
            None => muted(theme).font_weight(FontWeight::NORMAL).child(meta),
        });
    let art = match row.asset.kind {
        ContentKind::ResourcePack => pack_icon(theme, row.icon.clone(), 44.0),
        // The only mod here, and its JAR has no image.
        ContentKind::Mod => initials_icon("CTM", 44.0),
    };
    // Size or removal: one fixed column, so rows stay aligned in every state.
    let trail = div().w(px(72.0)).flex_shrink_0().flex().justify_end();
    let removable = row.asset.kind == ContentKind::ResourcePack
        && matches!(
            row.presence,
            Presence::Installed { managed: true } | Presence::Outdated { managed: true }
        );
    let trail = if removable {
        trail.child(remove_button(theme, id, &name, &title, busy, cx))
    } else if installed {
        trail.child(muted(theme).child("Installed"))
    } else {
        trail.child(
            muted(theme)
                .font_weight(FontWeight::NORMAL)
                .child(format_bytes(row.asset.size)),
        )
    };
    let selector = name.clone();
    if !selectable {
        return div()
            .id(format!("modernity-row:{name}"))
            .debug_selector(move || format!("modernity-row:{selector}"))
            .w_full()
            .min_h(px(ROW_HEIGHT))
            .px_5()
            .py_3()
            .flex()
            .items_center()
            .gap_4()
            .child(lead)
            .child(art)
            .child(text)
            .child(trail)
            .into_any_element();
    }
    let enabled = !busy;
    let target = id.to_owned();
    btn(theme, "", ButtonVariant::Row)
        .id(format!("modernity-row:{name}"))
        .debug_selector(move || format!("modernity-row:{selector}"))
        .role(if round {
            accesskit::Role::RadioButton
        } else {
            accesskit::Role::CheckBox
        })
        .aria_label(title)
        .aria_toggled(if row.checked {
            accesskit::Toggled::True
        } else {
            accesskit::Toggled::False
        })
        .w_full()
        .h_auto()
        .min_h(px(ROW_HEIGHT))
        .px_5()
        .py_3()
        .rounded(px(0.0))
        .justify_start()
        .gap_4()
        .when(row.checked, |line| line.bg(tint(theme.primary(), 0.10)))
        .tab_stop(enabled)
        .when(!enabled && share.is_none(), |line| line.opacity(0.6))
        .child(lead)
        .child(art)
        .child(text)
        .child(trail)
        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
            if enabled {
                v.toggle_modernity(&target, &name, cx);
            }
        }))
        .into_any_element()
}

/// Asks for removal; the confirmation opens under the same row.
pub(super) fn remove_button(
    theme: &ActiveTheme,
    id: &str,
    name: &str,
    title: &str,
    busy: bool,
    cx: &mut Context<LauncherRoot>,
) -> impl IntoElement {
    let target = id.to_owned();
    let file = name.to_owned();
    let selector = name.to_owned();
    icon_btn(theme, "trash-2", ButtonVariant::Outline)
        .id(format!("resource-pack-remove:{name}"))
        .debug_selector(move || format!("resource-pack-remove:{selector}"))
        .aria_label(format!("Remove {title}"))
        .flex_shrink_0()
        .tab_stop(!busy)
        .when(busy, |b| b.opacity(0.5))
        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
            if !busy {
                v.content_ui.state(&target).remove = Some(file.clone());
                cx.notify();
            }
        }))
}

pub(super) fn remove_confirm(
    theme: &ActiveTheme,
    id: &str,
    name: &str,
    busy: bool,
    cx: &mut Context<LauncherRoot>,
) -> Div {
    let target = id.to_owned();
    let cancel = id.to_owned();
    let file = name.to_owned();
    div()
        .px_5()
        .pb_4()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .text_size(px(13.0))
                .child("Remove this pack? If it's on in Minecraft, turn it off there first."),
        )
        .child(
            btn(theme, "Cancel", ButtonVariant::Outline).on_click(cx.listener(
                move |v, _: &gpui::ClickEvent, _, cx| {
                    v.content_ui.state(&cancel).remove = None;
                    cx.notify();
                },
            )),
        )
        .child(
            btn(theme, "Remove", ButtonVariant::Danger)
                .debug_selector(|| "resource-pack-confirm-remove".into())
                .tab_stop(!busy)
                .when(busy, |b| b.opacity(0.5))
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    v.change_content(target.clone(), Change::Remove(file.clone()), cx)
                })),
        )
}

/// Selection summary, progress, errors and the install action. Fixed below the
/// list, so none of them can scroll out of view.
fn modernity_bar(
    theme: &ActiveTheme,
    id: &str,
    content: &ContentState,
    blocked: Option<&'static str>,
    cx: &mut Context<LauncherRoot>,
) -> Div {
    let state = &content.modernity;
    let assets = content.picked_assets();
    let size: u64 = assets.iter().map(|asset| asset.size).sum();
    let installing = state.install.is_some();
    let busy = content.busy || blocked.is_some();
    let error = content.error.as_ref().or(state.error.as_ref());
    let (status, danger) = if let Some(install) = &state.install {
        (install.summary(), false)
    } else if let Some(error) = error {
        (error.clone(), true)
    } else if let Some(reason) = blocked {
        (reason.into(), false)
    } else if !assets.is_empty() {
        (
            format!("{} selected, {}", files(assets.len()), format_bytes(size)),
            false,
        )
    } else {
        let idle = || "Nothing selected".to_string();
        (state.notice.clone().unwrap_or_else(idle), false)
    };
    let mut bar = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_3()
        .px_8()
        .py_5()
        // The height with buttons, so the list doesn't move when they go.
        .min_h(px(73.0))
        .border_t_1()
        .border_color(tint(theme.border(), 0.72))
        .when(installing, |bar| {
            bar.child(spinner("modernity-installing", "loader-circle", 16.0))
        })
        .child(
            div()
                .id("modernity-status")
                .flex_1()
                .min_w_0()
                .max_h(px(72.0))
                .overflow_y_scroll()
                .text_size(px(13.0))
                .text_color(if danger {
                    readable_color(theme.destructive(), theme.background(), 4.5)
                } else {
                    theme.muted_foreground()
                })
                .child(status),
        );
    if installing {
        return bar;
    }
    if !assets.is_empty() {
        let clear = id.to_owned();
        bar = bar.child(
            btn(theme, "Clear", ButtonVariant::Outline)
                .debug_selector(|| "modernity-clear".into())
                .flex_shrink_0()
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    v.content_ui.state(&clear).modernity.picked.clear();
                    cx.notify();
                })),
        );
    }
    let enabled = !busy && !assets.is_empty();
    let label = match assets.len() {
        0 => "Install".to_string(),
        count => format!("Install {}", files(count)),
    };
    let install = id.to_owned();
    bar.child(
        btn(theme, &label, ButtonVariant::Primary)
            .id("modernity-install")
            .debug_selector(|| "modernity-install".into())
            .flex_shrink_0()
            .tab_stop(enabled)
            .when(!enabled, |b| b.opacity(0.5))
            .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                if enabled {
                    v.install_modernity(&install, cx);
                }
            })),
    )
}

pub(super) fn files(count: usize) -> String {
    format!("{count} file{}", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{content::AddOnTab, instance_settings::DetailTab, test_support::Fixture};
    use gpui::{Entity, TestAppContext, VisualTestContext, WindowHandle};
    use industrialis_backend::content::SourceRecord;

    const TAG: &str = "weekly-29x-2026-12-21";
    const MAIN: &str = "Modernity-29x-3ec37b4.zip";
    const DARK: &str = "Modernity-GTNH-Dark-UI.zip";
    const LIGHT: &str = "Modernity-GTNH-UI.zip";
    const ORES: &str = "Modernity-GTNHAddon-OutlinedOres.zip";
    const NEW: &str = "Modernity-GTNHAddon-ShinyCables.zip";
    const CTM: &str = "MyCTMLib-1.5.2-292.jar";

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            kind: if name.ends_with(".jar") {
                ContentKind::Mod
            } else {
                ContentKind::ResourcePack
            },
            // Refused before any request, so no test reaches the network.
            url: "https://example.invalid".into(),
            sha256: "a".repeat(64),
            size: 1,
            release: TAG.into(),
            series: "2.9".into(),
        }
    }
    fn catalog() -> ReleaseCatalog {
        ReleaseCatalog {
            tag: TAG.into(),
            page: modernity::PROJECT_URL.into(),
            assets: [DARK, LIGHT, ORES, NEW, MAIN, CTM].map(asset).into(),
            unsupported: vec!["notes.txt".into()],
        }
    }
    fn installed(name: &str, sha256: Option<&str>) -> ContentEntry {
        ContentEntry {
            filename: name.into(),
            size_bytes: 1,
            managed: true,
            source: sha256.map(|sha256| SourceRecord {
                project: modernity::PROJECT_URL.into(),
                release: TAG.into(),
                url: String::new(),
                archive_sha256: sha256.into(),
                pack_series: Some("2.9".into()),
                provider: Some("modernity".into()),
                project_id: None,
                version_id: None,
            }),
        }
    }
    fn open(
        fixture: &Fixture,
        cx: &mut TestAppContext,
        width: f32,
        entries: Vec<ContentEntry>,
    ) -> (WindowHandle<LauncherRoot>, Entity<LauncherRoot>) {
        fixture.open_sized(cx, gpui::size(px(width), px(1400.)), |v| {
            v.selected_id = Some("pack".into());
            v.instance_ui.detail_tab = DetailTab::Mods;
            v.data.instances[0].settings.pack_version = "2.9.3".into();
            v.content_ui.tab = AddOnTab::ResourcePacks;
            let state = v.content_ui.state("pack");
            state.loaded = true;
            state.entries = entries;
            state.modernity.version = "2.9.3".into();
            state.show_catalog(catalog());
            v.dialog = Some(Dialog::Modernity("pack".into()));
        })
    }
    fn picked(cx: &TestAppContext, root: &Entity<LauncherRoot>) -> Vec<String> {
        root.read_with(cx, |v, _| {
            v.content_ui.states["pack"]
                .picked_assets()
                .into_iter()
                .map(|asset| asset.name)
                .collect()
        })
    }

    #[gpui::test]
    async fn picking_enforces_one_style_and_installs_the_set_main_pack_first(
        cx: &mut TestAppContext,
    ) {
        let fixture = Fixture::new(&["pack"]);
        let (window, root) = open(&fixture, cx, 1600., Vec::new());
        // Everything builds on the main pack, so it alone starts selected.
        assert_eq!(picked(cx, &root), [MAIN]);
        Fixture::click(cx, window, "modernity-row:Modernity-GTNH-Dark-UI.zip");
        Fixture::click(cx, window, "modernity-row:Modernity-GTNH-UI.zip");
        Fixture::click(
            cx,
            window,
            "modernity-row:Modernity-GTNHAddon-OutlinedOres.zip",
        );
        Fixture::click(
            cx,
            window,
            "modernity-row:Modernity-GTNHAddon-ShinyCables.zip",
        );
        assert_eq!(picked(cx, &root), [MAIN, LIGHT, ORES, NEW]);
        // The same row clears the choice again.
        Fixture::click(cx, window, "modernity-row:Modernity-GTNH-UI.zip");
        assert_eq!(picked(cx, &root), [MAIN, ORES, NEW]);

        Fixture::click(cx, window, "modernity-install");
        fixture
            .until(cx, &root, |v| !v.content_ui.states["pack"].busy)
            .await;
        root.read_with(cx, |v, _| {
            let state = &v.content_ui.states["pack"];
            let error = state.error.as_ref().unwrap();
            assert!(error.contains("Unexpected release asset URL"), "{error}");
            assert!(state.modernity.install.is_none());
        });
        // A failed install keeps the selection for another attempt.
        assert_eq!(picked(cx, &root), [MAIN, ORES, NEW]);
        assert!(!fixture
            .paths
            .instance_dir("pack")
            .unwrap()
            .join("persistent-minecraft/resourcepacks")
            .exists());
        fixture.cleanup();
    }

    #[gpui::test]
    async fn installed_files_cannot_be_picked_and_fit_the_narrowest_window(
        cx: &mut TestAppContext,
    ) {
        let fixture = Fixture::new(&["pack"]);
        let same = "a".repeat(64);
        let (window, root) = open(
            &fixture,
            cx,
            800.,
            vec![
                installed("Modernity-29x-older.zip", Some("b")),
                installed(DARK, Some("b")),
                installed(ORES, Some(&same)),
            ],
        );
        // Another main build is present, so nothing is preselected.
        assert!(picked(cx, &root).is_empty());
        Fixture::click(cx, window, "modernity-row:Modernity-GTNH-Dark-UI.zip");
        Fixture::click(
            cx,
            window,
            "modernity-row:Modernity-GTNHAddon-OutlinedOres.zip",
        );
        assert!(picked(cx, &root).is_empty());
        Fixture::click(cx, window, "modernity-row:MyCTMLib-1.5.2-292.jar");
        assert_eq!(picked(cx, &root), [CTM]);
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            for selector in [
                "modernity-install",
                "modernity-close",
                "resource-pack-remove:Modernity-GTNHAddon-OutlinedOres.zip",
            ] {
                let bounds = visual.debug_bounds(selector).unwrap();
                assert!(bounds.right() <= px(800.), "{selector}: {bounds:?}");
            }
        }
        // Busy instances keep the selection and ignore every control.
        root.update(cx, |v, cx| {
            v.busy.insert("update:pack".into());
            cx.notify();
        });
        Fixture::click(cx, window, "modernity-row:MyCTMLib-1.5.2-292.jar");
        Fixture::click(cx, window, "modernity-install");
        assert_eq!(picked(cx, &root), [CTM]);
        assert!(root.read_with(cx, |v, _| !v.content_ui.states["pack"].busy));
        fixture.cleanup();
    }

    #[gpui::test]
    async fn the_picker_opens_from_resource_packs_and_closing_keeps_the_choice(
        cx: &mut TestAppContext,
    ) {
        let fixture = Fixture::new(&["pack"]);
        let (window, root) = open(&fixture, cx, 1600., vec![installed(ORES, None)]);
        let shown = |cx: &TestAppContext| root.read_with(cx, |v, _| v.dialog.is_some());
        Fixture::click(cx, window, "modernity-row:Modernity-GTNH-UI.zip");
        Fixture::click(
            cx,
            window,
            "resource-pack-remove:Modernity-GTNHAddon-OutlinedOres.zip",
        );
        Fixture::click(cx, window, "modernity-close");
        assert!(!shown(cx));
        // The open question must not reappear in the installed list.
        assert!(root.read_with(cx, |v, _| v.content_ui.states["pack"].remove.is_none()));
        Fixture::click(cx, window, "resource-packs-modernity");
        assert!(shown(cx));
        assert_eq!(picked(cx, &root), [MAIN, LIGHT]);
        cx.simulate_keystrokes(window.into(), "escape");
        assert!(!shown(cx));
        fixture.cleanup();
    }

    #[test]
    fn presence_separates_older_builds_from_other_versions() {
        let same = "a".repeat(64);
        let check = |name, packs: &[ContentEntry], mods: &[ContentEntry]| {
            presence(&asset(name), packs, mods)
        };
        assert_eq!(check(DARK, &[], &[]), Presence::Absent);
        assert_eq!(
            check(DARK, &[installed(DARK, Some(&same))], &[]),
            Presence::Installed { managed: true }
        );
        // Without a receipt the origin is unknown, so no claim is made.
        assert_eq!(
            check(DARK, &[installed(DARK, None)], &[]),
            Presence::Installed { managed: true }
        );
        assert_eq!(
            check(DARK, &[installed(DARK, Some("b"))], &[]),
            Presence::Outdated { managed: true }
        );
        let old = "MyCTMLib-1.4.2.jar";
        assert_eq!(
            check(CTM, &[], &[installed(old, None)]),
            Presence::OtherVersion(old.into())
        );
    }

    #[test]
    fn notes_flag_a_mod_built_for_another_gtnh_series() {
        let content = ContentState::default();
        let check = |name: &str, series: &str| {
            let asset = asset(name);
            let info = modernity::describe(name);
            note(&Presence::Absent, &asset, &info, &content, series, false)
        };
        assert_eq!(
            check(CTM, "2.8"),
            Some(("Made for GTNH 2.9.2. This instance is on 2.8.".into(), true))
        );
        assert_eq!(check(CTM, "2.9"), None);
        assert_eq!(check(MAIN, "2.8"), None);
    }

    #[test]
    fn progress_reports_files_and_overall_share() {
        let mut first = asset(MAIN);
        first.size = 60;
        let mut second = asset(DARK);
        second.size = 40;
        let mut install = Install::new(&[first, second]);
        install.advance(Progress {
            index: 1,
            received: 20,
        });
        assert_eq!(install.share(MAIN), Some(1.0));
        assert_eq!(install.share(DARK), Some(0.5));
        assert_eq!(install.share(ORES), None);
        assert_eq!(
            install.summary(),
            "Downloading Modernity Dark UI (2 of 2), 80%"
        );
        install.advance(Progress {
            index: 1,
            received: 40,
        });
        assert_eq!(install.summary(), "Checking and saving files...");
    }
}
