//! Library instance tiles and status indicators.
use super::{
    instance_actions::MaintenanceKind,
    workspace::{display_name, imported_frozen, pack_version, MenuTarget},
    LauncherRoot,
};
use crate::state::format_bytes;
use crate::ui::{btn, icon, mix, progress_ring, spinner, tint, ButtonVariant};
use gpui::{
    div, img, prelude::*, px, Animation, AnimationExt, Context, Div, FontWeight, MouseButton,
    MouseDownEvent,
};
use industrialis_backend::instances::InstanceInfo;
use industrialis_core::{
    background_processes::{Operation, Process, Status},
    pack_version::PackUpdateStatus,
};
use std::path::PathBuf;

pub(super) const TILE_WIDTH: f32 = 176.0;
pub(super) const TILE_HEIGHT: f32 = 72.0;
const TILE_ICON: f32 = 40.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum LibraryView {
    #[default]
    Grid,
    Spotlight,
    Posters,
    Details,
}

impl LibraryView {
    pub const ALL: [Self; 4] = [Self::Grid, Self::Spotlight, Self::Posters, Self::Details];
    pub fn key(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Spotlight => "spotlight",
            Self::Posters => "posters",
            Self::Details => "details",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Grid => "Cover grid",
            Self::Spotlight => "Spotlight",
            Self::Posters => "Posters",
            Self::Details => "Details list",
        }
    }
    pub fn parse(key: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|view| Some(view.key()) == key)
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
pub(super) enum TileLayout {
    Compact,
    Cover(f32),
    Poster(f32),
    Feature(f32),
    Row,
    Details,
}
impl TileLayout {
    pub fn height(self) -> f32 {
        match self {
            Self::Cover(h) | Self::Poster(h) | Self::Feature(h) => h,
            Self::Compact | Self::Row | Self::Details => TILE_HEIGHT,
        }
    }
}

pub(super) fn is_context_menu_key(keystroke: &gpui::Keystroke) -> bool {
    (keystroke.key == "f10" && keystroke.modifiers.shift) || keystroke.key == "menu"
}

impl LauncherRoot {
    pub(super) fn instance_avatar(&self, info: &InstanceInfo, size: f32) -> Div {
        let t = &self.theme;
        div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(px((size * 0.2).round()))
            .overflow_hidden()
            .bg(mix(t.primary(), t.secondary(), 0.1))
            .border_1()
            .border_color(mix(t.primary(), t.border(), 0.22))
            .flex()
            .items_center()
            .justify_center()
            .font_family(t.mono_font())
            .text_size(px((size * 0.4).round()))
            .font_weight(FontWeight::BOLD)
            .text_color(t.primary())
            .child(if let Some(path) = &info.icon_path {
                img(PathBuf::from(path))
                    .size(px(size))
                    .object_fit(gpui::ObjectFit::Cover)
                    .into_any_element()
            } else {
                div()
                    .child(
                        display_name(info)
                            .chars()
                            .next()
                            .unwrap_or('?')
                            .to_uppercase()
                            .to_string(),
                    )
                    .into_any_element()
            })
    }

    pub(super) fn instance_card(
        &self,
        info: &InstanceInfo,
        slot_hint: Option<&str>,
        layout: TileLayout,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let t = &self.theme;
        let selected = self.selected_id.as_deref() == Some(&info.id);
        let id = info.id.clone();
        let menu_id = id.clone();
        let right_id = id.clone();
        let running = self.data.running.get(&id).is_some_and(|(_, alive)| *alive);
        let starting = self.data.launching.contains(&id);
        let active = self
            .processes_ui
            .history
            .sorted()
            .into_iter()
            .find(|(_, p)| {
                p.id == id && p.status == Status::Running && p.operation != Operation::Copy
            });
        let update = self.pack_status(pack_version(info));
        let update_available =
            !imported_frozen(info) && update.status == PackUpdateStatus::UpdateAvailable;
        let idle_caption = !starting && active.is_none();
        let caption = if starting {
            "Launching…".to_owned()
        } else if let Some((_, process)) = active {
            format!(
                "{} · {}",
                process.operation.label(),
                process.progress_text()
            )
        } else {
            format!("{} · {}", pack_version(info), format_bytes(info.size_bytes))
        };
        let update_label = update_available.then(|| {
            update.latest_version.as_deref().map_or_else(
                || "Pack update available".to_owned(),
                |version| format!("Pack update available: {version}"),
            )
        });
        let drag_owner = cx.entity().downgrade();
        let dragged = super::library_groups::DraggedInstance {
            id: info.id.clone(),
            name: display_name(info),
            theme: t.clone(),
        };
        let keyboard_id = info.id.clone();
        let selector = format!("instance-tile:{}", info.id);
        let hover_bg = mix(t.accent(), t.card(), 0.55);
        let hover_border = t.control_border(t.card());
        let mut tile = div()
            .id(selector.clone())
            .role(gpui::accesskit::Role::ListBoxOption)
            .aria_label(display_name(info))
            .aria_selected(selected)
            .focusable()
            .tab_stop(true)
            .focus_visible(|style| style.border_2().border_color(t.primary()))
            .on_key_down(cx.listener(move |v, event: &gpui::KeyDownEvent, _, cx| {
                if is_context_menu_key(&event.keystroke) {
                    if let Some(bounds) = v.workspace_ui.drag.tile_bounds(&menu_id) {
                        v.workspace_ui.menu =
                            Some((MenuTarget::Instance(menu_id.clone()), bounds.center()));
                        cx.notify();
                        cx.stop_propagation();
                    }
                } else if matches!(event.keystroke.key.as_str(), "enter" | "space")
                    && !event.keystroke.modifiers.modified()
                {
                    v.select_instance(keyboard_id.clone(), cx);
                    if event.keystroke.key == "enter" && !v.instance_is_busy(&keyboard_id) {
                        v.play(keyboard_id.clone(), cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .debug_selector(move || selector.clone().into())
            .when(
                !self.instance_is_busy(&info.id)
                    && !self.groups_ui.busy
                    && self.library_search.text.trim().is_empty(),
                |tile| {
                    tile.on_drag(dragged, move |drag, _, window, cx| {
                        if let Some(root) = drag_owner.upgrade() {
                            root.update(cx, |v, cx| v.begin_library_drag(drag, window, cx));
                        }
                        cx.new(|_| drag.clone())
                    })
                },
            )
            .relative()
            .group("instance-tile")
            .child(self.workspace_ui.drag.measure_tile(info.id.clone()))
            .w_full()
            .h(px(layout.height()))
            .overflow_hidden()
            .flex_shrink_0()
            .rounded(px(8.0))
            .border_1()
            .border_color(if selected { t.primary() } else { t.border() })
            .bg(t.card())
            .flex()
            .items_center()
            .cursor_pointer()
            .when(selected, |el| el.bg(mix(t.primary(), t.card(), 0.12)))
            .when(!selected, |el| {
                el.hover(move |s| s.bg(hover_bg).border_color(hover_border))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    v.workspace_ui.menu =
                        Some((MenuTarget::Instance(right_id.clone()), e.position));
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |v, e: &gpui::ClickEvent, _, cx| {
                v.select_instance(id.clone(), cx);
                if e.click_count() == 2 && !v.instance_is_busy(&id) {
                    v.play(id.clone(), cx);
                }
            }));
        let mut copy = div().flex_1().min_w_0().flex().flex_col().gap_1();
        let favorite = self.workspace_ui.favorites.contains(&info.id);
        let poster = matches!(layout, TileLayout::Poster(_) | TileLayout::Feature(_));
        let details = matches!(layout, TileLayout::Details);
        let compact = matches!(layout, TileLayout::Compact);
        let show_time = info.settings.show_game_time;
        let time = industrialis_core::instance_settings::format_play_time(
            info.settings.total_play_seconds as i64,
        );
        let foreground = if poster {
            gpui::rgb(0xffffff)
        } else {
            t.card_foreground()
        };
        let secondary = if poster {
            gpui::rgb(0xe9e8ed)
        } else {
            t.muted_foreground()
        };
        let caption = if idle_caption && show_time && !compact {
            format!("{}  ·  {time}", pack_version(info))
        } else {
            caption
        };
        let title_size = match layout {
            TileLayout::Feature(_) => 26.,
            TileLayout::Poster(_) => 16.,
            TileLayout::Cover(_) => 16.,
            _ => 14.,
        };
        copy = copy.child(
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap_1()
                .when(favorite, |row| {
                    row.child(
                        div()
                            .text_color(if poster {
                                gpui::rgb(0xffcf65)
                            } else {
                                t.primary()
                            })
                            .child(icon("star-filled", 14.)),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(title_size))
                        .font_weight(FontWeight::BOLD)
                        .text_color(foreground)
                        .when(poster, |el| el.line_clamp(2))
                        .when(!poster, |el| el.text_ellipsis())
                        .child(display_name(info)),
                ),
        );
        if !details || !idle_caption {
            copy = copy.child(
                div()
                    .text_size(px(12.))
                    .font_family(t.mono_font())
                    .text_ellipsis()
                    .text_color(if idle_caption || poster {
                        secondary
                    } else {
                        t.primary()
                    })
                    .child(caption),
            );
        }
        let mut meta = div()
            .flex()
            .items_center()
            .gap_2()
            .when(compact, |row| {
                row.child(self.tile_icon(info, active, update_label.clone(), running, cx))
            })
            .child(copy);
        if details {
            let field = |label: &'static str, value: String| {
                div()
                    .w(px(90.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_size(px(11.)).text_color(secondary).child(label))
                    .child(div().text_size(px(13.)).text_ellipsis().child(value))
            };
            meta = meta
                .child(field("Version", pack_version(info).to_owned()))
                .when(show_time, |row| row.child(field("Played", time)))
                .child(field("Storage", format_bytes(info.size_bytes)));
        }
        if running {
            meta = meta.child(
                div()
                    .text_size(px(11.))
                    .text_color(if poster { foreground } else { t.primary() })
                    .child("Running"),
            );
        }
        if !compact {
            let target = info.id.clone();
            let disabled = starting || (!running && self.instance_is_busy(&target));
            let launch = btn(
                t,
                "",
                if running {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                },
            )
            .id(format!("library-launch:{target}"))
            .aria_label(format!(
                "{} {}",
                if running { "Stop" } else { "Launch" },
                display_name(info)
            ))
            .size(px(34.))
            .px_0()
            .flex_shrink_0()
            .child(icon(if running { "square" } else { "play" }, 15.))
            .tab_stop(!disabled)
            .when(disabled, |b| b.opacity(0.5).cursor_default())
            .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                if !disabled {
                    if running {
                        v.kill(target.clone(), cx);
                    } else {
                        v.play(target.clone(), cx);
                    }
                }
            }));
            if matches!(layout, TileLayout::Poster(_)) {
                meta = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(meta.w_full())
                    .child(launch.w_full());
            } else {
                meta = meta.child(launch);
            }
        }
        let hint = slot_hint.filter(|_| idle_caption).map(|hint| {
            let chip = format!("launch-slot:{}", info.id);
            div()
                .debug_selector(move || chip.clone().into())
                .flex_shrink_0()
                .rounded(px(4.))
                .px_2()
                .py_1()
                .font_family(t.mono_font())
                .text_size(px(11.))
                .bg(if compact {
                    t.secondary()
                } else {
                    gpui::rgba(0x0c101acc)
                })
                .text_color(if compact {
                    t.muted_foreground()
                } else {
                    gpui::rgb(0xffffff)
                })
                .child(hint.to_owned())
        });
        if compact {
            return tile
                .px_3()
                .child(meta.flex_1().min_w_0().gap_3().children(hint))
                .into_any_element();
        }
        let row = matches!(layout, TileLayout::Row | TileLayout::Details);
        let mut art = div()
            .relative()
            .overflow_hidden()
            .bg(gpui::rgb(0x1b2132))
            .child(
                self.header_image(&info.id)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .when(poster, |el| {
                el.child(div().absolute().inset_0().bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(gpui::rgba(0x05091300), 0.2),
                    gpui::linear_color_stop(gpui::rgba(0x070914f5), 1.),
                )))
            })
            .child(div().absolute().top_2().left_2().children(hint));
        if let Some(badge) = self.tile_badge(info, active, update_label, cx) {
            art = art.child(div().absolute().top(px(22.)).right(px(22.)).child(badge));
        }
        let meta = meta.px_3();
        tile = if row {
            tile.child(art.w(px(104.)).h_full().flex_shrink_0())
                .child(meta.flex_1().min_w_0())
        } else if poster {
            tile.child(
                art.size_full()
                    .child(meta.absolute().bottom_4().left_0().right_0()),
            )
        } else {
            tile.flex_col()
                .child(art.w_full().flex_1().min_h_0())
                .child(meta.w_full().h(px(65.)).flex_shrink_0())
        };
        tile.into_any_element()
    }

    fn tile_icon(
        &self,
        info: &InstanceInfo,
        active: Option<(&str, &Process)>,
        update_label: Option<String>,
        running: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = &self.theme;
        let mut avatar = div()
            .relative()
            .size(px(TILE_ICON))
            .flex_shrink_0()
            .child(self.instance_avatar(info, TILE_ICON));
        let status_badge = self.tile_badge(info, active, update_label, cx);
        if let Some(badge) = status_badge {
            avatar = avatar.child(badge);
        }
        if running {
            avatar = avatar.child(
                // Presence dot on the icon's corner, ringed in the card colour.
                div()
                    .absolute()
                    .right(px(-3.0))
                    .bottom(px(-3.0))
                    .size(px(14.0))
                    .rounded_full()
                    .bg(t.card())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(8.0)).rounded_full().bg(gpui::rgb(0x37d67a))),
            );
        }
        avatar
    }

    fn tile_badge(
        &self,
        info: &InstanceInfo,
        active: Option<(&str, &Process)>,
        update_label: Option<String>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let t = &self.theme;
        if let Some((key, p)) = active {
            let process_key = key.to_owned();
            let selector = format!("instance-progress:{}", info.id);
            let ring_key = format!("instance-progress-ring:{}", info.id);
            let spinner_key = format!("instance-progress-spinner:{}", info.id);
            let glyph = match p.operation {
                Operation::Update | Operation::Install => "download",
                Operation::Reinstall => "refresh-cw",
                Operation::Delete => "trash-2",
                Operation::Copy => "copy",
                Operation::Import => "archive",
            };
            let label = format!(
                "{} {:.0}% — open process",
                p.operation.label(),
                p.pct * 100.0
            );
            Some(
                btn(t, "", ButtonVariant::Ghost)
                    .id(selector.clone())
                    .aria_label(label)
                    .debug_selector(move || selector.clone().into())
                    .absolute()
                    .right(px(-12.0))
                    .top(px(-12.0))
                    .size(px(28.0))
                    .px_0()
                    .gap(px(0.0))
                    .rounded_full()
                    .bg(mix(t.primary(), t.card(), 0.16))
                    .border_color(gpui::rgba(0x00000000))
                    .text_color(t.primary())
                    .child(
                        div()
                            .absolute()
                            .top(px(-4.0))
                            .left(px(-4.0))
                            .size(px(36.0))
                            .rounded_full()
                            .bg(t.primary())
                            .with_animation(
                                format!("instance-progress-halo:{}", info.id),
                                Animation::new(std::time::Duration::from_millis(1600)).repeat(),
                                |halo, phase| {
                                    let pulse = ((phase * std::f32::consts::TAU).sin() + 1.0) / 2.0;
                                    halo.opacity(0.06 + 0.12 * pulse)
                                },
                            ),
                    )
                    .child(spinner(spinner_key, glyph, 15.0))
                    .child(div().absolute().inset_0().child(progress_ring(
                        ring_key,
                        p.pct as f32,
                        tint(t.primary(), 0.28),
                        t.primary(),
                    )))
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        v.select_process(process_key.clone(), cx);
                    }))
                    .into_any_element(),
            )
        } else if let Some(label) = update_label {
            let update_id = info.id.clone();
            let update_selector = format!("instance-update:{}", info.id);
            Some(
                btn(t, "", ButtonVariant::Primary)
                    .id(update_selector.clone())
                    .aria_label(label)
                    .debug_selector(move || update_selector.clone().into())
                    .absolute()
                    .right(px(-10.0))
                    .top(px(-10.0))
                    .size(px(24.0))
                    .px_0()
                    .rounded_full()
                    .bg(t.primary())
                    .border_2()
                    .border_color(t.card())
                    .text_color(t.primary_foreground())
                    .child(icon("download", 12.0))
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        v.open_maintenance(update_id.clone(), MaintenanceKind::Update, cx);
                    }))
                    .into_any_element(),
            )
        } else {
            None
        }
    }
}
