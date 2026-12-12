//! SettingsTab's sidebar and ported Java, appearance and retention controls.
use super::appearance_settings::setting_row;
use super::LauncherRoot;
use crate::{
    input::FieldState,
    ui::{action_button, btn, card, icon, icon_btn, segment, segmented_control, tint, ButtonVariant},
};
use gpui::{div, prelude::*, px, Context, Div, FontWeight, PathPromptOptions, Window};
use industrialis_backend::java::JavaInfo;
use industrialis_core::launcher_settings::UpdateChannel;
#[cfg(test)]
use industrialis_core::launcher_settings::ThemeMode;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Section {
    #[default]
    Java,
    Appearance,
    Shortcuts,
    Backups,
    ConfigProfiles,
    Updates,
    About,
}

#[derive(Default)]
pub(super) struct PreferencesUi {
    pub(super) section: Section,
    pub(super) installations: Option<Vec<JavaInfo>>,
    pub(super) scanning: bool,
    error: Option<String>,
    pub(super) capture_slot: Option<usize>,
    pub(super) shortcut_error: Option<String>,
    shortcut_focus: Option<gpui::FocusHandle>,
}

impl LauncherRoot {
    pub(super) fn scan_launcher_java(&mut self, cx: &mut Context<Self>) {
        if self.preferences_ui.scanning {
            return;
        }
        self.preferences_ui.scanning = true;
        self.preferences_ui.error = None;
        let rt = self.data.rt.clone();
        cx.spawn(async move |view, cx| {
            let result = rt.spawn(industrialis_backend::java::detect_java()).await;
            let _ = view.update(cx, |v, cx| {
                v.preferences_ui.scanning = false;
                match result {
                    Ok(java) => v.preferences_ui.installations = Some(java),
                    Err(e) => {
                        v.preferences_ui.installations = Some(Vec::new());
                        v.preferences_ui.error = Some(format!("Java scan failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn browse_launcher_java(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select Java executable".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = picker.await;
            let _ = view.update(cx, |v, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            v.settings_java = FieldState::new(&path.to_string_lossy());
                            v.save_launcher_settings_form(cx);
                        }
                    }
                    Ok(Err(e)) => v.preferences_ui.error = Some(format!("Browse failed: {e}")),
                    Err(e) => v.preferences_ui.error = Some(format!("Browse failed: {e}")),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_shortcut_capture(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.preferences_ui.capture_slot = Some(slot);
        self.preferences_ui.shortcut_error = None;
        let focus = self
            .preferences_ui
            .shortcut_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    fn apply_shortcut_capture(&mut self, keystroke: &gpui::Keystroke, cx: &mut Context<Self>) {
        let Some(slot) = self.preferences_ui.capture_slot else {
            return;
        };
        if super::shortcuts::is_modifier_key(keystroke) {
            return;
        }
        let slots = super::shortcuts::resolved(&self.data.settings.instance_shortcuts);
        match super::shortcuts::validate(keystroke, &slots, slot) {
            Ok(()) => {
                let mut next = slots;
                next[slot] = Some(keystroke.clone());
                self.write_launch_slots(next, cx);
            }
            Err(message) => {
                self.preferences_ui.shortcut_error = Some(message);
                cx.notify();
            }
        }
    }

    fn shortcuts_section(&mut self, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let focus = self
            .preferences_ui
            .shortcut_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let slots = super::shortcuts::resolved(&self.data.settings.instance_shortcuts);
        let targets = self.launch_slot_ids();
        let mut rows = div()
            .id("launch-shortcut-rows")
            .track_focus(&focus)
            .debug_selector(|| "launch-shortcut-rows".into())
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|v, event: &gpui::KeyDownEvent, _, cx| {
                v.apply_shortcut_capture(&event.keystroke, cx);
                cx.stop_propagation();
            }));
        for slot in 0..super::shortcuts::SLOT_COUNT {
            let capturing = self.preferences_ui.capture_slot == Some(slot);
            let combo = slots[slot].as_ref().map(super::shortcuts::display);
            let target = targets
                .get(slot)
                .and_then(|id| self.data.selected_instance(Some(id.as_str())))
                .map(super::workspace::display_name);
            let mut row = div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(tint(t.border(), 0.5))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(format!("Slot {}", slot + 1)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground())
                                .text_ellipsis()
                                .child(
                                    target.unwrap_or_else(|| "No instance at this position".into()),
                                ),
                        ),
                )
                .child(div().flex_1())
                .child(
                    btn(
                        &t,
                        if capturing {
                            "Press keys…"
                        } else {
                            combo.as_deref().unwrap_or("Not set")
                        },
                        if capturing {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Outline
                        },
                    )
                    .id(format!("launch-shortcut:{slot}"))
                    .debug_selector({
                        let selector = format!("launch-shortcut:{slot}");
                        move || selector.clone().into()
                    })
                    .text_xs()
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.start_shortcut_capture(slot, window, cx);
                    })),
                );
            if combo.is_some() {
                row = row.child(
                    icon_btn(&t, "x", ButtonVariant::Ghost)
                        .id(format!("launch-shortcut-clear:{slot}"))
                        .aria_label(format!("Clear slot {}", slot + 1))
                        .debug_selector({
                            let selector = format!("launch-shortcut-clear:{slot}");
                            move || selector.clone().into()
                        })
                        .size(px(26.0))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let mut next =
                                super::shortcuts::resolved(&v.data.settings.instance_shortcuts);
                            next[slot] = None;
                            v.write_launch_slots(next, cx);
                        })),
                );
            }
            rows = rows.child(row);
        }
        let mut panel = card(&t)
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Launch slots"))
            .child(div().text_xs().text_color(t.muted_foreground()).child(
                "Slot 1 is the first card in your library. Named groups sort alphabetically, the ungrouped section comes last, and each section keeps its saved card order. Shortcuts work while the launcher is focused and are ignored in dialogs.",
            ))
            .child(rows);
        if self.preferences_ui.capture_slot.is_some() {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(t.muted_foreground())
                    .child("Press the keys to use for this slot. Esc cancels."),
            );
        }
        if let Some(error) = &self.preferences_ui.shortcut_error {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(t.destructive())
                    .child(error.clone()),
            );
        }
        panel.child(
            div().flex().child(
                btn(&t, "Reset to defaults", ButtonVariant::Ghost)
                    .id("launch-shortcut-reset")
                    .debug_selector(|| "launch-shortcut-reset".into())
                    .text_xs()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.data.settings.instance_shortcuts =
                            industrialis_core::launcher_settings::LauncherSettingsData::default()
                                .instance_shortcuts;
                        v.preferences_ui.capture_slot = None;
                        v.preferences_ui.shortcut_error = None;
                        v.persist_launcher_preferences(cx);
                        cx.notify();
                    })),
            ),
        )
    }

    fn updates_section(&mut self, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let build = super::updater::running_build();
        let channel = super::updater::update_channel(&self.data.settings);
        let mut options = vec![
            (
                UpdateChannel::Stable,
                "Stable",
                "Released builds that are tested and supported.",
            ),
            (
                UpdateChannel::Nightly,
                "Nightly",
                "Unreleased master builds, published every night.",
            ),
        ];
        if build.channel() == UpdateChannel::Preview || channel == UpdateChannel::Preview {
            options.push((
                UpdateChannel::Preview,
                "Preview",
                "The older preview channel used by maintainer builds.",
            ));
        }
        let mut selector = segmented_control(&t);
        for (value, label, _) in &options {
            let value = *value;
            let selected = value == channel;
            selector = selector.child(
                segment(&t, *label, selected)
                    .debug_selector({
                        let selector = format!("update-channel:{}", value.name());
                        move || selector.clone().into()
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.set_update_channel(value, cx))),
            );
        }
        let described = options
            .iter()
            .find(|(value, _, _)| *value == channel)
            .map(|(_, _, description)| *description)
            .unwrap_or_default();
        let channels = card(&t)
            .flex()
            .flex_col()
            .child(setting_row(&t, "Channel", described, selector))
            .child(
                div()
                    .px_3()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(t.muted_foreground()).child(
                        "Nightly builds are unreleased and may break or fail to start. Your instances, worlds, accounts and settings are kept. If a nightly will not start, install the stable release from Launcher releases below; nothing in your data directory changes.",
                    ))
                    .child(div().text_xs().text_color(t.muted_foreground()).child(
                        "Switching back to Stable installs the newest stable build on the next check, even when its version number is the same as or older than this build.",
                    ))
                    .child(div().text_xs().text_color(t.muted_foreground()).child(
                        "A channel change applies to the next update check and discards an update already offered on the old channel.",
                    )),
            );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                card(&t)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Industrialis Launcher v{}", build.version)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.muted_foreground())
                            .child(build.label()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.muted_foreground())
                            .child(format!("Update channel: {}", channel.name())),
                    ),
            )
            .child(channels)
            .child(
                card(&t)
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Launcher updates"),
                    )
                    .child(self.launcher_update_controls(cx)),
            )
    }

    pub(super) fn settings_view(&mut self, cx: &mut Context<Self>) -> Div {
        if self.preferences_ui.installations.is_none() && !self.preferences_ui.scanning {
            self.scan_launcher_java(cx);
        }
        let t = self.theme.clone();
        let section = self.preferences_ui.section;
        let sidebar = div()
            .id("preferences-sidebar")
            .w(px(216.0))
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .flex_shrink_0()
            .pt(px(24.0))
            .pb_5()
            .pr_4()
            .border_r_1()
            .border_color(tint(t.border(), 0.75))
            .child(
                div()
                    .px_3()
                    .mb_4()
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.foreground())
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_size(px(12.0))
                            .text_color(t.muted_foreground())
                            .child("Launcher preferences"),
                    ),
            )
            .child(
                div().flex().flex_col().gap_1().children(
                    [
                        (Section::Java, "Java", "terminal"),
                        (Section::Appearance, "Appearance", "sliders-horizontal"),
                        (Section::Shortcuts, "Shortcuts", "keyboard"),
                        (Section::Backups, "Backups", "copy"),
                        (Section::ConfigProfiles, "Config profiles", "sliders-horizontal"),
                        (Section::Updates, "Updates", "arrow-up-circle"),
                        (Section::About, "About", "info"),
                    ]
                    .into_iter()
                    .map(|(value, label, glyph)| {
                        let active = value == section;
                        btn(&t, "", ButtonVariant::Ghost)
                            .id(format!("launcher-preference:{label}"))
                            .aria_label(label)
                            .debug_selector({
                                let selector = format!("launcher-preference:{label}");
                                move || selector.clone().into()
                            })
                            .relative()
                            .h(px(36.0))
                            .w_full()
                            .justify_start()
                            .px_3()
                            .rounded(px(7.0))
                            .bg(if active {
                                tint(t.primary(), 0.12)
                            } else {
                                gpui::rgba(0x00000000)
                            })
                            .text_color(if active {
                                t.foreground()
                            } else {
                                t.muted_foreground()
                            })
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .when(active, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top(px(7.0))
                                        .bottom(px(7.0))
                                        .w(px(3.0))
                                        .rounded_full()
                                        .bg(t.primary()),
                                )
                            })
                            .child(icon(glyph, 15.0))
                            .child(label)
                            .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                                v.preferences_ui.section = value;
                                cx.notify();
                            }))
                    }),
                ),
            );
        let mut content = div().flex_1().min_w_0().flex().flex_col().gap_4();
        match section {
            Section::Java => {
                let actions = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        btn(&t, "Auto-detect", ButtonVariant::Outline)
                            .text_size(px(12.0))
                            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                v.settings_java = FieldState::empty();
                                v.save_launcher_settings_form(cx);
                            })),
                    )
                    .child(
                        btn(&t, "Browse...", ButtonVariant::Outline)
                            .text_size(px(12.0))
                            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                v.browse_launcher_java(cx)
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        btn(&t, "Save", ButtonVariant::Primary)
                            .h(px(32.0))
                            .text_size(px(13.0))
                            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                v.save_launcher_settings_form(cx)
                            })),
                    );
                let default_java = card(&t)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Default Java executable"),
                    )
                    .child(div().text_size(px(12.0)).text_color(t.muted_foreground()).child(
                        "Used by instances without a Java override. Select an installed runtime below or choose an executable.",
                    ))
                    .child(self.field("settings-java", "Auto-detect (JAVA_HOME / PATH)", cx))
                    .child(actions);
                content = content
                    .child(
                        div()
                            .pt_1()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Java detection"),
                    )
                    .child(default_java)
                    .child(self.java_chooser(None, true, cx));
            }
            Section::Appearance => {
                content = content.child(self.appearance_view(cx));
            }
            Section::Shortcuts => {
                content = content.child(
                    div()
                        .pt_1()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Shortcuts"),
                );
                content = content.child(self.shortcuts_section(cx));
            }
            Section::Backups => {
                content = content
                    .child(
                        div()
                            .pt_1()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Backups"),
                    )
                    .child(
                        card(&t)
                            .p_4()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child("Backup retention"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.muted_foreground())
                                            .child("Maximum cloud snapshots kept per instance (1–1000)."),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(self.field("settings-retention", "10", cx).w(px(96.0)))
                                    .child(
                                        btn(&t, "Save retention", ButtonVariant::Outline)
                                            .h(px(34.0))
                                            .text_size(px(13.0))
                                            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                                v.save_launcher_settings_form(cx)
                                            })),
                                    ),
                            ),
                    )
                    .child(self.backup_preferences(cx));
            }
            Section::ConfigProfiles => {
                content = content.child(self.config_profiles_section(cx));
            }
            Section::Updates => {
                content = content
                    .child(
                        div()
                            .pt_1()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Updates"),
                    )
                    .child(self.updates_section(cx));
            }
            Section::About => {
                content = content
                    .child(
                        div()
                            .pt_1()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("About"),
                    )
                    .child(
                        card(&t)
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                                format!(
                                    "Industrialis Launcher v{}",
                                    super::updater::running_build().version
                                ),
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(t.muted_foreground())
                                    .child(super::updater::running_build().label()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(t.muted_foreground())
                                    .child("GT New Horizons modpack manager."),
                            )
                            .child(div().text_xs().text_color(t.muted_foreground()).child(
                                format!(
                                    "{} / {}",
                                    std::env::consts::OS,
                                    std::env::consts::ARCH
                                ),
                            )),
                    )
                    .child(
                        card(&t)
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .mb_1()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Launcher actions"),
                            )
                            .child(
                                action_button(&t, "Open launcher data folder", "folder-open")
                                    .debug_selector(|| "about-data-folder".into())
                                    .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                        cx.reveal_path(v.data.paths.base())
                                    })),
                            )
                            .child(
                                action_button(&t, "View on GitHub", "external-link")
                                    .debug_selector(|| "about-github".into())
                                    .on_click(|_, _, cx| {
                                        cx.open_url(
                                    "https://github.com/SergioJuniorCE/industrialis-launcher",
                                )
                                    }),
                            ),
                    );
            }
        }
        if let Some(error) = &self.settings_save_error {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.destructive())
                            .child(error.clone()),
                    )
                    .child(
                        btn(&t, "Retry save", ButtonVariant::Outline)
                            .id("retry-preferences-save")
                            .debug_selector(|| "retry-preferences-save".into())
                            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                v.start_preferences_save(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        btn(&t, "Discard unsaved changes", ButtonVariant::Ghost)
                            .id("discard-preferences-save")
                            .debug_selector(|| "discard-preferences-save".into())
                            .on_click(cx.listener(|v, _: &gpui::ClickEvent, _, cx| {
                                v.discard_failed_preferences(cx);
                            })),
                    ),
            );
        }
        if let Some(error) = &self.preferences_ui.error {
            content = content.child(
                div()
                    .text_xs()
                    .text_color(t.destructive())
                    .child(error.clone()),
            );
        }
        div().flex_1().min_h_0().flex().justify_start().child(
            div()
                .id("launcher-preferences")
                .w_full()
                .h_full()
                .max_w(px(1024.0))
                .min_h_0()
                .px_4()
                .flex()
                .items_stretch()
                .gap_6()
                .child(sidebar)
                .child(
                    div()
                        .id("launcher-preferences-content")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .min_h_0()
                        .overflow_y_scroll()
                        .pt(px(20.0))
                        .pb_4()
                        .child(content),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppData;
    use crate::views::test_support::Fixture;
    use gpui::{size, TestAppContext, VisualTestContext};
    use industrialis_backend::{paths::LauncherPaths, settings};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    #[gpui::test]
    async fn shortcut_capture_persists_and_rejects_reserved_combos(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["a", "b"]);
        let (window, root) = fixture.open(cx, |root| {
            root.tab = super::super::Tab::Settings;
            root.preferences_ui.section = Section::Shortcuts;
            root.preferences_ui.installations = Some(Vec::new());
        });
        Fixture::click(cx, window, "launch-shortcut:0");
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_keystrokes("ctrl-shift-9");
        }
        root.read_with(cx, |v, _| {
            assert_eq!(
                v.data.settings.instance_shortcuts[0].as_deref(),
                Some("ctrl-shift-9")
            );
            assert_eq!(v.preferences_ui.capture_slot, None);
            assert_eq!(v.preferences_ui.shortcut_error, None);
        });
        // Reserved combinations are refused and leave capture armed.
        Fixture::click(cx, window, "launch-shortcut:1");
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_keystrokes("ctrl-s");
        }
        root.read_with(cx, |v, _| {
            assert_eq!(v.preferences_ui.capture_slot, Some(1));
            assert!(v
                .preferences_ui
                .shortcut_error
                .as_deref()
                .is_some_and(|error| error.contains("used by the launcher")));
            assert_eq!(
                v.data.settings.instance_shortcuts[1].as_deref(),
                Some(if cfg!(target_os = "macos") {
                    "cmd-2"
                } else {
                    "ctrl-2"
                })
            );
        });
        fixture
            .until(cx, &root, |v| {
                !v.settings_saving && v.settings_save_pending.is_none()
            })
            .await;
        let saved = fixture
            .rt
            .block_on(settings::load_launcher_settings(&fixture.paths))
            .unwrap();
        assert_eq!(saved.instance_shortcuts[0].as_deref(), Some("ctrl-shift-9"));
        fixture.cleanup();
    }

    #[gpui::test]
    async fn config_profile_editor_lists_the_seed_and_adds_a_draft(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["pack"]);
        let (window, root) = fixture.open(cx, |root| {
            root.tab = super::super::Tab::Settings;
            root.preferences_ui.section = Section::ConfigProfiles;
            root.preferences_ui.installations = Some(Vec::new());
        });
        root.update(cx, |v, cx| v.load_config_profiles(cx));
        fixture
            .until(cx, &root, |v| !v.config_profiles_ui.profiles.is_empty())
            .await;
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            assert!(visual
                .debug_bounds("profile:GTNH quiet defaults")
                .is_some());
        }
        Fixture::click(cx, window, "profile-add");
        root.read_with(cx, |v, _| {
            assert!(v
                .config_profiles_ui
                .profiles
                .iter()
                .any(|profile| profile.name == "New profile"));
            assert_eq!(
                v.config_profiles_ui.selected,
                v.config_profiles_ui.profiles.len() - 1
            );
        });
        fixture.cleanup();
    }

    #[gpui::test]
    async fn tweak_choices_save_and_apply_to_an_instance(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&["pack"]);
        let path = fixture
            .paths
            .instance_dir("pack")
            .unwrap()
            .join(".minecraft/config/findit.cfg");
        let original = "# my settings\r\nS:SearchRadius=16\r\nB:other=true\r\n";
        std::fs::write(&path, original).unwrap();
        let (window, root) = fixture.open(cx, |root| {
            root.tab = super::super::Tab::Settings;
            root.preferences_ui.section = Section::ConfigProfiles;
            root.preferences_ui.installations = Some(Vec::new());
        });
        root.update(cx, |v, cx| v.load_config_profiles(cx));
        fixture
            .until(cx, &root, |v| !v.config_profiles_ui.profiles.is_empty())
            .await;
        Fixture::click(cx, window, "profile-add");
        Fixture::click(cx, window, "tweak-filter-Inventory");
        Fixture::click(cx, window, "tweak-SearchRadius-24");
        Fixture::click(cx, window, "tweak-SearchRadius-32");
        Fixture::click(cx, window, "profile-mode-true");
        Fixture::click(cx, window, "profile-save");
        fixture
            .until(cx, &root, |v| {
                v.config_profiles_ui.profiles.iter().any(|p| {
                    p.name == "New profile" && p.overrides.len() == 1 && p.overrides[0].value == "32"
                })
            })
            .await;
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        root.update(cx, |v, cx| {
            v.review_profile("pack", "New profile", cx)
        });
        fixture.until(cx, &root, |v| v.review_ready("pack")).await;
        root.update(cx, |v, cx| v.confirm_tweaks("pack", cx));
        fixture
            .until(cx, &root, |v| {
                v.data.status.contains("Applied config profile")
            })
            .await;
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            original.replace("16", "32")
        );
        fixture.cleanup();
    }

    #[gpui::test]
    async fn applying_a_profile_from_instance_settings_writes_config_and_records_it(
        cx: &mut TestAppContext,
    ) {
        let fixture = Fixture::new(&["pack"]);
        let minecraft = fixture.paths.instance_dir("pack").unwrap().join(".minecraft");
        std::fs::create_dir_all(minecraft.join("config/GregTech")).unwrap();
        std::fs::write(
            minecraft.join("config/GregTech/Pollution.cfg"),
            "pollution {\n    B:\"Activate Pollution\"=true\n}\n",
        )
        .unwrap();
        std::fs::write(
            fixture.paths.config_profiles_path(),
            serde_json::json!({
                "version": 1,
                "profiles": [{
                    "name": "Quiet",
                    "overrides": [{
                        "file": "config/GregTech/Pollution.cfg",
                        "key": "Activate Pollution",
                        "value": "false"
                    }]
                }]
            })
            .to_string(),
        )
        .unwrap();
        let (_window, root) = fixture.open(cx, |_| {});
        root.update(cx, |v, cx| v.review_profile("pack", "Quiet", cx));
        fixture.until(cx, &root, |v| v.review_ready("pack")).await;
        root.update(cx, |v, cx| v.confirm_tweaks("pack", cx));
        fixture
            .until(cx, &root, |v| {
                v.data.status.contains("Applied config profile")
            })
            .await;
        assert!(std::fs::read_to_string(minecraft.join("config/GregTech/Pollution.cfg"))
            .unwrap()
            .contains("B:\"Activate Pollution\"=false"));
        fixture
            .until(cx, &root, |v| {
                v.data.instances[0].settings.config_profile.as_deref() == Some("Quiet")
            })
            .await;
        fixture.cleanup();
    }

    #[gpui::test]
    async fn failed_save_keeps_latest_edits_blocks_close_and_retries_from_the_ui(
        cx: &mut TestAppContext,
    ) {
        let rt = Arc::new(tokio::runtime::Runtime::new().unwrap());
        cx.executor().allow_parking();
        let dir = std::env::temp_dir().join(format!(
            "industrialis-preference-ui-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = LauncherPaths::new(dir.clone());
        let saved = industrialis_core::launcher_settings::LauncherSettingsData::default();
        rt.block_on(settings::save_launcher_settings(&paths, &saved))
            .unwrap();
        let target = paths.launcher_settings_path();
        let original = std::fs::read(&target).unwrap();
        let original_permissions = std::fs::metadata(&target).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        std::fs::set_permissions(&target, permissions).unwrap();
        let handle = cx.open_window(
            size(px(1100.0), px(750.0)),
            |window, cx: &mut Context<LauncherRoot>| {
                let mut root = LauncherRoot::new(AppData {
                    paths,
                    rt: rt.clone(),
                    instances: vec![],
                    accounts: vec![],
                    settings: saved,
                    default_account_id: None,
                    running: Default::default(),
                    owned_running: Default::default(),
                    logs: Default::default(),
                    launching: Default::default(),
                    status: "Ready".into(),
                });
                root.tab = super::super::Tab::Settings;
                root.preferences_ui.section = Section::About;
                root.preferences_ui.installations = Some(Vec::new());
                let weak = cx.entity().downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.upgrade()
                        .is_none_or(|root| root.update(cx, |root, cx| root.close_allowed(cx)))
                });
                root
            },
        );
        let root = handle.root(cx).unwrap();
        root.update(cx, |v, cx| {
            v.set_theme(ThemeMode::Light, "midnight".into(), cx);
            v.set_theme(ThemeMode::Light, "sandstone".into(), cx);
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while root.update(cx, |v, _| v.settings_saving) {
            cx.run_until_parked();
            assert!(Instant::now() < deadline, "save task did not complete");
            rt.spawn(async { tokio::time::sleep(Duration::from_millis(2)).await })
                .await
                .unwrap();
        }
        root.update(cx, |v, _| {
            assert!(v.settings_save_error.is_some());
            assert_eq!(
                v.settings_save_pending.as_ref().unwrap().theme_preset,
                "sandstone"
            );
        });
        assert_eq!(std::fs::read(&target).unwrap(), original);
        cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        assert!(!visual.simulate_close());
        std::fs::set_permissions(&target, original_permissions).unwrap();
        let retry = visual.debug_bounds("retry-preferences-save").unwrap();
        visual.simulate_click(retry.center(), Default::default());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            visual.run_until_parked();
            let saving = visual.update(|_, cx| root.read(cx).settings_saving);
            if !saving {
                break;
            }
            assert!(Instant::now() < deadline, "retry task did not complete");
            rt.spawn(async { tokio::time::sleep(Duration::from_millis(2)).await })
                .await
                .unwrap();
        }
        visual.update(|_, cx| {
            let v = root.read(cx);
            assert!(v.settings_save_pending.is_none() && v.settings_save_error.is_none());
        });
        let loaded = rt
            .block_on(settings::load_launcher_settings(&LauncherPaths::new(
                dir.clone(),
            )))
            .unwrap();
        assert_eq!(loaded.theme_mode, ThemeMode::Light);
        assert_eq!(loaded.theme_preset, "sandstone");
        // An explicit discard must allow closing without rewriting the file.
        let current_bytes = std::fs::read(&target).unwrap();
        let permissions = std::fs::metadata(&target).unwrap().permissions();
        let mut read_only = permissions.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&target, read_only).unwrap();
        visual.update(|_, cx| {
            root.update(cx, |v, cx| {
                v.set_theme(ThemeMode::Dark, "monochrome".into(), cx)
            })
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            visual.run_until_parked();
            if !visual.update(|_, cx| root.read(cx).settings_saving) {
                break;
            }
            assert!(Instant::now() < deadline, "save task did not complete");
            rt.spawn(async { tokio::time::sleep(Duration::from_millis(2)).await })
                .await
                .unwrap();
        }
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let discard = visual.debug_bounds("discard-preferences-save").unwrap();
        visual.simulate_click(discard.center(), Default::default());
        visual.update(|_, cx| {
            let v = root.read(cx);
            assert!(v.settings_save_pending.is_none() && v.settings_save_error.is_none());
            assert_eq!(v.data.settings.theme_preset, "sandstone");
        });
        assert_eq!(std::fs::read(&target).unwrap(), current_bytes);
        std::fs::set_permissions(&target, permissions).unwrap();
        assert!(visual.simulate_close());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
