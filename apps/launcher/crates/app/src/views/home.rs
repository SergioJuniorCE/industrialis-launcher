//! Landscape picker and launch controls backed by the same library as Instances.
use super::{
    accounts::resolve_launch_account,
    workspace::{display_name, imported_frozen, pack_version},
    DetailTab, LauncherRoot, Tab,
};
use crate::{
    state::format_bytes,
    ui::{btn, button_base, icon, ButtonVariant},
};
use gpui::{div, img, prelude::*, px, rgb, rgba, Context, Div, FontWeight, Window};
use industrialis_core::instance_settings::format_play_time;

const SCENES: [(&str, u32); 4] = [
    ("dusk.jpg", 0xffa459),
    ("night.jpg", 0x67ead4),
    ("eclipse.jpg", 0xff7885),
    ("dawn.jpg", 0xa9cfff),
];

fn landscape(index: usize) -> impl IntoElement {
    img(SCENES[index % SCENES.len()].0)
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(gpui::ObjectFit::Cover)
}

fn stat(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(0xd3ced7))
                .child(label),
        )
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(16.))
                .text_ellipsis()
                .child(value),
        )
}

impl LauncherRoot {
    pub(super) fn step_home(&mut self, forward: bool, cx: &mut Context<Self>) {
        let ids = self.launch_slot_ids();
        if ids.len() < 2 {
            return;
        }
        let current = ids
            .iter()
            .position(|id| Some(id) == self.selected_id.as_ref())
            .unwrap_or(0);
        let offset = if forward { 1 } else { ids.len() - 1 };
        self.select_instance(ids[(current + offset) % ids.len()].clone(), cx);
    }

    pub(super) fn home_view(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        let width = f32::from(window.viewport_size().width) - super::shell::SIDEBAR_WIDTH;
        let compact = width < 1000. || f32::from(window.viewport_size().height) < 700.;
        let items: Vec<_> = self
            .library_order()
            .into_iter()
            .flat_map(|(_, items)| items)
            .collect();
        let index = items
            .iter()
            .position(|i| Some(&i.id) == self.selected_id.as_ref())
            .unwrap_or(0);
        let accent = rgb(SCENES[index % SCENES.len()].1);
        let base = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(0x100f18))
            .text_color(rgb(0xfffaf5))
            .child(landscape(index))
            .child(div().absolute().inset_0().bg(rgba(0x09071366)));
        let layout = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .px(px(if compact { 28. } else { 52. }))
            .py(px(if compact { 22. } else { 36. }))
            .gap_4();
        let Some(info) = items.get(index).copied() else {
            return base.child(
                layout
                    .justify_center()
                    .items_start()
                    .child(
                        div()
                            .text_color(accent)
                            .font_weight(FontWeight::BOLD)
                            .child("Industrialis"),
                    )
                    .child(
                        div()
                            .text_size(px(48.))
                            .font_weight(FontWeight::BOLD)
                            .child("GT New Horizons"),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .child("Install a release or bring your instances over from Prism."),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                btn(t, "Install GTNH pack", ButtonVariant::Primary)
                                    .id("home-install")
                                    .debug_selector(|| "home-install".into())
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.tab = Tab::Instances;
                                        v.open_new_instance(cx)
                                    })),
                            )
                            .child(
                                btn(t, "Import from Prism", ButtonVariant::Outline)
                                    .id("home-import")
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.tab = Tab::Instances;
                                        v.open_prism_import(None, false, cx)
                                    })),
                            ),
                    ),
            );
        };
        let account = resolve_launch_account(
            &self.data.accounts,
            self.data.default_account_id.as_deref(),
            &info.settings,
        )
        .map(|a| a.username.clone())
        .unwrap_or_else(|| "Select account".into());
        let ram = if info.settings.override_memory {
            info.settings.max_ram_mb
        } else {
            6144
        };
        let version = if imported_frozen(info) {
            format!("Prism  /  {}", pack_version(info))
        } else {
            format!("GT New Horizons  /  {}", pack_version(info))
        };
        let title = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(15.))
                    .text_color(accent)
                    .font_weight(FontWeight::BOLD)
                    .text_ellipsis()
                    .child(version),
            )
            .child(
                div()
                    .font_family(crate::theme::platform_family("Barlow Condensed"))
                    .text_size(px((width * 0.058).clamp(42., 88.)))
                    .line_height(gpui::relative(1.12))
                    .font_weight(FontWeight::BOLD)
                    .text_ellipsis()
                    .child(display_name(info)),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .gap_6()
                    .when(info.settings.show_game_time, |row| {
                        row.child(stat(
                            "Play time",
                            format_play_time(info.settings.total_play_seconds as i64),
                        ))
                    })
                    .child(stat("Disk size", format_bytes(info.size_bytes)))
                    .child(stat(
                        "Group",
                        if info.group.is_empty() {
                            self.workspace_ui.ungrouped.clone()
                        } else {
                            info.group.clone()
                        },
                    )),
            );
        let mut actions = div().flex().gap_2();
        for (name, tab) in [
            ("Details", DetailTab::Info),
            ("Files", DetailTab::Files),
            ("Backups", DetailTab::Backups),
        ] {
            let id = info.id.clone();
            actions = actions.child(
                button_base(t, name)
                    .id(name)
                    .debug_selector(move || format!("home-{name}").into())
                    .flex_1()
                    .px_1()
                    .text_color(rgb(0xfaf6ff))
                    .hover(|s| s.bg(rgba(0xffffff20)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.tab = Tab::Instances;
                        v.select_instance(id.clone(), cx);
                        v.instance_ui.detail_tab = tab;
                    })),
            );
        }
        let panel = div()
            .w(px(if compact { 276. } else { 326. }))
            .flex_shrink_0()
            .rounded(px(16.))
            .bg(rgba(0x100e1bd9))
            .border_1()
            .border_color(rgba(0xffffff33))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_4()
                    .justify_between()
                    .child(
                        button_base(t, "")
                            .id("home-account")
                            .aria_label(format!("Accounts: {account}"))
                            .min_w_0()
                            .h(px(48.))
                            .px_1()
                            .items_start()
                            .flex_col()
                            .hover(|s| s.bg(rgba(0xffffff22)))
                            .child(stat("Account", account))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.tab = Tab::Accounts;
                                cx.notify();
                            })),
                    )
                    .child(stat("Max memory", format!("{ram} MB"))),
            )
            .child(
                div().flex().child(
                    self.launch_button(info, cx)
                        .h(px(52.))
                        .text_size(px(17.))
                        .when(!self.data.is_running(&info.id), |b| {
                            b.bg(accent).border_color(accent).text_color(rgb(0x140f12))
                        }),
                ),
            )
            .child(actions);
        let count = if width < 940. {
            3
        } else if width < 1300. {
            4
        } else {
            5
        };
        let start = index
            .saturating_sub(count / 2)
            .min(items.len().saturating_sub(count));
        let mut strip = div()
            .flex()
            .gap_3()
            .h(px(if compact { 82. } else { 108. }))
            .flex_shrink_0();
        let mut heading = div().flex().items_center().gap_2().child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("Instances   {} / {}", index + 1, items.len())),
        );
        if items.len() > count {
            for (label, forward) in [("Previous", false), ("Next", true)] {
                heading = heading.child(
                    btn(t, label, ButtonVariant::Secondary)
                        .id(label)
                        .h(px(28.))
                        .on_click(cx.listener(move |v, _, _, cx| v.step_home(forward, cx))),
                );
            }
        }
        for (i, item) in items.iter().enumerate().skip(start).take(count) {
            let id = item.id.clone();
            let label = display_name(item);
            let status = if self.data.is_running(&id) {
                "Running"
            } else if self.data.launching.contains(&id) {
                "Launching…"
            } else {
                pack_version(item)
            };
            strip = strip.child(
                button_base(t, "")
                    .id(format!("home-card:{id}"))
                    .debug_selector(move || format!("home-card-{i}").into())
                    .aria_label(label.clone())
                    .aria_selected(i == index)
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .p_0()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .border_2()
                    .border_color(if i == index { accent } else { rgba(0xffffff30) })
                    .hover(|s| s.border_color(rgb(0xffffff)))
                    .child(landscape(i))
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .flex()
                            .flex_col()
                            .justify_end()
                            .px_3()
                            .pb_2()
                            .bg(rgba(0x07061466))
                            .child(
                                div()
                                    .w_full()
                                    .text_color(rgb(0xffffff))
                                    .text_ellipsis()
                                    .font_weight(FontWeight::BOLD)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_color(rgb(0xe1dce7))
                                    .text_size(px(12.))
                                    .text_ellipsis()
                                    .child(status.to_owned()),
                            ),
                    )
                    .on_click(cx.listener(move |v, e: &gpui::ClickEvent, _, cx| {
                        v.select_instance(id.clone(), cx);
                        if e.click_count() == 2 && !v.instance_is_busy(&id) {
                            v.play(id.clone(), cx)
                        }
                    })),
            );
        }
        strip = strip.child(
            button_base(t, "")
                .id("home-new")
                .debug_selector(|| "home-new".into())
                .aria_label("New instance")
                .h_full()
                .w(px(if compact { 76. } else { 114. }))
                .flex_col()
                .gap_1()
                .border_1()
                .border_color(rgba(0xffffff44))
                .bg(rgba(0xffffff0d))
                .hover(|s| s.bg(rgba(0xffffff22)))
                .text_color(rgb(0xffffff))
                .child(icon("plus", 20.))
                .child("New")
                .on_click(cx.listener(|v, _, _, cx| {
                    v.tab = Tab::Instances;
                    v.open_new_instance(cx)
                })),
        );
        base.child(
            layout
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .items_center()
                        .gap_6()
                        .child(title)
                        .child(panel),
                )
                .child(heading)
                .child(strip),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::test_support::Fixture;
    use gpui::{size, TestAppContext, VisualTestContext};

    #[gpui::test]
    fn home_keeps_selection_when_opening_inspector(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["alpha", "beta", "gamma", "delta"]);
        let (window, root) = fixture.open_sized(cx, size(px(800.), px(600.)), |v| {
            v.tab = Tab::Home;
        });
        let second = root.read_with(cx, |v, _| v.launch_slot_ids()[1].clone());
        Fixture::click(cx, window, "home-card-1");
        assert_eq!(
            root.read_with(cx, |v, _| v.selected_id.clone()),
            Some(second.clone())
        );
        Fixture::click(cx, window, "home-Details");
        root.read_with(cx, |v, _| {
            assert_eq!(v.tab, Tab::Instances);
            assert_eq!(v.selected_id.as_ref(), Some(&second));
            assert!(v.instance_ui.detail_tab == DetailTab::Info);
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        assert!(visual.debug_bounds("instance-divider").is_some());
        fixture.cleanup();
    }

    #[gpui::test]
    fn empty_home_offers_install(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&[]);
        std::fs::create_dir_all(fixture.paths.base()).unwrap();
        let (window, _) = fixture.open(cx, |v| v.tab = Tab::Home);
        cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        assert!(visual.debug_bounds("home-install").is_some());
        assert!(visual.debug_bounds("home-card-0").is_none());
        fixture.cleanup();
    }
}
