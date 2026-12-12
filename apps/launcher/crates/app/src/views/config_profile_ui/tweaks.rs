//! GTNH 2.9.2 key mappings adapted from creativitRy/gtnh-tweaks
//! (9e19d7f933a77cb3729e8b7cf8cfadfd1d93fca7, Apache-2.0).
//! A choice sets every listed key to the same value. Profiles remain the
//! only persisted representation, including for hand-edited overrides.
use super::{FieldState, LauncherRoot, ProfileRow};
use crate::ui::{btn, tint, ButtonVariant};
use gpui::{div, prelude::*, px, Context, Div, FontWeight};

struct Tweak {
    group: &'static str,
    title: &'static str,
    detail: &'static str,
    file: &'static str,
    keys: &'static [&'static str],
    choices: &'static [(&'static str, &'static str)],
}

const SERVER: &str = "serverutilities/serverutilities.cfg";
const ENABLE: &[(&str, &str)] = &[("Add", "true")];
const DISABLE: &[(&str, &str)] = &[("Add", "false")];

const TWEAKS: &[Tweak] = &[
    Tweak {
        group: "World",
        title: "Disable pollution",
        detail: "Turn off GregTech pollution from machines and other sources.",
        file: "config/GregTech/Pollution.cfg",
        keys: &["Activate Pollution"],
        choices: DISABLE,
    },
    Tweak {
        group: "World",
        title: "Remove underground dirt and gravel",
        detail: "Skip both pocket types in newly generated terrain.",
        file: "config/GregTech/WorldGeneration.cfg",
        keys: &["generateUndergroundDirtGen", "generateUndergroundGravelGen"],
        choices: DISABLE,
    },
    Tweak {
        group: "World",
        title: "Disable Forestry butterflies",
        detail: "Prevent butterflies from spawning during tree breeding.",
        file: "config/forestry/common.cfg",
        keys: &["disable.butterfly"],
        choices: ENABLE,
    },
    Tweak {
        group: "World",
        title: "Disable machine explosions",
        detail: "Prevent GregTech machines from exploding.",
        file: "config/GregTech/GregTech.cfg",
        keys: &["machineExplosions"],
        choices: DISABLE,
    },
    Tweak {
        group: "World",
        title: "Thaumcraft wuss mode",
        detail: "Disable the effects of warp. Outside Stargate rules.",
        file: "config/Thaumcraft.cfg",
        keys: &["wuss_mode"],
        choices: ENABLE,
    },
    Tweak {
        group: "Inventory",
        title: "Item search radius",
        detail: "How far T searches nearby inventories, in blocks. The pack default is 16.",
        file: "config/findit.cfg",
        keys: &["SearchRadius"],
        choices: &[("24", "24"), ("32", "32")],
    },
    Tweak {
        group: "Inventory",
        title: "Ender chest size",
        detail: "Set the storage grid for EnderStorage chests. 6 × 9 falls outside Stargate rules.",
        file: "config/EnderStorage.cfg",
        keys: &["item.storage-size"],
        choices: &[("3 × 9", "1"), ("6 × 9", "2")],
    },
    Tweak {
        group: "Inventory",
        title: "Detailed item tooltips",
        detail: "Show burn time and internal names. Use F3+H for fluid and ore dictionary details.",
        file: "config/neiintegration.cfg",
        keys: &[
            "Burn Time",
            "Fluid Registry Info",
            "Fluid Registry Info Advanced",
            "Internal Name",
            "Ore Dictionary Names",
            "Ore Dictionary Names Advanced",
        ],
        choices: ENABLE,
    },
    Tweak {
        group: "Client",
        title: "Borderless fullscreen",
        detail: "Keep the game visible when switching windows in fullscreen.",
        file: "config/lwjgl3ify.cfg",
        keys: &["borderless"],
        choices: ENABLE,
    },
    Tweak {
        group: "Client",
        title: "Neutral blood moon lighting",
        detail: "Remove the red tint while keeping the blood moon event.",
        file: "config/RandomThings.cfg",
        keys: &["BloodMoonRedLight"],
        choices: DISABLE,
    },
    Tweak {
        group: "Client",
        title: "Mute the Item Dislocator",
        detail: "Silence item pickup sounds from Draconic Evolution’s magnet.",
        file: "config/DraconicEvolution.cfg",
        keys: &["Item Dislocator Disable Sound"],
        choices: ENABLE,
    },
    Tweak {
        group: "Server",
        title: "Players needed to sleep",
        detail: "Set how many players must sleep to skip the night.",
        file: SERVER,
        keys: &["player_sleeping_percentage"],
        choices: &[("One", "0"), ("30%", "30"), ("50%", "50"), ("100%", "100")],
    },
    Tweak {
        group: "Server",
        title: "Backup interval",
        detail: "Set how often ServerUtilities saves a world backup.",
        file: SERVER,
        keys: &["backup_timer"],
        choices: &[("1 h", "60m"), ("2 h", "120m"), ("4 h", "240m")],
    },
    Tweak {
        group: "Server",
        title: "Backups to keep",
        detail: "Older backups are deleted when this limit is reached.",
        file: SERVER,
        keys: &["backups_to_keep"],
        choices: &[("12", "12"), ("24", "24"), ("36", "36")],
    },
];

#[derive(Default)]
pub(super) struct Browser {
    pub(super) raw: bool,
    filter: &'static str,
    pub(super) search: String,
}

#[derive(Debug, PartialEq)]
enum Selection {
    Absent,
    Selected(&'static str),
    Custom,
}

impl Tweak {
    fn owns(&self, row: &ProfileRow) -> bool {
        self.keys.contains(&row.key.text.trim())
            && row.file.text.trim().replace('\\', "/") == self.file
    }

    fn selection(&self, rows: &[ProfileRow]) -> Selection {
        let matches: Vec<_> = rows.iter().filter(|row| self.owns(row)).collect();
        if matches.is_empty() {
            return Selection::Absent;
        }
        if matches.len() == self.keys.len()
            && self
                .keys
                .iter()
                .all(|key| matches.iter().any(|r| r.key.text.trim() == *key))
        {
            for &(_, value) in self.choices {
                if matches.iter().all(|r| r.value.text == value) {
                    return Selection::Selected(value);
                }
            }
        }
        Selection::Custom
    }

    fn set(&self, rows: &mut Vec<ProfileRow>, choice: Option<&str>) {
        if self.selection(rows) == Selection::Custom {
            return;
        }
        rows.retain(|row| !self.owns(row));
        if let Some(value) = choice {
            rows.extend(self.keys.iter().map(|key| ProfileRow {
                file: FieldState::new(self.file),
                key: FieldState::new(key),
                value: FieldState::new(value),
            }));
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(in crate::views) struct TweakDraft {
    rows: Vec<ProfileRow>,
    filter: &'static str,
}

impl TweakDraft {
    pub(in crate::views) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(in crate::views) fn choice(&self) -> Option<super::ApplyChoice> {
        if self.rows.is_empty() {
            return None;
        }
        Some(super::ApplyChoice::Custom(super::ConfigProfile {
            name: "Instance tweaks".into(),
            overrides: self
                .rows
                .iter()
                .map(|r| super::ConfigOverride {
                    file: r.file.text.clone(),
                    key: r.key.text.clone(),
                    value: r.value.text.clone(),
                })
                .collect(),
        }))
    }
}

#[derive(Clone)]
pub(in crate::views) enum Target {
    Profile,
    Install,
    Instance(String),
}

impl LauncherRoot {
    fn edit_tweaks(
        &mut self,
        target: &Target,
        change: impl FnOnce(&mut Vec<ProfileRow>, &mut &'static str),
    ) {
        let draft = match target {
            Target::Profile => {
                let ui = &mut self.config_profiles_ui;
                if ui.loading || ui.saving {
                    return;
                }
                let before = ui.browser.filter;
                change(&mut ui.rows, &mut ui.browser.filter);
                if before == ui.browser.filter {
                    ui.status = Some("Unsaved changes".into());
                }
                return;
            }
            Target::Install => {
                let Some(crate::views::Dialog::NewInstance(d)) = &mut self.dialog else {
                    return;
                };
                &mut d.tweaks
            }
            Target::Instance(id) => {
                if self.instance_is_busy(id) {
                    return;
                }
                let Some(draft) = self.instance_tweaks_mut(id) else {
                    return;
                };
                draft
            }
        };
        change(&mut draft.rows, &mut draft.filter);
    }

    pub(in crate::views) fn guided_tweaks(
        &self,
        target: Target,
        draft: &TweakDraft,
        cx: &mut Context<Self>,
    ) -> Div {
        self.tweak_list(target, &draft.rows, draft.filter, "", None, cx)
    }

    pub(super) fn tweak_browser(&mut self, cx: &mut Context<Self>) -> Div {
        let search = self.profile_field(
            "tweak-search".into(),
            "Search tweaks, mods or keys…",
            "Search GTNH tweaks",
            cx,
        );
        let ui = &self.config_profiles_ui;
        let query = ui.browser.search.trim().to_lowercase();
        self.tweak_list(
            Target::Profile,
            &ui.rows,
            ui.browser.filter,
            &query,
            Some(search),
            cx,
        )
    }

    fn tweak_list(
        &self,
        target: Target,
        rows: &[ProfileRow],
        filter: &str,
        query: &str,
        search: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme.clone();
        let catalog: Vec<_> = TWEAKS.iter().map(|t| (t, t.selection(rows))).collect();
        let mut selected_count = 0;
        let mut extra = rows.len();
        for (tweak, selection) in &catalog {
            if matches!(selection, Selection::Selected(_)) {
                selected_count += 1;
                extra -= tweak.keys.len();
            }
        }
        let mut filters = div().flex().flex_wrap().gap_1();
        for group in ["", "World", "Inventory", "Client", "Server", "Selected"] {
            let label = if group.is_empty() { "All" } else { group };
            let target = target.clone();
            let current = group == filter;
            filters = filters.child(
                btn(
                    &t,
                    label,
                    if group == filter {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    },
                )
                .id(format!("tweak-filter-{label}"))
                .debug_selector(move || format!("tweak-filter-{label}").into())
                .text_xs()
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    if !current {
                        v.edit_tweaks(&target, |_, f| *f = group);
                    }
                    cx.notify();
                })),
            );
        }
        let mut list = div().flex().flex_col().gap_2();
        if let Some(search) = search {
            list = list.child(div().flex().items_center().justify_between()
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{selected_count} tweaks selected · {extra} other overrides")))
                .child(btn(&t, "GTNH Tweaks website ↗", ButtonVariant::Ghost).text_xs()
                    .on_click(|_, _, cx| cx.open_url("https://gtnh-tweaks.ctry.dev/?v=2.9.2&q=iwCAe30D"))))
            .child(div().text_xs().text_color(t.muted_foreground()).child(
                "GTNH 2.9.2  ·  Removing a tweak stops future edits. It won't restore values already applied."))
            .child(div().flex().child(search));
        } else {
            list = list.child(div().text_xs().text_color(t.muted_foreground())
                .child(format!("{selected_count} selected · Designed for GTNH 2.9.2. Missing settings are skipped.")));
        }
        list = list.child(filters);
        let mut count = 0;
        for (tweak, selection) in catalog {
            let selected = matches!(selection, Selection::Selected(_));
            if !(filter.is_empty() || filter == tweak.group || (filter == "Selected" && selected)) {
                continue;
            }
            if !query.is_empty()
                && ![tweak.title, tweak.detail, tweak.file]
                    .into_iter()
                    .chain(tweak.keys.iter().copied())
                    .any(|s| s.to_lowercase().contains(query))
            {
                continue;
            }
            count += 1;
            let mut controls = div().flex().flex_wrap().items_center().gap_1();
            if selection == Selection::Custom {
                controls = controls.child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground())
                        .child("Custom values · Edit in Overrides"),
                );
            } else {
                for &(label, value) in tweak.choices {
                    let active = selection == Selection::Selected(value);
                    if active && tweak.choices.len() == 1 {
                        continue;
                    }
                    controls = controls.child(self.tweak_button(
                        target.clone(),
                        tweak,
                        label,
                        Some(value),
                        active,
                        cx,
                    ));
                }
                if selected {
                    controls = controls.child(self.tweak_button(
                        target.clone(),
                        tweak,
                        "Remove",
                        None,
                        false,
                        cx,
                    ));
                }
            }
            let mut info = div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_sm()
                        .child(tweak.title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground())
                        .child(tweak.detail),
                );
            if let Selection::Selected(value) = selection {
                info = info.child(div().text_xs().text_color(t.primary()).child(format!(
                    "{}  ·  {} = {value}",
                    tweak.file,
                    tweak.keys.join(", ")
                )));
            }
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(if selected {
                        tint(t.primary(), 0.55)
                    } else {
                        t.border()
                    })
                    .when(selected, |row| row.bg(tint(t.primary(), 0.06)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(info)
                            .child(controls),
                    ),
            );
        }
        if count == 0 {
            list = list.child(
                div()
                    .p_3()
                    .text_sm()
                    .text_color(t.muted_foreground())
                    .child("No matching tweaks. Try another category or search."),
            );
        }
        list
    }

    fn tweak_button(
        &self,
        target: Target,
        tweak: &'static Tweak,
        label: &'static str,
        choice: Option<&'static str>,
        active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = format!("tweak-{}-{}", tweak.keys[0], choice.unwrap_or("remove"));
        btn(
            &self.theme,
            label,
            if active {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Outline
            },
        )
        .id(id.clone())
        .debug_selector(move || id.clone().into())
        .aria_label(format!("{} {label}", tweak.title))
        .text_xs()
        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
            if active {
                return;
            }
            v.edit_tweaks(&target, |rows, _| tweak.set(rows, choice));
            cx.notify();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ConfigProfilesUi;
    use super::*;

    #[test]
    fn choices_round_trip_through_profiles_without_duplicates() {
        let mut ui = ConfigProfilesUi::default();
        for tweak in TWEAKS {
            assert_eq!(tweak.selection(&ui.rows), Selection::Absent);
            let previous = ui.rows.len();
            for &(_, value) in tweak.choices {
                tweak.set(&mut ui.rows, Some(value));
                ui.profiles = vec![ui.draft()];
                ui.select(0);
                assert_eq!(tweak.selection(&ui.rows), Selection::Selected(value));
                assert_eq!(ui.rows.len(), previous + tweak.keys.len());
            }
        }
        for tweak in TWEAKS {
            assert!(matches!(tweak.selection(&ui.rows), Selection::Selected(_)));
            tweak.set(&mut ui.rows, None);
        }
        assert!(ui.rows.is_empty());
    }

    #[test]
    fn incomplete_duplicate_and_custom_overrides_survive_catalog_actions() {
        let tweak = TWEAKS.iter().find(|t| t.keys.len() == 2).unwrap();
        let mut ui = ConfigProfilesUi::default();
        for keys in [vec![0], vec![0, 0], vec![0, 1]] {
            ui.rows = keys
                .iter()
                .map(|&index| ProfileRow {
                    file: FieldState::new(tweak.file),
                    key: FieldState::new(tweak.keys[index]),
                    value: FieldState::new(if index == 0 { "false" } else { "true" }),
                })
                .collect();
            let original = ui.draft();
            assert_eq!(tweak.selection(&ui.rows), Selection::Custom);
            tweak.set(&mut ui.rows, Some("false"));
            tweak.set(&mut ui.rows, None);
            assert_eq!(ui.draft(), original);
        }
    }
}
