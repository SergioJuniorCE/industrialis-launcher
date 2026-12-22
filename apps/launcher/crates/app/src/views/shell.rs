//! Persistent navigation rail, title bar and footer.
use super::{LauncherRoot, Tab};
use crate::ui::{btn, icon, icon_btn, spinner, tint, ButtonVariant};
use gpui::{
    div, img, prelude::*, px, Context, CursorStyle, Decorations, Div, FontWeight, MouseButton,
    ResizeEdge, Tiling, Window, WindowControlArea,
};
use industrialis_core::launcher_settings::ThemeMode;

pub(super) const SIDEBAR_WIDTH: f32 = 82.;

/// GNOME on Wayland never draws a title bar, so the app has to supply one.
pub(super) fn client_decorated(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
}

/// Edges the user can drag. Tiled and maximized edges are pinned by the
/// compositor. Corners come last so they win over the edges they overlap.
fn resize_edges(tiling: Tiling) -> Vec<ResizeEdge> {
    let (top, right) = (!tiling.top, !tiling.right);
    let (bottom, left) = (!tiling.bottom, !tiling.left);
    [
        (top, ResizeEdge::Top),
        (right, ResizeEdge::Right),
        (bottom, ResizeEdge::Bottom),
        (left, ResizeEdge::Left),
        (top && left, ResizeEdge::TopLeft),
        (top && right, ResizeEdge::TopRight),
        (bottom && left, ResizeEdge::BottomLeft),
        (bottom && right, ResizeEdge::BottomRight),
    ]
    .into_iter()
    .filter_map(|(free, edge)| free.then_some(edge))
    .collect()
}

/// Invisible resize borders for windows without a native frame. Add these as
/// the last children of the window root so they stay above its content.
pub(super) fn resize_handles(window: &Window) -> Vec<Div> {
    let Decorations::Client { tiling } = window.window_decorations() else {
        return Vec::new();
    };
    let edge_size = px(5.0);
    let corner_size = px(10.0);
    resize_edges(tiling)
        .into_iter()
        .map(|edge| {
            let handle = div().absolute();
            let handle = match edge {
                ResizeEdge::Top => handle.top_0().left_0().right_0().h(edge_size),
                ResizeEdge::Bottom => handle.bottom_0().left_0().right_0().h(edge_size),
                ResizeEdge::Left => handle.left_0().top_0().bottom_0().w(edge_size),
                ResizeEdge::Right => handle.right_0().top_0().bottom_0().w(edge_size),
                ResizeEdge::TopLeft => handle.top_0().left_0().size(corner_size),
                ResizeEdge::TopRight => handle.top_0().right_0().size(corner_size),
                ResizeEdge::BottomLeft => handle.bottom_0().left_0().size(corner_size),
                ResizeEdge::BottomRight => handle.bottom_0().right_0().size(corner_size),
            };
            handle
                .block_mouse_except_scroll()
                .cursor(match edge {
                    ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                    ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                    ResizeEdge::TopLeft | ResizeEdge::BottomRight => {
                        CursorStyle::ResizeUpLeftDownRight
                    }
                    ResizeEdge::TopRight | ResizeEdge::BottomLeft => {
                        CursorStyle::ResizeUpRightDownLeft
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                })
        })
        .collect()
}

impl LauncherRoot {
    fn nav_button(&self, tab: Tab, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let page = if self.tab == Tab::Settings {
            self.settings_under
        } else {
            self.tab
        };
        let selected = page == tab;
        let t = &self.theme;
        let glyph = match tab {
            Tab::Home => "panels-top-left",
            Tab::Instances => "boxes",
            Tab::Processes => "activity",
            Tab::Accounts => "users",
            Tab::Settings => "settings",
        };
        let hover_bg = tint(t.accent(), 0.72);
        let active_fg = t.foreground();
        // The framework keeps hover transition state only for elements with stable IDs.
        let mut button = div()
            .id(("toolbar-nav", tab as usize))
            .role(gpui::accesskit::Role::Tab)
            .aria_label(tab.label())
            .aria_selected(selected)
            .focusable()
            .tab_stop(true)
            .debug_selector(move || format!("toolbar-nav-{}", tab.label().to_ascii_lowercase()))
            .occlude()
            .relative()
            .rounded(px(7.0))
            .w_full()
            .h(px(62.))
            .flex_col()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .text_size(px(11.0))
            .font_weight(if selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .cursor_pointer()
            .bg(if selected {
                tint(t.primary(), 0.12)
            } else {
                gpui::rgba(0x00000000)
            })
            .text_color(if selected {
                t.primary()
            } else {
                t.muted_foreground()
            })
            .hover(move |s| s.bg(hover_bg).text_color(active_fg))
            .child(icon(glyph, 20.0))
            .child(tab.label());
        if selected {
            button = button.child(
                div()
                    .absolute()
                    .left(px(-6.0))
                    .top(px(10.))
                    .bottom(px(10.))
                    .w(px(3.))
                    .rounded_full()
                    .bg(t.primary()),
            );
        }
        button.on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
            cx.stop_propagation();
            if tab == Tab::Home {
                v.library_search = crate::input::FieldState::empty();
            }
            if tab == Tab::Instances && v.tab == Tab::Home && v.selected_id.is_none() {
                if let Some(id) = v.launch_slot_ids().into_iter().next() {
                    v.select_instance(id, cx);
                }
            }
            v.tab = tab;
            v.processes_ui.dropdown = false;
            cx.notify();
        }))
    }

    pub(super) fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        let dark = matches!(self.data.settings.theme_mode, ThemeMode::Dark);
        div()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(5.))
            .px(px(6.))
            .pb_3()
            .bg(t.chrome_background())
            .border_r_1()
            .border_color(t.border())
            .child(
                div()
                    .h(px(64.))
                    .flex()
                    .items_center()
                    .child(img("brand.png").size(px(32.))),
            )
            .children(
                [Tab::Home, Tab::Instances, Tab::Processes]
                    .into_iter()
                    .map(|tab| self.nav_button(tab, cx)),
            )
            .child(div().flex_1())
            .child(self.nav_button(Tab::Accounts, cx))
            .child(div().h(px(1.)).w(px(44.)).my_1().bg(t.border()))
            .child(
                icon_btn(
                    t,
                    "settings",
                    if self.tab == Tab::Settings {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    },
                )
                .id("toolbar-settings")
                .aria_label("Launcher preferences")
                .debug_selector(|| "toolbar-settings".into())
                .size(px(40.0))
                .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                    v.tab = Tab::Settings;
                    cx.notify();
                })),
            )
            .child(
                icon_btn(t, if dark { "sun" } else { "moon" }, ButtonVariant::Ghost)
                    .id("toolbar-theme")
                    .aria_label(if dark {
                        "Switch to light theme"
                    } else {
                        "Switch to dark theme"
                    })
                    .debug_selector(|| "toolbar-theme".into())
                    .size(px(40.0))
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        v.set_theme(
                            if dark {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            },
                            v.data.settings.theme_preset.clone(),
                            cx,
                        );
                    })),
            )
    }
    pub(super) fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        let width = f32::from(window.viewport_size().width);
        let compact = width <= 1060.0;
        let mut add = btn(t, "", ButtonVariant::Primary)
            .aria_label("Add instance")
            .id("toolbar-add")
            .debug_selector(|| "toolbar-add".into())
            .h(px(32.0))
            .px(px(12.0))
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .gap(px(6.0))
            .child(icon("plus", 15.0));
        if width > 1180.0 {
            add = add.child("New instance");
        } else if !compact {
            add = add.child("Add");
        }
        let running = self.processes_ui.history.running_count();
        let process_icon = if running > 0 {
            spinner("toolbar-process-spinner", "loader-circle", 15.0).into_any_element()
        } else {
            icon("activity", 15.0).into_any_element()
        };
        let mut process = btn(t, "", ButtonVariant::Ghost)
            .aria_label("Background processes")
            .id("toolbar-processes")
            .debug_selector(|| "toolbar-processes".into())
            .h(px(32.0))
            .px(px(9.0))
            .text_size(px(12.0))
            .gap(px(6.0))
            .text_color(if running > 0 {
                t.primary()
            } else {
                t.muted_foreground()
            })
            .child(process_icon);
        if running > 0 {
            process = process.child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.primary())
                    .child(running.to_string()),
            );
        }
        div()
            .h(px(52.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px_4()
            .gap(px(if compact { 4.0 } else { 6.0 }))
            .bg(t.chrome_background())
            .border_b_1()
            .border_color(tint(t.border(), 0.85))
            // Windows maps this to HTCAPTION. start_window_move() is a no-op
            // in the pinned Windows adapter; Linux still needs the mouse hook.
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("Industrialis"),
            )
            .child(div().text_color(t.muted_foreground()).child("/"))
            .child(
                div()
                    .text_color(t.muted_foreground())
                    .child(self.settings_under.label()),
            )
            .child(div().flex_1())
            .when(self.launcher_update.notice_visible(), |el| {
                el.child(
                    btn(
                        t,
                        if compact { "Update" } else { "Launcher update" },
                        ButtonVariant::Outline,
                    )
                    .id("toolbar-update")
                    .debug_selector(|| "toolbar-update".into())
                    .h(px(32.0))
                    .text_size(px(12.0))
                    .occlude()
                    .on_click(cx.listener(
                        |v, _: &gpui::ClickEvent, window, cx| {
                            cx.stop_propagation();
                            v.open_launcher_update(window, cx);
                        },
                    )),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(add.on_click(cx.listener(|v, e: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        v.tab = Tab::Instances;
                        v.workspace_ui.menu = None;
                        v.add_menu = Some(e.position());
                        cx.notify();
                    })))
                    .child(
                        div()
                            .w(px(1.0))
                            .h(px(18.0))
                            .bg(tint(t.border(), 0.65))
                            .mx(px(2.0)),
                    )
                    .child(self.account_switcher(width <= 1060.0, cx))
                    .child(
                        process.on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                            if v.processes_ui.history.is_empty() {
                                v.tab = Tab::Processes;
                            } else {
                                v.processes_ui.dropdown = !v.processes_ui.dropdown;
                            }
                            cx.notify();
                        })),
                    ),
            )
            .when(
                cfg!(target_os = "windows") || client_decorated(window),
                |el| {
                    el.child(
                        self.window_controls(window, cx, |v, cx| v.request_close(cx))
                            .ml_1()
                            .mr(px(-16.0)),
                    )
                },
            )
    }

    /// Minimize, maximize and close buttons for windows without a native title bar.
    pub(super) fn window_controls(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        on_close: impl Fn(&mut Self, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        let t = &self.theme;
        div().flex().h_full().occlude().children(
            [
                ("minus", 0),
                (
                    if window.is_maximized() {
                        "panels-top-left"
                    } else {
                        "square"
                    },
                    1,
                ),
                ("x", 2),
            ]
            .into_iter()
            .map(|(glyph, action)| {
                let on_close = on_close.clone();
                crate::ui::button_base(t, "")
                    .id(("toolbar-window-control", action as usize))
                    .aria_label(match action {
                        0 => "Minimize window",
                        1 if window.is_maximized() => "Restore window",
                        1 => "Maximize window",
                        _ => "Close window",
                    })
                    .debug_selector(move || {
                        match action {
                            0 => "toolbar-minimize",
                            1 => "toolbar-maximize",
                            _ => "toolbar-close",
                        }
                        .into()
                    })
                    .w(px(46.0))
                    .h_full()
                    .p_0()
                    .rounded_none()
                    // Let Windows retain the native caption-button
                    // fallback when a framework click is not dispatched.
                    // Keep on_click for keyboard/accessibility activation.
                    .when(action == 0, |button| {
                        button.window_control_area(WindowControlArea::Min)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| {
                        if action == 2 {
                            s.bg(gpui::rgb(0xc42b1c)).text_color(gpui::rgb(0xffffff))
                        } else {
                            s.bg(tint(t.foreground(), 0.1))
                        }
                    })
                    .child(icon(glyph, 14.0))
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        match action {
                            0 => window.minimize_window(),
                            1 => window.zoom_window(),
                            _ => {
                                on_close(v, cx);
                            }
                        }
                    }))
            }),
        )
    }

    /// Dropdown for the toolbar Add button: install a new pack or import from
    /// Prism. Rendered as a deferred overlay like the library context menu.
    pub(super) fn toolbar_add_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Deferred> {
        let position = self.add_menu?;
        if self.dialog.is_some() || self.closing.is_some() {
            return None;
        }
        let t = &self.theme;
        let install = btn(t, "", ButtonVariant::MenuItem)
            .id("add-menu-install")
            .debug_selector(|| "add-menu-install".into())
            .aria_label("Install new GTNH pack")
            .role(gpui::accesskit::Role::MenuItem)
            .w_full()
            .justify_start()
            .text_xs()
            .px_2()
            .gap_2()
            .child(icon("boxes", 14.0))
            .child("Install new GTNH pack…")
            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                v.add_menu = None;
                v.tab = Tab::Instances;
                v.open_new_instance(cx);
            }));
        let import = btn(t, "", ButtonVariant::MenuItem)
            .id("add-menu-import")
            .debug_selector(|| "add-menu-import".into())
            .aria_label("Import from Prism")
            .role(gpui::accesskit::Role::MenuItem)
            .w_full()
            .justify_start()
            .text_xs()
            .px_2()
            .gap_2()
            .child(icon("archive", 14.0))
            .child("Import from Prism…")
            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                v.add_menu = None;
                v.open_prism_import(None, false, cx);
            }));
        let menu = div()
            .id("toolbar-add-menu")
            .role(gpui::accesskit::Role::Menu)
            .absolute()
            .left(px((f32::from(position.x) - 12.0)
                .min(f32::from(window.viewport_size().width) - 232.)
                .max(0.)))
            .top(px((f32::from(position.y) + 20.0)
                .min(f32::from(window.viewport_size().height) - 88.)
                .max(52.)))
            .w(px(228.))
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(t.border())
            .bg(t.popover())
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|v, event: &gpui::MouseDownEvent, _, cx| {
                if event.button == MouseButton::Left {
                    v.add_menu = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(install)
            .child(import);
        Some(gpui::deferred(div().absolute().inset_0().child(menu)).with_priority(21))
    }

    pub(super) fn footer(&self, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        let update = self.footer_update(cx);
        let mut footer = div()
            .h(px(28.0))
            .flex_shrink_0()
            .px_4()
            .flex()
            .items_center()
            .gap_4()
            .border_t_1()
            .border_color(tint(t.border(), 0.8))
            .bg(tint(t.chrome_background(), 0.9))
            .text_size(px(12.0))
            .text_color(t.muted_foreground());
        if !self.data.launching.is_empty() {
            footer = footer.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_color(t.primary())
                    .child(format!(
                        "Launching {}…",
                        self.data
                            .launching
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
            );
        }
        let running: Vec<_> = self
            .data
            .running
            .iter()
            .filter(|(_, (_, alive))| *alive)
            .map(|(id, _)| id.as_str())
            .collect();
        if !running.is_empty() {
            footer = footer.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().size(px(7.0)).rounded_full().bg(gpui::rgb(0x37d67a)))
                    .child(format!("Running {}", running.join(", "))),
            );
        }
        let background = self.processes_ui.history.running_count();
        if background > 0 {
            footer = footer.child(div().text_color(t.primary()).child(format!(
                "{background} active process{}",
                if background == 1 { "" } else { "es" }
            )));
        }
        if self.data.status != "Ready" {
            footer = footer.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis()
                    .child(self.data.status.clone()),
            );
        } else {
            footer = footer.child(div().flex_1());
        }
        footer.children(update)
    }
}

#[cfg(test)]
mod resize_tests {
    use super::*;

    #[test]
    fn pinned_edges_and_their_corners_are_not_resizable() {
        assert_eq!(resize_edges(Tiling::default()).len(), 8);
        assert!(resize_edges(Tiling::tiled()).is_empty());
        let snapped_left = Tiling {
            top: true,
            left: true,
            bottom: true,
            right: false,
        };
        assert_eq!(resize_edges(snapped_left), [ResizeEdge::Right]);
    }
}

#[cfg(test)]
mod hover_tests {
    use super::*;
    use gpui::{point, size, TestAppContext, VisualTestContext};
    use industrialis_backend::paths::LauncherPaths;
    use industrialis_core::launcher_settings::LauncherSettingsData;
    use std::sync::Arc;

    #[gpui::test]
    fn toolbar_buttons_repaint_on_hover_and_restore_on_exit(cx: &mut TestAppContext) {
        let rt = Arc::new(tokio::runtime::Runtime::new().unwrap());
        for width in [800.0, 1100.0] {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                for preset in ["monochrome", "industrialis"] {
                    check_toolbar_hover(cx, rt.clone(), width, mode, preset);
                }
            }
        }
    }

    fn check_toolbar_hover(
        cx: &mut TestAppContext,
        rt: Arc<tokio::runtime::Runtime>,
        width: f32,
        mode: ThemeMode,
        preset: &str,
    ) {
        let data = crate::state::AppData {
            paths: LauncherPaths::new(std::env::temp_dir().join("industrialis-hover-readonly")),
            rt,
            instances: Vec::new(),
            accounts: Vec::new(),
            settings: LauncherSettingsData {
                theme_mode: mode,
                theme_preset: preset.into(),
                ..Default::default()
            },
            default_account_id: None,
            running: Default::default(),
            logs: Default::default(),
            owned_running: Default::default(),
            launching: Default::default(),
            status: "Ready".into(),
        };
        let handle = cx.open_window(size(px(width), px(750.0)), |_, _| LauncherRoot::new(data));
        cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        // Establish mouse modality before taking the baseline. The initial
        // modality change itself invalidates the view and could mask the bug.
        visual.simulate_mouse_move(point(px(600.0), px(300.0)), None, Default::default());
        let mut selectors = vec![
            "toolbar-nav-home",
            "toolbar-add",
            "toolbar-nav-instances",
            "toolbar-nav-processes",
            "toolbar-nav-accounts",
            "toolbar-account",
            "toolbar-processes",
            "toolbar-settings",
            "toolbar-theme",
        ];
        if cfg!(target_os = "windows") {
            selectors.extend(["toolbar-minimize", "toolbar-maximize", "toolbar-close"]);
        }
        for selector in selectors {
            let bounds = visual
                .debug_bounds(selector)
                .expect("toolbar control must be laid out");
            let baseline = visual.update(|window, _| window.painted_quads());
            let scale = visual.update(|window, _| window.scale_factor());
            visual.simulate_mouse_move(bounds.center(), None, Default::default());
            let hovered = visual.update(|window, _| window.painted_quads());
            let colors = |quads: Vec<gpui::Quad>| -> Vec<gpui::Background> {
                quads
                    .into_iter()
                    .filter(|q| {
                        let left = q.bounds.origin.x.as_f32() / scale;
                        let top = q.bounds.origin.y.as_f32() / scale;
                        left >= f32::from(bounds.origin.x)
                            && left < f32::from(bounds.right())
                            && top >= f32::from(bounds.origin.y)
                            && top < f32::from(bounds.bottom())
                    })
                    .map(|q| q.background)
                    .collect()
            };
            assert_ne!(
                colors(baseline.clone()),
                colors(hovered),
                "{selector} must change its painted color on hover ({width}, {mode:?}, {preset})"
            );
            visual.simulate_mouse_move(point(px(600.0), px(300.0)), None, Default::default());
            let exited = visual.update(|window, _| window.painted_quads());
            assert_eq!(
                colors(exited),
                colors(baseline),
                "{selector} must restore its color on mouse exit ({width}, {mode:?}, {preset})"
            );
        }
    }
}
