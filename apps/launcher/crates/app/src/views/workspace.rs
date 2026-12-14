//! InstanceWorkspace, library tiles, header, Info panel and bottom action bar.
mod background;
use super::{
    instance_actions::MaintenanceKind,
    instance_tile::{is_context_menu_key, LibraryView, TILE_WIDTH},
    DetailTab, LauncherRoot,
};
use crate::state::format_bytes;
use crate::ui::{
    btn, button_base, card, icon, icon_btn, mix, progress_bar, spinner, tint, ButtonVariant,
};
use gpui::{
    div, img, prelude::*, px, rgb, rgba, Context, Div, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
};
use industrialis_backend::{instances::InstanceInfo, paths::LauncherPaths};
use industrialis_core::{
    background_processes::{Operation, Status},
    instance_settings::format_play_time,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
};

#[derive(Clone)]
pub(super) enum MenuTarget {
    Library,
    Instance(String),
    Group(String),
    Background(String),
    File(
        String,
        industrialis_backend::minecraft_files::MinecraftEntry,
    ),
}

struct GripDrag {
    start: Pixels,
    height: f32,
    moved: bool,
}

pub(super) struct WorkspaceUi {
    pub(super) drag: super::library_drag::LibraryDrag,
    pub(super) library_view: LibraryView,
    fraction: f32,
    resizing: bool,
    backgrounds: HashMap<String, String>,
    custom_images: HashMap<String, String>,
    importing: bool,
    background_error: Option<String>,
    sheet_heights: HashMap<String, f32>,
    grip_start: Option<GripDrag>,
    pub(super) favorites: HashSet<String>,
    pub(super) collapsed: HashSet<String>,
    pub(super) order: HashMap<String, Vec<String>>,
    pub(super) ungrouped: String,
    pub(super) menu: Option<(MenuTarget, Point<Pixels>)>,
    path: PathBuf,
    write_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
    write_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
impl WorkspaceUi {
    pub fn load(paths: &LauncherPaths) -> Self {
        let path = paths.base().join("launcher-workspace.json");
        let saved: Value = std::fs::read(&path)
            .or_else(|_| std::fs::read(paths.base().join("gpui-workspace.json")))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let groups: Value = std::fs::read(paths.groups_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut order = HashMap::new();
        let mut collapsed = HashSet::new();
        if let Some(entries) = groups["groups"].as_object() {
            for (name, entry) in entries {
                order.insert(
                    name.clone(),
                    serde_json::from_value(entry["instances"].clone()).unwrap_or_default(),
                );
                if entry["hidden"] == true {
                    collapsed.insert(name.clone());
                }
            }
        }
        order.insert(
            String::new(),
            serde_json::from_value(groups["ungrouped"]["instances"].clone()).unwrap_or_default(),
        );
        if groups["ungrouped"]["hidden"] == true {
            collapsed.insert(String::new());
        }

        Self {
            drag: Default::default(),
            library_view: LibraryView::parse(saved["libraryView"].as_str()),
            fraction: saved["fraction"]
                .as_f64()
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                .unwrap_or(0.46) as f32,
            resizing: false,
            backgrounds: serde_json::from_value(saved["backgrounds"].clone()).unwrap_or_default(),
            custom_images: serde_json::from_value(saved["customImages"].clone())
                .unwrap_or_default(),
            importing: false,
            background_error: None,
            sheet_heights: serde_json::from_value(saved["sheetHeights"].clone())
                .unwrap_or_default(),
            grip_start: None,
            favorites: serde_json::from_value(saved["favorites"].clone()).unwrap_or_default(),
            collapsed,
            order,
            menu: None,
            ungrouped: groups["ungrouped"]["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Ungrouped")
                .into(),
            path,
            write_lock: Default::default(),
            write_generation: Default::default(),
        }
    }
}

pub(super) fn display_name(info: &InstanceInfo) -> String {
    if info.settings.name.is_empty() {
        format!("GTNH {}", pack_version(info))
    } else {
        info.settings.name.clone()
    }
}
pub(super) fn imported_frozen(info: &InstanceInfo) -> bool {
    info.settings.imported
        && (info.settings.pack_version.is_empty() || !info.settings.imported_gtnh)
}
pub(super) fn pack_version(info: &InstanceInfo) -> &str {
    if info.settings.pack_version.is_empty() {
        if info.settings.imported {
            "Imported"
        } else {
            &info.id
        }
    } else {
        &info.settings.pack_version
    }
}
fn library_width(width: f32, fraction: f32) -> f32 {
    let available = (width - 12.0).max(580.0);
    (available * fraction).clamp(260.0, (available * 0.68).min(available - 320.0).max(260.0))
}

async fn write_snapshot(
    path: PathBuf,
    value: Value,
    lock: std::sync::Arc<tokio::sync::Mutex<()>>,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    request: u64,
) -> anyhow::Result<()> {
    let _guard = lock.lock().await;
    if generation.load(std::sync::atomic::Ordering::SeqCst) != request {
        return Ok(());
    }
    industrialis_backend::fs_utils::write_json(&path, &value).await
}

impl LauncherRoot {
    fn open_library_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.closing.is_some() || self.dialog.is_some() {
            return;
        }
        self.workspace_ui.menu = Some((MenuTarget::Library, position));
        self.add_menu = None;
        cx.notify();
    }
    fn request_instance_action(&mut self, id: String, action: u8, cx: &mut Context<Self>) {
        self.workspace_ui.menu = None;
        // Imported instances without an assigned GTNH version stay frozen:
        // no update checks, updates, or reinstalls.
        if matches!(action, 0 | 4 | 12)
            && self
                .data
                .selected_instance(Some(&id))
                .is_some_and(imported_frozen)
        {
            return;
        }
        if let Some(draft) = self
            .files_ui
            .dirty_key(&id)
            .filter(|_| matches!(action, 0 | 2 | 3 | 4))
        {
            let target = id.clone();
            self.save_file_then(
                draft,
                move |v, cx| v.request_instance_action(target, action, cx),
                cx,
            );
            return;
        }
        if action == 1 {
            self.open_instance_directory(id, cx);
        } else if action == 12 {
            self.manual_pack_check(id, cx);
        } else if action == 10 {
            self.open_icon_dialog(id, cx);
        } else if action == 7 {
            self.open_group_dialog(super::library_groups::GroupDialogKind::Assign(id), cx);
        } else if action == 5 {
            self.select_instance(id, cx);
            self.instance_ui.detail_tab = DetailTab::Settings;
        } else if action == 6 {
            if self.data.is_running(&id) {
                self.kill(id, cx);
            } else {
                self.play(id, cx);
            }
        } else if !self.instance_is_busy(&id) {
            self.after_instance_settings_saved(
                id.clone(),
                move |v, cx| {
                    if !v.instance_is_busy(&id) {
                        match action {
                            0 => v.open_maintenance(id, MaintenanceKind::Update, cx),
                            2 => v.open_copy(id, cx),
                            4 => v.open_maintenance(id, MaintenanceKind::Reinstall, cx),
                            _ => v.open_delete(id, cx),
                        }
                    }
                },
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn workspace_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Deferred> {
        let (target, position) = self.workspace_ui.menu.as_ref()?;
        if self.tab != super::Tab::Instances && !matches!(target, MenuTarget::File(..)) {
            return None;
        }
        if let MenuTarget::Background(id) = target {
            return Some(self.background_menu(id, *position, window, cx));
        }
        if matches!(target, MenuTarget::Library) {
            let disabled = self.groups_ui.busy || self.closing.is_some();
            let item = btn(&self.theme, "", ButtonVariant::MenuItem)
                .id("library-new-group")
                .debug_selector(|| "library-new-group".into())
                .aria_label("New group")
                .role(gpui::accesskit::Role::MenuItem)
                .tab_stop(!disabled)
                .w_full()
                .justify_start()
                .text_xs()
                .px_2()
                .gap_2()
                .when(disabled, |button| button.opacity(0.5).cursor_default())
                .child(icon("folder", 14.0))
                .child("New group")
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    if !disabled {
                        v.open_group_dialog(super::library_groups::GroupDialogKind::Create, cx);
                    }
                }));
            let import_disabled = self.closing.is_some();
            let import = btn(&self.theme, "", ButtonVariant::MenuItem)
                .id("library-import-prism")
                .debug_selector(|| "library-import-prism".into())
                .aria_label("Import from Prism…")
                .role(gpui::accesskit::Role::MenuItem)
                .tab_stop(!import_disabled)
                .w_full()
                .justify_start()
                .text_xs()
                .px_2()
                .gap_2()
                .when(import_disabled, |button| {
                    button.opacity(0.5).cursor_default()
                })
                .child(icon("archive", 14.0))
                .child("Import from Prism…")
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    if !import_disabled {
                        v.open_prism_import(None, false, cx);
                    }
                }));
            return Some(self.library_menu_overlay(
                div().child(item).child(import),
                *position,
                92.,
                window,
                cx,
            ));
        }
        if let MenuTarget::Group(group) = target {
            return Some(self.library_menu_overlay(
                self.group_menu_items(group, cx),
                *position,
                80.,
                window,
                cx,
            ));
        }
        if let MenuTarget::File(id, entry) = target {
            return Some(self.library_menu_overlay(
                self.file_menu_items(id, entry, cx),
                *position,
                144.,
                window,
                cx,
            ));
        }
        let MenuTarget::Instance(id) = target else {
            return None;
        };
        let t = &self.theme;
        let busy = self.instance_is_busy(id);
        let frozen = self
            .data
            .selected_instance(Some(id))
            .is_some_and(imported_frozen);
        let menu = div().children(
            [
                ("folder-open", "Open folder", 1),
                ("sliders-horizontal", "Settings", 5),
                ("play", "Launch / Stop", 6),
                ("copy", "Copy instance…", 2),
                ("arrow-up-circle", "Update pack…", 0),
                ("refresh-cw", "Check for pack updates", 12),
                ("refresh-cw", "Clean reinstall…", 4),
                ("trash-2", "Delete instance", 3),
                ("image", "Change icon...", 10),
                ("folder-open", "Change group...", 7),
            ]
            .into_iter()
            .map(|(glyph, label, action)| {
                let id = id.clone();
                let disabled = (busy && !matches!(action, 1 | 5 | 6 | 7 | 12))
                    || (action == 7 && self.groups_ui.busy)
                    || (action == 12 && self.catalog_ui.loading)
                    || (frozen && matches!(action, 0 | 4 | 12));
                btn(t, "", ButtonVariant::MenuItem)
                    .id(format!("instance-menu-action:{action}"))
                    .aria_label(label)
                    .debug_selector(move || format!("instance-menu-action:{action}").into())
                    .tab_stop(!disabled)
                    .w_full()
                    .justify_start()
                    .text_xs()
                    .px_2()
                    .gap_2()
                    .child(icon(glyph, 14.0))
                    .child(label)
                    .when(disabled, |el| el.opacity(0.5).cursor_default())
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        if !disabled {
                            v.request_instance_action(id.clone(), action, cx);
                        }
                    }))
            }),
        );
        Some(self.library_menu_overlay(menu, *position, 328., window, cx))
    }
    fn library_menu_overlay(
        &self,
        body: Div,
        position: Point<Pixels>,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Deferred {
        let menu = div()
            .id("library-context-menu")
            .role(gpui::accesskit::Role::Menu)
            .absolute()
            .left(px(f32::from(position.x)
                .min(f32::from(window.viewport_size().width) - 212.)
                .max(0.)))
            .top(px(f32::from(position.y)
                .min(f32::from(window.viewport_size().height) - height)
                .max(52.)))
            .w(px(208.))
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(self.theme.border())
            .bg(self.theme.popover())
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|v, event: &MouseDownEvent, _, cx| {
                if event.button == MouseButton::Left {
                    v.workspace_ui.menu = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(body);
        gpui::deferred(div().absolute().inset_0().child(menu)).with_priority(20)
    }
    fn save_workspace(&self, cx: &mut Context<Self>) {
        let path = self.workspace_ui.path.clone();
        let value = json!({
            "fraction": self.workspace_ui.fraction,
            "libraryView": self.workspace_ui.library_view.key(),
            "favorites": self.workspace_ui.favorites,
            "sheetHeights": self.workspace_ui.sheet_heights,
            "backgrounds": self.workspace_ui.backgrounds,
            "customImages": self.workspace_ui.custom_images,
        });
        let rt = self.data.rt.clone();
        let lock = self.workspace_ui.write_lock.clone();
        let generation = self.workspace_ui.write_generation.clone();
        let request = generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let Ok(lease) = industrialis_backend::lifecycle::admit(&self.data.paths) else {
            return;
        };
        cx.spawn(async move |view, cx| {
            let result = rt
                .spawn(async move {
                    let _lease = lease;
                    write_snapshot(path, value, lock, generation, request).await
                })
                .await;
            if !matches!(result, Ok(Ok(()))) {
                let _ = view.update(cx, |v, cx| {
                    v.data.status = "Could not save workspace layout".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Card order shared by the library grid and the nine launch slots.
    /// Named groups sort alphabetically, the ungrouped section comes last, and
    /// each group keeps its saved card order. Transient copy/install cards are
    /// not part of the library and do not take a slot.
    pub(super) fn library_order(&self) -> Vec<(String, Vec<&InstanceInfo>)> {
        let creating: HashSet<_> = self
            .processes_ui
            .history
            .sorted()
            .into_iter()
            .filter(|(_, p)| {
                p.status == Status::Running
                    && matches!(
                        p.operation,
                        Operation::Copy | Operation::Install | Operation::Import
                    )
            })
            .map(|(_, p)| p.id.as_str())
            .collect();
        let mut groups: BTreeMap<String, Vec<&InstanceInfo>> = BTreeMap::new();
        for info in &self.data.instances {
            if !creating.contains(info.id.as_str()) {
                groups.entry(info.group.clone()).or_default().push(info);
            }
        }
        for group in self.workspace_ui.order.keys().filter(|g| !g.is_empty()) {
            groups.entry(group.clone()).or_default();
        }
        groups.entry(String::new()).or_default();
        let ungrouped = groups.remove("");
        let mut ordered: Vec<_> = groups.into_iter().collect();
        ordered.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        if let Some(items) = ungrouped {
            ordered.push((String::new(), items));
        }
        for (group, items) in &mut ordered {
            if let Some(order) = self.workspace_ui.order.get(group) {
                items.sort_by_key(|info| {
                    order
                        .iter()
                        .position(|id| id == &info.id)
                        .unwrap_or(usize::MAX)
                });
            }
        }
        ordered
    }

    pub(super) fn launch_slot_ids(&self) -> Vec<String> {
        self.library_order()
            .into_iter()
            .flat_map(|(_, items)| items.into_iter().map(|info| info.id.clone()))
            .collect()
    }

    fn library_switcher(&self, cx: &mut Context<Self>) -> Div {
        crate::ui::segmented_control(&self.theme).children(LibraryView::ALL.into_iter().map(
            |view| {
                let selected = view == self.workspace_ui.library_view;
                crate::ui::segment(&self.theme, view.label(), selected)
                    .debug_selector(move || format!("library-view:{}", view.key()).into())
                    .aria_selected(selected)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.workspace_ui.library_view != view {
                            v.workspace_ui.library_view = view;
                            v.save_workspace(cx);
                            cx.notify();
                        }
                    }))
            },
        ))
    }

    pub(super) fn instances_view(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let drag_focus = self
            .workspace_ui
            .drag
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let width = f32::from(window.viewport_size().width) - super::shell::SIDEBAR_WIDTH;
        let library = library_width(width, self.workspace_ui.fraction);
        let selected = self
            .selected_id
            .clone()
            .filter(|id| self.data.selected_instance(Some(id)).is_some());
        let full_size = selected.is_none().then(|| {
            // Reserve room for the toolbar, search, first group heading and footer.
            let bands = if t.preset_id == "evangelion" { 56. } else { 0. };
            (
                width,
                (f32::from(window.viewport_size().height) - 200. - bands).max(0.),
            )
        });
        let search = self.field("library-search", "Search instances, groups or versions", cx);
        let query = self.library_search.text.trim().to_lowercase();
        let creating: Vec<_> = self
            .processes_ui
            .history
            .sorted()
            .into_iter()
            .filter(|(_, p)| {
                p.status == Status::Running
                    && matches!(
                        p.operation,
                        Operation::Copy | Operation::Install | Operation::Import
                    )
            })
            .collect();
        let mut ordered = self.library_order();
        // Search is a view only. Slot numbers always refer to the full saved order.
        let slot_hints = self.launch_slot_hints();
        if !query.is_empty() {
            for (group, items) in &mut ordered {
                let label = if group.is_empty() {
                    &self.workspace_ui.ungrouped
                } else {
                    &*group
                };
                if !label.to_lowercase().contains(&query) {
                    items.retain(|info| {
                        display_name(info).to_lowercase().contains(&query)
                            || pack_version(info).to_lowercase().contains(&query)
                    });
                }
            }
            ordered.retain(|(_, items)| !items.is_empty());
        }
        let count = ordered.iter().map(|(_, items)| items.len()).sum::<usize>();
        let search_row = div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w_0().child(search))
            .when(!self.library_search.text.is_empty(), |row| {
                row.child(
                    icon_btn(&t, "x", ButtonVariant::Ghost)
                        .aria_label("Clear search")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.library_search = crate::input::FieldState::empty();
                            cx.notify();
                        })),
                )
            });
        let header = div()
            .flex_shrink_0()
            .flex()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_2()
            .when(full_size.is_none(), |el| el.flex_col())
            .when(full_size.is_some(), |el| el.items_center())
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .child(icon("boxes", 18.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child("Library"),
                    )
                    .child(
                        div()
                            .text_color(t.muted_foreground())
                            .child(count.to_string()),
                    ),
            )
            .when(full_size.is_some(), |row| row.child(div().flex_1()))
            .child(search_row.when(full_size.is_some(), |el| {
                el.w(px((width - 475.).clamp(160., 360.)))
            }))
            .when(full_size.is_some(), |row| {
                row.child(self.library_switcher(cx))
            });
        let mut list = div().flex().flex_col().gap_3().px_3().pt_1().pb_6();
        if count == 0 && !query.is_empty() && !self.data.instances.is_empty() {
            list = list.child(
                div()
                    .px_1()
                    .py_3()
                    .text_color(t.muted_foreground())
                    .child("No matching instances"),
            );
        }
        if let Some(error) = &self.catalog_ui.error {
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(tint(t.destructive(), 0.4))
                    .bg(tint(t.destructive(), 0.08))
                    .text_size(px(12.0))
                    .text_color(t.destructive())
                    .child(format!("Could not check pack updates: {error}")),
            );
        }
        if !creating.is_empty() {
            list = list.child(
                div()
                    .px_1()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(t.primary())
                    .child(spinner("library-creating-spinner", "loader-circle", 14.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.foreground())
                            .child(
                                if creating.iter().all(|(_, p)| p.operation == Operation::Copy) {
                                    "Copies in progress"
                                } else {
                                    "Instances in progress"
                                },
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.muted_foreground())
                            .child(creating.len().to_string()),
                    ),
            );
            list = list.child(div().flex().flex_wrap().gap_3().px_1().pb_2().children(
                creating.iter().map(|(key, p)| {
                    let key = (*key).to_string();
                    div()
                        .w(px(TILE_WIDTH))
                        .h(px(148.))
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .px(px(14.0))
                        .py(px(14.0))
                        .rounded(px(10.0))
                        .bg(tint(t.primary(), 0.07))
                        .border_1()
                        .border_color(tint(t.primary(), 0.3))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .size(px(56.0))
                                .rounded(px(14.0))
                                .bg(t.secondary())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(t.primary())
                                .child(icon("copy", 22.0)),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .w_full()
                                        .text_center()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_ellipsis()
                                        .child(p.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.muted_foreground())
                                        .text_ellipsis()
                                        .child(p.progress_text()),
                                ),
                        )
                        .child(progress_bar(&t, p.pct).h(px(4.0)))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                                v.select_process(key.clone(), cx)
                            }),
                        )
                }),
            ));
        }
        for (group, items) in ordered {
            let collapsed = self.workspace_ui.collapsed.contains(&group);
            let label = if group.is_empty() {
                self.workspace_ui.ungrouped.clone()
            } else {
                group.clone()
            };
            let mut section = div().flex().flex_col().gap_2().child(self.group_header(
                group.clone(),
                label,
                items.len(),
                collapsed,
                cx,
            ));
            if !collapsed {
                section = section.child(self.library_group_grid(
                    &group,
                    items,
                    &slot_hints,
                    full_size,
                    cx,
                ));
            } else if self
                .workspace_ui
                .drag
                .target
                .as_ref()
                .is_some_and(|target| target.group == group)
            {
                section = section.child(self.library_group_grid(
                    &group,
                    Vec::new(),
                    &slot_hints,
                    full_size,
                    cx,
                ));
            }
            list = list.child(section);
        }
        if self.data.instances.is_empty() && creating.is_empty() {
            list = list.child(
                card(&t)
                    .mt_2()
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.foreground())
                                    .child("No instances installed"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(t.muted_foreground())
                                    .child(
                                        "Install a GT New Horizons release or import an existing Prism pack to begin.",
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                btn(&t, "Install GTNH pack", ButtonVariant::Primary)
                                    .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                        v.open_new_instance(cx);
                                    })),
                            )
                            .child(
                                btn(&t, "Import from Prism…", ButtonVariant::Outline)
                                    .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                        v.open_prism_import(None, false, cx);
                                    })),
                            ),
                    ),
            );
        }
        let detail = selected.map(|id| self.detail_view(&id, width - library - 12., window, cx));
        let details_open = detail.is_some();
        if !details_open {
            self.workspace_ui.resizing = false;
        }
        div()
            .debug_selector(|| "instance-workspace".into())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, window, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    v.move_grip(e.position.y, window, cx);
                } else {
                    v.workspace_ui.grip_start = None;
                }
                if v.workspace_ui.resizing && e.pressed_button == Some(MouseButton::Left) {
                    v.workspace_ui.fraction = library_width(
                        width,
                        (f32::from(e.position.x) - super::shell::SIDEBAR_WIDTH - 6.0)
                            / (width - 12.0),
                    ) / (width - 12.0);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _: &MouseUpEvent, _, cx| {
                    if v.workspace_ui.resizing {
                        v.workspace_ui.resizing = false;
                        v.save_workspace(cx);
                    }
                }),
            )
            .child(
                div()
                    .id("instance-library")
                    .debug_selector(|| "instance-library".into())
                    .aria_label("Instance library")
                    .role(gpui::accesskit::Role::Group)
                    .track_focus(&drag_focus)
                    .tab_stop(true)
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|v, event: &MouseDownEvent, window, cx| {
                            if let Some(focus) = &v.workspace_ui.drag.focus {
                                window.focus(focus, cx);
                            }
                            v.open_library_menu(event.position, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_key_down(
                        cx.listener(move |v, event: &gpui::KeyDownEvent, window, cx| {
                            if drag_focus.is_focused(window)
                                && is_context_menu_key(&event.keystroke)
                            {
                                v.open_library_menu(gpui::point(px(16.), px(52.)), cx);
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .on_drag_move(cx.listener(
                        |v,
                         event: &gpui::DragMoveEvent<super::library_groups::DraggedInstance>,
                         _,
                         cx| v.leave_library_drag(event, cx),
                    ))
                    .when(details_open, |el| el.w(px(library)).flex_shrink_0())
                    .when(!details_open, |el| el.flex_1().min_w_0())
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(
                        div()
                            .id("library-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(list),
                    ),
            )
            .when(details_open, |el| {
                el.child(
                    div()
                        .debug_selector(|| "instance-divider".into())
                        .w(px(12.0))
                        .h_full()
                        .flex_shrink_0()
                        .cursor_col_resize()
                        .flex()
                        .items_center()
                        .justify_center()
                        .relative()
                        .child(
                            div()
                                .absolute()
                                .left(px(6.0))
                                .top_0()
                                .bottom_0()
                                .w(px(1.0))
                                .bg(tint(t.border(), 0.68)),
                        )
                        .hover(|s| s.bg(tint(t.primary(), 0.1)))
                        .child(
                            div()
                                .w(px(4.0))
                                .h(px(36.0))
                                .rounded_full()
                                .bg(tint(t.border(), 0.58)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|v, _: &MouseDownEvent, _, cx| {
                                v.workspace_ui.resizing = true;
                                cx.notify();
                            }),
                        ),
                )
            })
            .children(detail)
    }

    fn sheet_key(&self) -> &'static str {
        match self.instance_ui.detail_tab {
            DetailTab::Info => "info",
            DetailTab::Settings => "settings",
            DetailTab::Files => "files",
            DetailTab::Mods => "addons",
            DetailTab::Console => "logs",
            DetailTab::Backups => "backups",
        }
    }

    fn sheet_height(&self, window: &Window) -> f32 {
        let available = f32::from(window.viewport_size().height) - 82.;
        let default = if self.instance_ui.detail_tab == DetailTab::Info {
            (available * 0.43).clamp(146., 330.)
        } else {
            54.
        };
        let height = self
            .workspace_ui
            .sheet_heights
            .get(self.sheet_key())
            .copied()
            .unwrap_or(default);
        height.clamp(54., (available - 258.).max(54.))
    }

    fn move_grip(&mut self, y: Pixels, window: &Window, cx: &mut Context<Self>) {
        let Some(ref mut drag) = self.workspace_ui.grip_start else {
            return;
        };
        let delta = f32::from(y - drag.start);
        if !drag.moved && delta.abs() < 4. {
            return;
        }
        drag.moved = true;
        let height = (drag.height + delta).clamp(
            54.,
            (f32::from(window.viewport_size().height) - 340.).max(54.),
        );
        self.workspace_ui
            .sheet_heights
            .insert(self.sheet_key().into(), height);
        cx.notify();
    }

    fn finish_grip(&mut self, y: Pixels, window: &Window, cx: &mut Context<Self>) {
        self.move_grip(y, window, cx);
        if let Some(drag) = self.workspace_ui.grip_start.take() {
            if !drag.moved {
                self.toggle_sheet(window, cx);
            } else {
                self.save_workspace(cx);
            }
        }
    }

    fn toggle_sheet(&mut self, window: &Window, cx: &mut Context<Self>) {
        let height = if self.sheet_height(window) < 150. {
            ((f32::from(window.viewport_size().height) - 82.) * 0.43).clamp(150., 330.)
        } else {
            54.
        };
        self.workspace_ui
            .sheet_heights
            .insert(self.sheet_key().into(), height);
        self.save_workspace(cx);
        cx.notify();
    }

    fn daybreak_header(
        &self,
        info: &InstanceInfo,
        height: f32,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = &self.theme;
        let expanded = height < 150.;
        let close_id = info.id.clone();
        let favorite_id = info.id.clone();
        let favorite = self.workspace_ui.favorites.contains(&info.id);
        let running = self
            .data
            .running
            .get(&info.id)
            .is_some_and(|(_, alive)| *alive);
        let status = if running {
            "Running"
        } else if self.data.launching.contains(&info.id) {
            "Launching"
        } else if self.instance_is_busy(&info.id) {
            "Busy"
        } else if !info.installed {
            "Not installed"
        } else {
            "Ready"
        };
        let controls = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(rgba(0x070914b0))
                    .rounded_full()
                    .px_3()
                    .py_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().size(px(7.)).rounded_full().bg(rgb(if running {
                        0x62dc9b
                    } else {
                        0xb6bdcb
                    })))
                    .child(status),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(expanded, |el| el.child(display_name(info))),
            )
            .child(self.background_button(info, cx))
            .child(
                icon_btn(
                    t,
                    if favorite { "star-filled" } else { "star" },
                    ButtonVariant::Ghost,
                )
                .debug_selector(|| "instance-favorite".into())
                .aria_label(if favorite {
                    "Remove from favorites"
                } else {
                    "Add to favorites"
                })
                .size(px(32.))
                .bg(rgba(0x070914aa))
                .text_color(rgb(if favorite { 0xffca61 } else { 0xffffff }))
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    if !v.workspace_ui.favorites.remove(&favorite_id) {
                        v.workspace_ui.favorites.insert(favorite_id.clone());
                    }
                    v.save_workspace(cx);
                    cx.notify();
                })),
            )
            .child(
                icon_btn(t, "x", ButtonVariant::Ghost)
                    .debug_selector(|| "instance-details-close".into())
                    .aria_label("Close instance details")
                    .size(px(32.))
                    .bg(rgba(0x070914aa))
                    .text_color(rgb(0xffffff))
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        if v.selected_id.as_ref() == Some(&close_id) {
                            v.selected_id = None;
                            v.workspace_ui.grip_start = None;
                        }
                        cx.notify();
                    })),
            );
        let version = if imported_frozen(info) {
            pack_version(info).to_owned()
        } else {
            format!("GT New Horizons {}", pack_version(info))
        };
        let mut caption = if info.group.is_empty() {
            self.workspace_ui.ungrouped.clone()
        } else {
            info.group.clone()
        };
        if info.settings.show_game_time && info.settings.total_play_seconds > 0 {
            caption = format!(
                "{} played  \u{b7}  {caption}",
                format_play_time(info.settings.total_play_seconds as i64)
            );
        }
        div()
            .relative()
            .flex_shrink_0()
            .h(px(height))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(height + 24.))
                    .overflow_hidden()
                    .bg(rgb(0x192436))
                    .child(
                        self.header_image(&info.id)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(gpui::ObjectFit::Cover),
                    )
                    .child(div().absolute().inset_0().bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(rgba(0x050a1533), 0.),
                        gpui::linear_color_stop(rgba(0x050a15e6), 1.),
                    ))),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .text_color(rgb(0xffffff))
                    .px_4()
                    .pt(px(11.))
                    .pb(px(if compact { 18. } else { 28. }))
                    .child(controls)
                    .when(!expanded, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .px_2()
                                .gap_1()
                                .child(
                                    div()
                                        .text_ellipsis()
                                        .font_weight(FontWeight::BOLD)
                                        .text_size(px(13.))
                                        .text_color(rgb(0xffda93))
                                        .child(version),
                                )
                                .child(
                                    div()
                                        .text_ellipsis()
                                        .font_weight(FontWeight::BOLD)
                                        .text_size(px(if compact { 28. } else { 39. }))
                                        .child(display_name(info)),
                                )
                                .child(div().text_size(px(13.)).text_ellipsis().child(caption)),
                        )
                    }),
            )
    }

    fn instance_hotbar(
        &self,
        width: f32,
        compact: bool,
        expanded: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = &self.theme;
        let grip = button_base(t, "")
            .id("sheet-grip")
            .debug_selector(|| "sheet-grip".into())
            .aria_label(if expanded {
                "Collapse instance details"
            } else {
                "Expand instance details"
            })
            .w_full()
            .h(px(24.))
            .flex_shrink_0()
            .child(
                div()
                    .w(px(42.))
                    .h(px(5.))
                    .rounded_full()
                    .bg(t.muted_foreground()),
            )
            .cursor(gpui::CursorStyle::ResizeUpDown)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, e: &MouseDownEvent, window, _| {
                    v.workspace_ui.grip_start = Some(GripDrag {
                        start: e.position.y,
                        height: v.sheet_height(window),
                        moved: false,
                    });
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, e: &MouseUpEvent, window, cx| {
                    v.finish_grip(e.position.y, window, cx)
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, e: &MouseUpEvent, window, cx| {
                    v.finish_grip(e.position.y, window, cx)
                }),
            )
            .on_click(cx.listener(|v, e: &gpui::ClickEvent, window, cx| {
                if !matches!(e, gpui::ClickEvent::Mouse(_)) {
                    v.toggle_sheet(window, cx);
                }
            }));
        let tabs = [
            (DetailTab::Info, "Info", "hotbar-info.png"),
            (DetailTab::Settings, "Settings", "hotbar-settings.png"),
            (DetailTab::Console, "Logs", "hotbar-logs.png"),
            (DetailTab::Files, "Files", "hotbar-files.png"),
            (DetailTab::Mods, "Add-ons", "hotbar-addons.png"),
            (DetailTab::Backups, "Backups", "hotbar-backups.png"),
        ];
        let row = div()
            .id("instance-detail-tabs")
            .role(gpui::accesskit::Role::TabList)
            .flex()
            .px(px(if width < 420. { 6. } else { 16. }))
            .gap(px(if width < 460. { 3. } else { 8. }))
            .on_key_down(cx.listener(move |v, e: &gpui::KeyDownEvent, _, cx| {
                if !e.keystroke.modifiers.modified() {
                    if let Some(index) = e
                        .keystroke
                        .key
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=tabs.len()).contains(n))
                    {
                        v.instance_ui.detail_tab = tabs[index - 1].0;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }))
            .children(tabs.into_iter().map(|(tab, label, art)| {
                let active = self.instance_ui.detail_tab == tab;
                let hover = t.primary();
                button_base(t, "")
                    .id(art)
                    .debug_selector(move || art.into())
                    .role(gpui::accesskit::Role::Tab)
                    .aria_label(label)
                    .aria_selected(active)
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .px_0()
                    .gap_1()
                    .h(px(if compact { 58. } else { 76. }))
                    .text_size(px(if width < 410. { 10. } else { 12. }))
                    .text_color(t.foreground())
                    .bg(t.secondary())
                    .border_1()
                    .border_color(t.border())
                    .when(active, |b| {
                        b.border_color(t.primary())
                            .border_b(px(3.))
                            .bg(mix(t.primary(), t.card(), 0.14))
                            .text_color(t.primary())
                    })
                    .hover(move |s| s.border_color(hover))
                    .child(img(art).size(px(if compact { 24. } else { 30. })))
                    .child(label)
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        v.instance_ui.detail_tab = tab;
                        cx.notify();
                    }))
            }));
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(grip)
            .child(row)
    }

    fn detail_view(
        &mut self,
        id: &str,
        panel_width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme.clone();
        let Some(info) = self.data.selected_instance(Some(id)).cloned() else {
            return div();
        };
        let height = f32::from(window.viewport_size().height);
        let compact = height < 680. || panel_width < 460.;
        let hero_height = self.sheet_height(window);
        let expanded = hero_height < 150.;
        let header = self.daybreak_header(&info, hero_height, compact, cx);
        let hotbar = self.instance_hotbar(panel_width, compact || expanded, expanded, cx);
        let content = match self.instance_ui.detail_tab {
            DetailTab::Info => self.instance_info(&info, expanded, cx).into_any_element(),
            DetailTab::Settings => self.instance_settings_view(id, cx).into_any_element(),
            DetailTab::Console => self.console_view(id, cx).into_any_element(),
            DetailTab::Files => self.files_view(id, panel_width, cx).into_any_element(),
            DetailTab::Mods => self.add_ons_view(id, cx).into_any_element(),
            DetailTab::Backups => self
                .instance_backups_view(id, cx)
                .flex_1()
                .min_h_0()
                .into_any_element(),
        };
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(t.window_surface(mix(t.card(), t.background(), 0.22)))
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded_t(px(22.))
                    .overflow_hidden()
                    .bg(t.card())
                    .child(hotbar)
                    .child(content)
                    .child(self.detail_actions(&info, cx)),
            )
    }

    fn instance_info(
        &self,
        info: &InstanceInfo,
        expanded: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let t = &self.theme;
        let id = info.id.clone();
        let enabled = !self.instance_is_busy(&id);
        let account = super::accounts::resolve_launch_account(
            &self.data.accounts,
            self.data.default_account_id.as_deref(),
            &info.settings,
        )
        .map(|a| {
            format!(
                "{} ({}, {})",
                a.username,
                if a.account_type == "offline" {
                    "offline"
                } else {
                    "Microsoft"
                },
                if info.settings.override_account {
                    "instance override"
                } else {
                    "default"
                }
            )
        })
        .unwrap_or_else(|| "No default account (set in Accounts)".into());
        let java = if info.settings.override_java_location {
            info.settings
                .java_path
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Invalid instance override".into())
        } else {
            self.data
                .settings
                .default_java_path
                .clone()
                .unwrap_or_else(|| "Auto-detect".into())
        };
        let mut can_update = false;
        let update_label = if imported_frozen(info) {
            "Frozen import".to_string()
        } else {
            use industrialis_core::pack_version::PackUpdateStatus;
            let status = self.pack_status(pack_version(info));
            can_update = status.status == PackUpdateStatus::UpdateAvailable;
            match status.status {
                PackUpdateStatus::UpdateAvailable => status
                    .latest_version
                    .map(|ver| format!("Update available ({ver})"))
                    .unwrap_or_else(|| "Update available".into()),
                PackUpdateStatus::UpToDate => "Up to date".into(),
                _ if self.catalog_ui.loading => "Checking…".into(),
                _ => "Unavailable".into(),
            }
        };
        let show_time = info.settings.show_game_time;
        let stat = |label: &'static str, value: String| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(t.muted_foreground())
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_ellipsis()
                        .child(value),
                )
        };
        let stats = div()
            .flex()
            .gap_4()
            .flex_shrink_0()
            .when(show_time, |row| {
                row.child(stat(
                    "Time played",
                    format_play_time(info.settings.total_play_seconds as i64),
                ))
            })
            .child(stat("Disk usage", format_bytes(info.size_bytes)));
        let update_id = info.id.clone();
        let notice = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .border_1()
            .rounded_md()
            .border_color(if can_update {
                tint(t.primary(), 0.55)
            } else {
                t.border()
            })
            .bg(if can_update {
                mix(t.primary(), t.card(), 0.10)
            } else {
                t.secondary()
            })
            .px_3()
            .py_2()
            .child(icon(
                if can_update {
                    "arrow-up-circle"
                } else {
                    "info"
                },
                16.,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_ellipsis()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(update_label),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(t.muted_foreground())
                            .text_ellipsis()
                            .child(format!("Installed {}", pack_version(info))),
                    ),
            )
            .when(can_update, |row| {
                row.child(
                    btn(t, "Update", ButtonVariant::Outline)
                        .aria_label("Update pack")
                        .tab_stop(enabled)
                        .when(!enabled, |b| b.opacity(0.5).cursor_default())
                        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                            if !v.instance_is_busy(&update_id) {
                                v.request_instance_action(update_id.clone(), 0, cx);
                            }
                        })),
                )
            });
        let rows = [
            (
                "Group",
                if info.group.is_empty() {
                    self.workspace_ui.ungrouped.clone()
                } else {
                    info.group.clone()
                },
            ),
            ("Java runtime", java),
            (
                "Memory",
                if info.settings.override_memory {
                    format!(
                        "{}-{} MB",
                        info.settings.min_ram_mb, info.settings.max_ram_mb
                    )
                } else {
                    "Default (4096-6144 MB)".into()
                },
            ),
            ("Account", account),
            ("Instance ID", info.id.clone()),
        ];
        let imported = info.settings.imported;
        let frozen = imported_frozen(info);
        let gtnh_import = imported && info.settings.imported_gtnh;
        let show_reinstall = !imported || (gtnh_import && !frozen);
        let version_id = id.clone();
        let reinstall_id = id.clone();
        let version_control = div()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .py_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("GTNH version"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.muted_foreground())
                            .child(if frozen {
                                "This copy was imported from Prism and stays frozen. Set an official GTNH version to enable update checks, updates, and reinstall."
                            } else {
                                "Imported from Prism. Change the version if this copy was imported with the wrong one."
                            }),
                    ),
            )
            .child(
                btn(
                    t,
                    if frozen {
                        "Set version…"
                    } else {
                        "Change version…"
                    },
                    ButtonVariant::Outline,
                )
                .debug_selector(|| "import-set-version".into())
                .h(px(32.0))
                .px(px(12.0))
                .text_size(px(12.0))
                .tab_stop(enabled)
                .when(!enabled, |el| el.opacity(0.5).cursor_default())
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    if enabled {
                        v.open_import_version_dialog(&version_id, cx);
                    }
                })),
            );
        let reinstall = div()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .py_3()
            .when(gtnh_import, |el| {
                el.border_t_1().border_color(tint(t.border(), 0.7))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Clean reinstall"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.muted_foreground())
                            .child("Fresh pack install while keeping saves, JourneyMap, options, and launcher overlays."),
                    ),
            )
            .child(
                btn(t, "", ButtonVariant::Outline)
                    .aria_label("Reinstall")
                    .h(px(32.0))
                    .px(px(12.0))
                    .text_size(px(12.0))
                    .child(icon("refresh-cw", 13.0))
                    .child("Reinstall")
                    .tab_stop(enabled)
                    .when(!enabled, |el| el.opacity(0.5).cursor_default())
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        if enabled {
                            v.request_instance_action(reinstall_id.clone(), 4, cx);
                        }
                    })),
            );
        // Two-column spec sheet: label over value, hairline grid between cells.
        let cell = |key: &'static str, value: String, left_rule: bool| {
            let technical = matches!(
                key,
                "Pack version" | "Disk size" | "Memory" | "Play time" | "Instance ID"
            );
            div()
                .flex_1()
                .min_w_0()
                .px_4()
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .when(left_rule, |el| {
                    el.border_l_1().border_color(tint(t.border(), 0.8))
                })
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.muted_foreground())
                        .child(key.to_uppercase()),
                )
                .child(
                    div()
                        .text_ellipsis()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.foreground())
                        .when(technical, |el| el.font_family(t.mono_font()))
                        .child(value),
                )
        };
        let specs =
            card(t)
                .flex_shrink_0()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .children(rows.chunks(2).enumerate().map(|(index, pair)| {
                            let mut row = div()
                                .w_full()
                                .flex()
                                .when(index > 0, |row| {
                                    row.border_t_1().border_color(tint(t.border(), 0.8))
                                })
                                .child(cell(pair[0].0, pair[0].1.clone(), false));
                            row = match pair.get(1) {
                                Some((key, value)) => row.child(cell(key, value.clone(), true)),
                                None => row.child(
                                    div()
                                        .flex_1()
                                        .border_l_1()
                                        .border_color(tint(t.border(), 0.8)),
                                ),
                            };
                            row
                        })),
                );
        let has_maintenance = gtnh_import || show_reinstall || (imported && !gtnh_import);
        div()
            .id("instance-info")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4().py_3()
            .flex().flex_col().gap_3()
            .child(stats)
            .child(notice)
            .when(expanded, |el| el.child(specs))
            .when(has_maintenance && (expanded || imported), |el| {
                el.child(
                    card(t)
                        .flex_shrink_0()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .when(gtnh_import, |panel| panel.child(version_control))
                        .when(imported && !gtnh_import, |panel| {
                            panel.child(
                                div()
                                    .px_4()
                                    .py_3()
                                    .text_size(px(12.0))
                                    .text_color(t.muted_foreground())
                                    .child("Imported from Prism as a non-GTNH instance. Update checks, updates, and reinstall stay unavailable."),
                            )
                        })
                        .when(show_reinstall, |panel| panel.child(reinstall)),
                )
            })
    }

    pub(super) fn launch_button(
        &self,
        info: &InstanceInfo,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let t = &self.theme;
        let id = info.id.clone();
        let running = self.data.running.get(&id).is_some_and(|(_, alive)| *alive);
        let starting = self.data.launching.contains(&id);
        let busy = self.instance_is_busy(&id);
        let launch_disabled = starting || (!running && busy);
        btn(
            t,
            "",
            if running {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            },
        )
        .aria_label(if starting {
            "Launching"
        } else if running {
            "Stop"
        } else {
            "Launch"
        })
        .h(px(38.0))
        .flex_1()
        .text_size(px(14.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(if starting {
            spinner(format!("launch-spinner:{id}"), "loader-circle", 16.0).into_any_element()
        } else {
            icon(if running { "square" } else { "play" }, 16.0).into_any_element()
        })
        .child(if starting {
            "Launching…"
        } else if running {
            "Stop"
        } else {
            "Launch"
        })
        .when(launch_disabled, |el| el.opacity(0.5).cursor_default())
        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
            if !launch_disabled {
                if running {
                    v.kill(id.clone(), cx);
                } else {
                    v.play(id.clone(), cx);
                }
            }
        }))
    }
    fn detail_actions(&self, info: &InstanceInfo, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        let id = info.id.clone();
        let bar = div()
            .flex_shrink_0()
            .border_t_1()
            .border_color(tint(t.border(), 0.85))
            .bg(t.window_surface(mix(t.card(), t.background(), 0.72)))
            .px_5()
            .py_3()
            .flex()
            .items_center()
            .gap_2();
        if let Some(p) = self.operation_progress.get(&id) {
            return bar.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(p.stage.clone())
                            .child(
                                div()
                                    .text_color(t.muted_foreground())
                                    .child(format!("{}%", (p.pct * 100.0) as u32)),
                            ),
                    )
                    .child(progress_bar(t, p.pct).h(px(6.0))),
            );
        }
        bar.child(self.launch_button(info, cx).h(px(44.))).child(
            btn(t, "", ButtonVariant::Outline)
                .h(px(44.))
                .aria_label("Manage instance")
                .debug_selector(|| "instance-manage".into())
                .child(icon("sliders-horizontal", 16.))
                .child("Manage")
                .on_click(cx.listener(move |v, e: &gpui::ClickEvent, _, cx| {
                    v.workspace_ui.menu = Some((MenuTarget::Instance(id.clone()), e.position()));
                    cx.notify();
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::test_support::Fixture;
    use gpui::{size, TestAppContext, VisualTestContext};

    #[gpui::test]
    fn daybreak_hotbar_keeps_the_dock_visible_at_minimum_size(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["pack"]);
        let (window, root) = fixture.open_sized(cx, size(px(960.), px(600.)), |v| {
            v.selected_id = Some("pack".into());
            v.workspace_ui.fraction = 0.68;
        });
        let mut dock = None;
        for (selector, tab) in [
            ("hotbar-settings.png", DetailTab::Settings),
            ("hotbar-logs.png", DetailTab::Console),
            ("hotbar-files.png", DetailTab::Files),
            ("hotbar-addons.png", DetailTab::Mods),
            ("hotbar-backups.png", DetailTab::Backups),
            ("hotbar-info.png", DetailTab::Info),
        ] {
            Fixture::click(cx, window, selector);
            assert!(
                root.read_with(cx, |v, _| v.instance_ui.detail_tab == tab),
                "{selector}"
            );
            assert_eq!(
                root.read_with(cx, |v, _| !v
                    .workspace_ui
                    .sheet_heights
                    .contains_key(v.sheet_key())
                    && v.instance_ui.detail_tab != DetailTab::Info),
                tab != DetailTab::Info
            );
            cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            let bounds = visual.debug_bounds("instance-manage").unwrap();
            assert!(bounds.bottom() <= px(600.), "{selector}");
            assert_eq!(*dock.get_or_insert(bounds), bounds, "{selector}");
        }
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            let start = visual.debug_bounds("sheet-grip").unwrap().center();
            let end = gpui::point(start.x, start.y - px(80.));
            visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
            visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
            assert!(
                (f32::from(visual.debug_bounds("sheet-grip").unwrap().center().y - end.y)).abs()
                    < 2.
            );
            visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
        }
        assert!(
            root.read_with(cx, |v, _| (v.workspace_ui.sheet_heights["info"] - 142.74)
                .abs()
                < 1.)
        );
        Fixture::click(cx, window, "sheet-grip");
        assert!(root.read_with(cx, |v, _| v.workspace_ui.sheet_heights["info"] > 200.));
        Fixture::click(cx, window, "instance-manage");
        assert!(root.read_with(cx, |v, _| matches!(
            &v.workspace_ui.menu, Some((MenuTarget::Instance(id), _)) if id == "pack"
        )));
        fixture.cleanup();
    }

    #[gpui::test]
    async fn instance_background_import_and_preset_round_trip(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["pack", "other"]);
        let (window, root) = fixture.open(cx, |v| v.selected_id = Some("pack".into()));
        Fixture::click(cx, window, "change-background");
        Fixture::click(cx, window, "background-Night");
        fixture
            .until(cx, &root, |_| {
                WorkspaceUi::load(&fixture.paths)
                    .backgrounds
                    .get("pack")
                    .is_some_and(|v| v == "night.jpg")
            })
            .await;
        let source = fixture.paths.base().join("test.png");
        std::fs::write(&source, include_bytes!("../../assets/brand.png")).unwrap();
        Fixture::click(cx, window, "change-background");
        Fixture::click(cx, window, "background-import");
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| Some(vec![source.clone()]));
        fixture
            .until(cx, &root, |v| !v.workspace_ui.importing)
            .await;
        let key = root.read_with(cx, |v, _| v.workspace_ui.backgrounds["pack"].clone());
        std::fs::remove_file(&source).unwrap();
        assert!(
            industrialis_backend::backgrounds::path(&fixture.paths, &key)
                .unwrap()
                .is_file()
        );
        Fixture::click(cx, window, "change-background");
        Fixture::click(cx, window, "background-Dusk");
        Fixture::click(cx, window, "change-background");
        Fixture::click(cx, window, "background-My image");
        fixture
            .until(cx, &root, |_| {
                WorkspaceUi::load(&fixture.paths).backgrounds.get("pack") == Some(&key)
            })
            .await;
        assert!(!WorkspaceUi::load(&fixture.paths)
            .backgrounds
            .contains_key("other"));
        std::fs::write(&source, b"bad image").unwrap();
        Fixture::click(cx, window, "change-background");
        Fixture::click(cx, window, "background-import");
        cx.simulate_path_prompt_response(|_| Some(vec![source]));
        fixture
            .until(cx, &root, |v| !v.workspace_ui.importing)
            .await;
        root.read_with(cx, |v, _| {
            assert!(v.workspace_ui.background_error.is_some());
            assert_eq!(v.workspace_ui.backgrounds["pack"], key);
        });
        fixture.cleanup();
    }

    #[gpui::test]
    async fn favorites_persist_without_reordering_launch_slots(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["main", "sandbox"]);
        let (window, root) = fixture.open(cx, |v| v.selected_id = Some("sandbox".into()));
        let slots = root.read_with(cx, |v, _| v.launch_slot_ids());
        Fixture::click(cx, window, "instance-favorite");
        fixture
            .until(cx, &root, |_| {
                WorkspaceUi::load(&fixture.paths)
                    .favorites
                    .contains("sandbox")
            })
            .await;
        assert_eq!(slots, root.read_with(cx, |v, _| v.launch_slot_ids()));
        Fixture::click(cx, window, "instance-favorite");
        fixture
            .until(cx, &root, |_| {
                !WorkspaceUi::load(&fixture.paths)
                    .favorites
                    .contains("sandbox")
            })
            .await;
        fixture.cleanup();
    }

    #[gpui::test]
    fn wide_library_balances_covers_and_features_the_starred_instance(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["a", "b", "c", "d", "e", "f"]);
        let (window, root) = fixture.open_sized(cx, size(px(2560.), px(1440.)), |v| {
            v.workspace_ui.favorites.insert("e".into());
        });
        cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        let slots = root.read_with(cx, |v, _| v.launch_slot_ids());
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            let first = visual.debug_bounds("instance-tile:a").unwrap();
            let fourth = visual.debug_bounds("instance-tile:d").unwrap();
            assert_eq!(first.left(), fourth.left());
            assert!(first.bottom() < fourth.top());
        }
        Fixture::click(cx, window, "library-view:spotlight");
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            let favorite = visual.debug_bounds("instance-tile:e").unwrap();
            let normal = visual.debug_bounds("instance-tile:a").unwrap();
            assert!(favorite.size.height > normal.size.height);
            assert!(favorite.right() < normal.left());
        }
        assert_eq!(slots, root.read_with(cx, |v, _| v.launch_slot_ids()));
        fixture.cleanup();
    }

    #[gpui::test]
    async fn library_view_survives_inspection_and_restart(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["a", "b", "c", "d", "e", "f"]);
        let (window, root) = fixture.open_sized(cx, size(px(960.), px(600.)), |_| {});
        cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            let first = visual.debug_bounds("instance-tile:a").unwrap();
            let third = visual.debug_bounds("instance-tile:c").unwrap();
            let last = visual.debug_bounds("instance-tile:f").unwrap();
            assert_eq!(first.top(), third.top());
            assert!(first.right() < third.left() && last.top() > first.bottom());
            assert!(last.bottom() <= visual.debug_bounds("instance-library").unwrap().bottom());
        }
        for (selector, view) in [
            ("library-view:spotlight", LibraryView::Spotlight),
            ("library-view:details", LibraryView::Details),
            ("library-view:grid", LibraryView::Grid),
            ("library-view:posters", LibraryView::Posters),
        ] {
            Fixture::click(cx, window, selector);
            assert_eq!(root.read_with(cx, |v, _| v.workspace_ui.library_view), view);
        }
        Fixture::click(cx, window, "instance-tile:a");
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            assert!(visual.debug_bounds("library-view:grid").is_none());
            assert_eq!(
                visual.debug_bounds("instance-tile:a").unwrap().size.height,
                px(super::super::instance_tile::TILE_HEIGHT)
            );
        }
        Fixture::click(cx, window, "instance-details-close");
        assert_eq!(
            root.read_with(cx, |v, _| v.workspace_ui.library_view),
            LibraryView::Posters
        );
        fixture
            .until(cx, &root, |_| {
                WorkspaceUi::load(&fixture.paths).library_view == LibraryView::Posters
            })
            .await;
        fixture.cleanup();
    }

    #[gpui::test]
    fn search_filters_rows_without_reassigning_slots(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["main", "sandbox"]);
        let (window, root) = fixture.open(cx, |_| {});
        let original = root.read_with(cx, |v, _| v.launch_slot_hints());
        Fixture::click(cx, window, "field-library-search");
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual
            .update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("SAND".into())));
        visual.simulate_keystrokes("ctrl-v");
        assert!(visual.debug_bounds("instance-tile:main").is_none());
        assert!(visual.debug_bounds("instance-tile:sandbox").is_some());
        assert_eq!(
            original,
            root.read_with(&visual, |v, _| v.launch_slot_hints())
        );
        fixture.cleanup();
    }

    #[gpui::test]
    fn update_badge_keeps_instance_tiles_the_same_height(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["current", "outdated"]);
        for (id, version) in [("current", "2.9.0"), ("outdated", "2.8.0")] {
            std::fs::write(
                fixture.paths.settings_path(id).unwrap(),
                serde_json::json!({
                    "name": id,
                    "pack_version": version,
                    "pack_java_type": "java17+"
                })
                .to_string(),
            )
            .unwrap();
        }
        let (window, _root) = fixture.open(cx, |v| {
            v.catalog_ui.versions = Some(std::collections::HashMap::from([
                (
                    "2.8.0".to_string(),
                    industrialis_core::pack_version::PackVersionMeta {
                        title: "Stable release".to_string(),
                        release_date: "2025/01/01".to_string(),
                        max_java_version: 25,
                    },
                ),
                (
                    "2.9.0".to_string(),
                    industrialis_core::pack_version::PackVersionMeta {
                        title: "Stable release".to_string(),
                        release_date: "2026/01/01".to_string(),
                        max_java_version: 25,
                    },
                ),
            ]));
        });
        cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let current = visual.debug_bounds("instance-tile:current").unwrap();
        let outdated = visual.debug_bounds("instance-tile:outdated").unwrap();
        assert_eq!(current.size.height, outdated.size.height);
        assert!(visual.debug_bounds("instance-update:outdated").is_some());
        assert!(visual.debug_bounds("instance-update:current").is_none());
        fixture.cleanup();
    }

    #[gpui::test]
    fn keyboard_opens_the_tile_context_menu_without_a_menu_button(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["a"]);
        let (window, root) = fixture.open(cx, |_| {});
        Fixture::click(cx, window, "instance-tile:a");
        let tile = {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_keystrokes("shift-f10");
            visual.debug_bounds("instance-tile:a").unwrap()
        };
        root.read_with(cx, |v, _| match &v.workspace_ui.menu {
            Some((MenuTarget::Instance(id), at)) => {
                assert_eq!(id, "a");
                assert!(
                    tile.contains(at),
                    "menu opens at the tile, not the window corner"
                );
            }
            _ => panic!("Shift+F10 on a focused tile must open its context menu"),
        });
        fixture.cleanup();
    }

    #[gpui::test]
    fn updating_instance_renders_a_progress_badge(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["pack", "idle"]);
        let (window, _root) = fixture.open(cx, |v| {
            let token = v
                .processes_ui
                .history
                .start(Operation::Update, "pack", "GTNH SSP");
            v.processes_ui.history.progress(
                &token,
                "updating",
                0.5,
                Some("Half way".into()),
                (None, None, None),
            );
        });
        cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let badge = visual
            .debug_bounds("instance-progress:pack")
            .expect("active instance must show its progress badge");
        let tile = visual.debug_bounds("instance-tile:pack").unwrap();
        assert_eq!(badge.size.width, px(28.0));
        assert_eq!(
            tile.size.height,
            visual
                .debug_bounds("instance-tile:idle")
                .unwrap()
                .size
                .height
        );
        fixture.cleanup();
    }

    #[gpui::test]
    async fn closing_details_expands_library_and_reopening_preserves_split(
        cx: &mut TestAppContext,
    ) {
        for width in [800.0, 1100.0, 1600.0] {
            let fixture = Fixture::new(&["pack", "other"]);
            let (window, root) = fixture.open_sized(cx, size(px(width), px(850.0)), |v| {
                v.workspace_ui.fraction = 0.6;
            });
            cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            {
                let mut visual = VisualTestContext::from_window(window.into(), cx);
                assert_eq!(
                    visual.debug_bounds("instance-library"),
                    visual.debug_bounds("instance-workspace")
                );
                assert!(visual.debug_bounds("instance-divider").is_none());
                assert!(visual.debug_bounds("instance-details-close").is_none());
            }
            Fixture::click(cx, window, "instance-tile:pack");
            let split_bounds = {
                let mut visual = VisualTestContext::from_window(window.into(), cx);
                let library = visual.debug_bounds("instance-library").unwrap();
                let workspace = visual.debug_bounds("instance-workspace").unwrap();
                assert!(library.size.width < workspace.size.width);
                assert!(visual.debug_bounds("instance-divider").is_some());
                library
            };
            Fixture::click(cx, window, "instance-details-close");
            assert!(root.read_with(cx, |v, _| v.selected_id.is_none()));
            {
                let mut visual = VisualTestContext::from_window(window.into(), cx);
                assert_eq!(
                    visual.debug_bounds("instance-library"),
                    visual.debug_bounds("instance-workspace")
                );
                assert!(visual.debug_bounds("instance-divider").is_none());
                assert!(visual.debug_bounds("instance-details-close").is_none());
            }
            Fixture::click(cx, window, "instance-tile:other");
            {
                let mut visual = VisualTestContext::from_window(window.into(), cx);
                assert_eq!(
                    visual.debug_bounds("instance-library").unwrap(),
                    split_bounds
                );
                assert!(visual.debug_bounds("instance-divider").is_some());
                assert!(visual.debug_bounds("instance-details-close").is_some());
            }
            assert!(
                root.read_with(cx, |v, _| v.selected_id.as_deref() == Some("other")
                    && (v.workspace_ui.fraction - 0.6).abs() < f32::EPSILON)
            );
            // A removed/stale selection must not reserve an empty details pane.
            root.update(cx, |v, cx| {
                v.selected_id = Some("removed".into());
                v.workspace_ui.resizing = true;
                cx.notify();
            });
            cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            {
                let mut visual = VisualTestContext::from_window(window.into(), cx);
                assert_eq!(
                    visual.debug_bounds("instance-library"),
                    visual.debug_bounds("instance-workspace")
                );
                assert!(visual.debug_bounds("instance-divider").is_none());
            }
            assert!(!root.read_with(cx, |v, _| v.workspace_ui.resizing));
            fixture.cleanup();
        }
    }

    #[test]
    fn split_preserves_reference_panel_limits_at_minimum_and_large_windows() {
        for width in [800.0, 1100.0, 1600.0] {
            for fraction in [-1.0, 0.54, 2.0] {
                let library = library_width(width, fraction);
                assert!(library >= 260.0);
                assert!(width - 12.0 - library >= 320.0);
                assert!(library <= (width - 12.0) * 0.68);
            }
        }
    }

    #[tokio::test]
    async fn older_save_cannot_replace_newer_layout_and_collapsed_groups() {
        let directory = std::env::temp_dir().join(format!(
            "industrialis-workspace-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = LauncherPaths::new(directory.clone());
        let lock = Default::default();
        let generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(2));
        let path = directory.join("launcher-workspace.json");
        write_snapshot(
            path.clone(),
            json!({"fraction": 0.64, "collapsed": ["Production"]}),
            lock,
            generation.clone(),
            2,
        )
        .await
        .unwrap();
        write_snapshot(
            path.clone(),
            json!({"fraction": 0.4, "collapsed": []}),
            Default::default(),
            generation,
            1,
        )
        .await
        .unwrap();
        let loaded = WorkspaceUi::load(&paths);
        assert!((loaded.fraction - 0.64).abs() < 0.001);
        assert!(loaded.collapsed.is_empty()); // Legacy launcher shadow state is ignored.
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
