//! Appearance settings: visual choices first, grouped window controls below.
use super::LauncherRoot;
use crate::{
    theme::{parse_hex, ActiveTheme},
    ui::{btn, button_base, card, icon, mix, segment, segmented_control, ButtonVariant},
};
use gpui::{div, prelude::*, px, relative, Context, Div, FontWeight};
use industrialis_core::{
    launcher_settings::{
        HexBands, HexMode, HexSettings, HexStyle, SpreadCurve, ThemeMode, WindowMaterial,
        HEX_TEXT_LIMIT,
    },
    theme::ThemePreset,
};

pub(super) fn heading(text: &str, theme: &ActiveTheme) -> Div {
    div()
        .relative()
        .text_size(px(13.0))
        .text_color(theme.foreground())
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.to_owned())
        .children(crate::ui::scroll_anchor(text))
}

pub(super) fn setting_row(
    theme: &ActiveTheme,
    title: &str,
    description: &str,
    control: impl gpui::IntoElement,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .p_3()
        .child(
            div()
                .flex_1()
                .min_w(px(160.))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground())
                        .child(description.to_owned()),
                ),
        )
        .child(control)
        .children(crate::ui::scroll_anchor(title))
}

/// Native elements, rather than image assets, keep previews accurate for every
/// built-in, imported, or edited palette.
fn launcher_preview(theme: &ActiveTheme) -> Div {
    div()
        .h(px(110.))
        .w_full()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border())
        .bg(theme.background())
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(18.))
                .bg(theme.card())
                .border_b_1()
                .border_color(theme.border())
                .flex()
                .items_center()
                .px_2()
                .gap_2()
                .child(div().size(px(8.)).rounded_sm().bg(theme.primary()))
                .child(
                    div()
                        .w(px(28.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(theme.foreground()),
                )
                .child(div().flex_1())
                .child(div().w(px(20.)).h(px(7.)).rounded_sm().bg(theme.primary())),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex_1()
                        .p_2()
                        .flex()
                        .gap_2()
                        .children([true, false].map(|selected| {
                            div()
                                .w(px(36.))
                                .h(px(44.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(if selected {
                                    theme.primary()
                                } else {
                                    theme.border()
                                })
                                .bg(theme.card())
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .child(div().size(px(14.)).rounded(px(3.)).bg(if selected {
                                    theme.primary()
                                } else {
                                    theme.secondary()
                                }))
                                .child(
                                    div()
                                        .w(px(20.))
                                        .h(px(3.))
                                        .rounded_full()
                                        .bg(theme.muted_foreground()),
                                )
                        })),
                )
                .child(
                    div()
                        .w(relative(0.42))
                        .p_2()
                        .border_l_1()
                        .border_color(theme.border())
                        .bg(mix(theme.card(), theme.background(), 0.45))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .w(px(36.))
                                        .h(px(5.))
                                        .rounded_full()
                                        .bg(theme.foreground()),
                                )
                                .child(div().w(px(48.)).h(px(4.)).rounded_full().bg(theme.muted()))
                                .child(div().w(px(40.)).h(px(4.)).rounded_full().bg(theme.muted())),
                        )
                        .child(div().h(px(10.)).rounded(px(3.)).bg(theme.primary())),
                ),
        )
}

pub(super) fn theme_swatches(preset: &ThemePreset, selected: bool, theme: &ActiveTheme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap_3()
        .py_2()
        .children(
            [(&preset.light, "sun"), (&preset.dark, "moon")]
                .into_iter()
                .map(|(tokens, glyph)| {
                    let accent = parse_hex(&tokens.primary);
                    let surface = parse_hex(&tokens.background);
                    div()
                        .relative()
                        .size(px(48.))
                        .rounded_full()
                        .p(px(3.))
                        .border_1()
                        .border_color(if selected {
                            theme.primary()
                        } else {
                            theme.border()
                        })
                        .child(div().size_full().rounded_full().bg(gpui::linear_gradient(
                            135.,
                            gpui::linear_color_stop(
                                mix(accent, parse_hex(&tokens.foreground), 0.45),
                                0.,
                            ),
                            gpui::linear_color_stop(surface, 1.),
                        )))
                        .child(
                            div()
                                .absolute()
                                .right(px(-2.))
                                .bottom(px(-2.))
                                .size(px(16.))
                                .rounded_full()
                                .bg(theme.card())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(theme.muted_foreground())
                                .child(icon(glyph, 10.)),
                        )
                }),
        )
}

impl LauncherRoot {
    /// Copy the plate text fields into the settings, trimmed to the stored limit.
    pub(super) fn save_hex_text(&mut self, cx: &mut Context<Self>) {
        let [eyebrow, title, subtitle] = self
            .hex_text
            .clone()
            .map(|field| field.text.chars().take(HEX_TEXT_LIMIT).collect::<String>());
        let hex = &mut self.data.settings.hex_field;
        hex.eyebrow = eyebrow;
        hex.title = title;
        hex.subtitle = subtitle;
        self.persist_launcher_preferences(cx);
    }

    fn hex_controls(&mut self, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let field = self.data.settings.hex_field.clone();
        // One segmented row per enum setting; each click saves immediately.
        fn choices<T: Copy + PartialEq + 'static>(
            t: &ActiveTheme,
            id: &'static str,
            current: T,
            options: &[(T, &'static str)],
            set: fn(&mut HexSettings, T),
            cx: &mut Context<LauncherRoot>,
        ) -> Div {
            segmented_control(t).children(options.iter().map(|&(value, label)| {
                segment(t, label, current == value)
                    .debug_selector(move || format!("{id}:{label}").into())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        set(&mut v.data.settings.hex_field, value);
                        v.persist_launcher_preferences(cx);
                        cx.notify();
                    }))
            }))
        }
        fn toggle(
            t: &ActiveTheme,
            id: &'static str,
            label: &'static str,
            checked: bool,
            set: fn(&mut HexSettings, bool),
            cx: &mut Context<LauncherRoot>,
        ) -> gpui::Stateful<Div> {
            crate::ui::checkbox_with_id(t, id, "", checked)
                .aria_label(label)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |v, _, _, cx| {
                    set(&mut v.data.settings.hex_field, !checked);
                    v.persist_launcher_preferences(cx);
                    cx.notify();
                }))
        }
        let stepper = |value: String,
                       steps: &[(i16, &'static str)],
                       id: &'static str,
                       apply: fn(&mut HexSettings, i16),
                       cx: &mut Context<Self>| {
            // Scope the buttons' ids: both steppers share labels such as "−1".
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .child(value)
                .children(steps.iter().map(|&(step, label)| {
                    btn(&t, label, ButtonVariant::Outline)
                        .h(px(26.))
                        .text_xs()
                        .aria_label(format!("Change {id} by {step}"))
                        .debug_selector(move || format!("{id}:{step}").into())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            apply(&mut v.data.settings.hex_field, step);
                            v.persist_launcher_preferences(cx);
                            cx.notify();
                        }))
                }))
        };
        let modes = choices(
            &t,
            "hex-mode",
            field.mode,
            &[
                (HexMode::Operation, "Operation"),
                (HexMode::Breach, "Breach"),
                (HexMode::Spread, "Spread"),
            ],
            |h, v| h.mode = v,
            cx,
        );
        let style = choices(
            &t,
            "hex-style",
            field.style,
            &[
                (HexStyle::Original, "Original"),
                (HexStyle::Modern, "Modern"),
                (HexStyle::Mono, "Mono"),
            ],
            |h, v| h.style = v,
            cx,
        );
        let bands = choices(
            &t,
            "hex-bands",
            field.bands,
            &[
                (HexBands::Both, "Both"),
                (HexBands::Top, "Top"),
                (HexBands::Bottom, "Bottom"),
                (HexBands::None, "None"),
            ],
            |h, v| h.bands = v,
            cx,
        );
        let intensity = stepper(
            format!("{}%", field.intensity),
            &[(-10, "−10"), (-1, "−1"), (1, "+1"), (10, "+10")],
            "hex-intensity",
            |h, step| h.intensity = (i16::from(h.intensity) + step).clamp(0, 100) as u8,
            cx,
        );
        let mut card = card(&t)
            .flex()
            .flex_col()
            .child(setting_row(&t, "Hex field", "Choose the pattern behind the launcher.", modes))
            .child(setting_row(&t, "Field style", "Original glows; Modern and Mono are flat.", style))
            .child(setting_row(
                &t,
                "Intensity",
                "Adjust the size of the glow or the heat of the spread.",
                intensity,
            ))
            .child(setting_row(&t, "Caution bands", "Choose which warning stripes to show.", bands))
            .child(setting_row(
                &t,
                "Frame",
                "Draw the glowing border along the field's sides.",
                toggle(&t, "hex-frame", "Show field frame", field.frame, |h, v| h.frame = v, cx),
            ))
            .child(setting_row(
                &t,
                "Pointer effects",
                "Light cells under the pointer and ripple on click.",
                toggle(
                    &t,
                    "hex-interactive",
                    "Field pointer effects",
                    field.interactive,
                    |h, v| h.interactive = v,
                    cx,
                ),
            ));
        if field.mode == HexMode::Spread {
            let curve = choices(
                &t,
                "hex-curve",
                field.spread_curve,
                &[
                    (SpreadCurve::Linear, "Linear"),
                    (SpreadCurve::Exponential, "Exponential"),
                    (SpreadCurve::Logistic, "Logistic"),
                    (SpreadCurve::EaseOut, "Ease out"),
                ],
                |h, v| h.spread_curve = v,
                cx,
            );
            let duration = stepper(
                format!("{} s", field.spread_seconds),
                &[(-1, "−1"), (1, "+1")],
                "hex-duration",
                |h, step| h.spread_seconds = (i16::from(h.spread_seconds) + step).clamp(1, 60) as u8,
                cx,
            );
            card = card
                .child(setting_row(&t, "Spread curve", "How the spread speeds up over time.", curve))
                .child(setting_row(&t, "Spread duration", "Seconds to cover the whole field.", duration))
                .child(setting_row(
                    &t,
                    "Repeat spread",
                    "Restart after a short hold instead of staying covered.",
                    toggle(
                        &t,
                        "hex-loop",
                        "Repeat spread",
                        field.spread_loop,
                        |h, v| h.spread_loop = v,
                        cx,
                    ),
                ));
        }
        card = card.child(setting_row(
            &t,
            "Field labels",
            "Show the status plate, tags and alarm behind the workspace.",
            toggle(&t, "hex-labels", "Show field labels", field.labels, |h, v| h.labels = v, cx),
        ));
        if field.labels {
            let fields = div()
                .flex()
                .flex_col()
                .gap_2()
                .w(px(220.))
                .child(self.field("hex-eyebrow", "KESTREL-04", cx))
                .child(self.field("hex-title", "Mode headline", cx))
                .child(self.field("hex-subtitle", "LOAD AT n% OF LIMIT", cx));
            card = card.child(setting_row(
                &t,
                "Plate text",
                "Unit, title and subtitle. Leave a line blank for its default.",
                fields,
            ));
        }
        card.child(setting_row(
            &t,
            "Reduce motion",
            "Freeze the field and warning stripes and disable click ripples.",
            toggle(
                &t,
                "hex-motion",
                "Reduce field motion",
                field.reduce_motion,
                |h, v| h.reduce_motion = v,
                cx,
            ),
        ))
    }
    pub(super) fn appearance_view(&mut self, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let scheme = div().flex().gap_3().children(
            [(ThemeMode::Light, "Light"), (ThemeMode::Dark, "Dark")]
                .into_iter()
                .map(|(mode, label)| {
                    let selected = mode == self.data.settings.theme_mode;
                    let mut preferences = self.data.settings.clone();
                    preferences.theme_mode = mode;
                    let preview = ActiveTheme::from_preferences(&preferences);
                    button_base(&t, "")
                        .id(format!("appearance-mode:{label}"))
                        .debug_selector(move || format!("appearance-mode:{label}").into())
                        .aria_label(format!("{label} color scheme"))
                        .aria_selected(selected)
                        .h_auto()
                        .flex_1()
                        .min_w_0()
                        .p_2()
                        .rounded(t.radius())
                        .border_1()
                        .border_color(if selected { t.primary() } else { t.border() })
                        .bg(t.card())
                        .hover(|style| style.border_color(t.primary()))
                        .flex_col()
                        .items_stretch()
                        .gap_2()
                        .child(launcher_preview(&preview))
                        .child(
                            div()
                                .flex()
                                .justify_center()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .child(label)
                                .when(selected, |row| row.child(icon("check", 12.))),
                        )
                        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                            v.set_theme(mode, v.data.settings.theme_preset.clone(), cx)
                        }))
                }),
        );

        let theme_header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(heading("Themes", &t))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        btn(&t, "Create theme", ButtonVariant::Outline)
                            .h(px(26.))
                            .text_xs()
                            .debug_selector(|| "theme-create".into())
                            .on_click(cx.listener(|v, _, _, cx| v.create_theme_editor(cx))),
                    )
                    .child(self.vsx_theme_button(cx)),
            );

        let material_controls = segmented_control(&t).children(
            [
                (WindowMaterial::Opaque, "Opaque"),
                (WindowMaterial::Frosted, "Frosted glass"),
                (WindowMaterial::Mica, "Mica"),
            ]
            .into_iter()
            .map(|(material, label)| {
                segment(&t, label, self.data.settings.window_material == material)
                    .debug_selector(move || format!("appearance-material:{label}").into())
                    .on_click(cx.listener(move |v, _, _, cx| v.set_window_material(material, cx)))
            }),
        );
        let mut interface = card(&t).flex().flex_col().child(setting_row(
            &t,
            "Window material",
            "Choose a solid surface or a Windows desktop backdrop.",
            material_controls,
        ));
        if self.data.settings.window_material != WindowMaterial::Opaque {
            let opacity = self.data.settings.window_tint_opacity;
            let controls =
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.muted_foreground())
                            .child(format!("{opacity}%")),
                    )
                    .children([(-10i16, "Less"), (10, "More")].into_iter().map(
                        |(delta, label)| {
                            let enabled = if delta < 0 {
                                opacity > 20
                            } else {
                                opacity < 90
                            };
                            btn(&t, label, ButtonVariant::Outline)
                                .h(px(26.))
                                .text_xs()
                                .tab_stop(enabled)
                                .aria_label(format!("{label} glass opacity"))
                                .when(!enabled, |b| b.opacity(0.4).cursor_default())
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if enabled {
                                        v.data.settings.window_tint_opacity =
                                            (i16::from(opacity) + delta).clamp(20, 90) as u8;
                                        v.persist_launcher_preferences(cx);
                                        cx.notify();
                                    }
                                }))
                        },
                    ));
            interface = interface.child(div().border_t_1().border_color(t.border()).child(
                setting_row(
                    &t,
                    "Glass opacity",
                    "Higher values make the launcher surface more solid.",
                    controls,
                ),
            ));
        }
        interface = interface.child(
            div()
                .px_3()
                .pb_3()
                .text_xs()
                .text_color(t.muted_foreground())
                .child(self.backdrop.fallback.clone().unwrap_or_else(|| {
                    "Frosted glass and Mica require Windows 11 22H2 or later.".into()
                })),
        );

        let maximized = self.data.settings.window.launch_maximized;
        let dimensions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.field("settings-width", "1100", cx).w(px(78.)))
            .child(div().text_xs().text_color(t.muted_foreground()).child("×"))
            .child(self.field("settings-height", "750", cx).w(px(78.)))
            .child(
                btn(&t, "Save window size", ButtonVariant::Outline)
                    .h(px(28.))
                    .text_xs()
                    .on_click(cx.listener(|v, _, _, cx| v.save_launcher_settings_form(cx))),
            );
        let window_settings = card(&t)
            .flex()
            .flex_col()
            .child(setting_row(
                &t,
                "Start maximized",
                "Open the launcher using the full screen area.",
                crate::ui::checkbox(&t, "", maximized)
                    .aria_label("Start launcher maximized")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.data.settings.window.launch_maximized =
                            !v.data.settings.window.launch_maximized;
                        v.save_launcher_settings_form(cx);
                    })),
            ))
            .child(
                div()
                    .border_t_1()
                    .border_color(t.border())
                    .child(setting_row(
                        &t,
                        "Window size",
                        "Default width and height in pixels when restored.",
                        dimensions,
                    )),
            );

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .pt_1()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Appearance"),
            )
            .child(heading("Color scheme", &t))
            .child(scheme)
            .when(t.preset_id == "evangelion", |el| {
                el.child(self.hex_controls(cx))
            })
            .child(div().mt_3().child(theme_header))
            .child(self.theme_gallery(cx))
            .child(self.openvsx_theme_browser(cx))
            .child(self.custom_theme_controls(cx))
            .child(div().mt_3().child(heading("Interface", &t)))
            .child(interface)
            .child(div().mt_3().child(heading("Launcher window", &t)))
            .child(window_settings)
    }
}
