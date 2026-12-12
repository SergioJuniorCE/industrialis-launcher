//! Each open instance keeps its own review and one in-memory undo snapshot.
use super::*;
use crate::views::config_profile_ui::ApplyChoice;
use industrialis_backend::{
    config_preview::{self, Preview, Undo},
    config_profiles::{load_profiles, ApplyReport},
    paths::LauncherPaths,
};

#[derive(Default)]
pub(super) struct Review {
    pending: Option<(Preview, Option<String>)>,
    undo: Option<(Undo, Option<Option<String>>)>,
    message: Option<String>,
}

enum Request {
    Review(ApplyChoice),
    Apply(Preview, Option<String>),
    Undo(Undo, Option<Option<String>>),
}

enum Outcome {
    Reviewed(Preview, Option<String>),
    Applied(ApplyReport, Undo, Option<String>),
    Restored(Option<Option<String>>),
}

impl Request {
    async fn run(self, paths: &LauncherPaths, id: &str) -> anyhow::Result<Outcome> {
        match self {
            Self::Review(choice) => {
                let (profile, name) = match choice {
                    ApplyChoice::Custom(profile) => (profile, None),
                    ApplyChoice::Saved(name) => {
                        let profile = load_profiles(paths)
                            .await?
                            .profiles
                            .into_iter()
                            .find(|p| p.name == name)
                            .ok_or_else(|| anyhow::anyhow!("Profile {name:?} no longer exists"))?;
                        (profile, Some(name))
                    }
                };
                Ok(Outcome::Reviewed(
                    config_preview::preview(paths, id, profile).await?,
                    name,
                ))
            }
            Self::Apply(preview, name) => {
                let (report, undo) = config_preview::apply(paths, id, preview).await?;
                Ok(Outcome::Applied(report, undo, name))
            }
            Self::Undo(snapshot, previous) => {
                config_preview::undo(paths, id, snapshot).await?;
                Ok(Outcome::Restored(previous))
            }
        }
    }
}

impl LauncherRoot {
    pub(in crate::views) fn review_profile(
        &mut self,
        id: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        self.ensure_editor(id);
        self.request_tweaks(id, Request::Review(ApplyChoice::Saved(name.into())), cx);
    }

    #[cfg(test)]
    pub(in crate::views) fn review_ready(&self, id: &str) -> bool {
        self.instance_ui
            .editors
            .get(id)
            .is_some_and(|e| e.review.pending.is_some())
    }

    pub(in crate::views) fn confirm_tweaks(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some((preview, name)) = &self.instance_ui.editors[id].review.pending {
            if !preview.changes.is_empty() {
                self.request_tweaks(id, Request::Apply(preview.clone(), name.clone()), cx);
            }
        }
    }

    fn request_tweaks(&mut self, id: &str, request: Request, cx: &mut Context<Self>) {
        if self.instance_is_busy(id) {
            return;
        }
        let id = id.to_string();
        self.after_instance_settings_saved(
            id.clone(),
            move |v, cx| {
                if v.instance_is_busy(&id) || !v.instance_ui.editors.contains_key(&id) {
                    return;
                }
                v.busy.insert(format!("maintenance:{id}"));
                v.data.status = match &request {
                    Request::Review(_) => "Reading configuration…",
                    Request::Apply(..) => "Applying tweaks…",
                    Request::Undo(..) => "Restoring configuration…",
                }
                .into();
                let paths = v.data.paths.clone();
                let rt = v.data.rt.clone();
                cx.notify();
                cx.spawn(async move |view, cx| {
                    let target = id.clone();
                    let result = rt
                        .spawn(async move { request.run(&paths, &target).await })
                        .await
                        .map_err(anyhow::Error::from)
                        .and_then(|r| r);
                    let _ = view.update(cx, |v, cx| {
                        v.busy.remove(&format!("maintenance:{id}"));
                        let Some(editor) = v.instance_ui.editors.get_mut(&id) else {
                            return;
                        };
                        let state = &mut editor.review;
                        let mut update_profile = None;
                        state.pending = None;
                        let message = match result {
                            Ok(Outcome::Reviewed(preview, name)) => {
                                state.pending = Some((preview, name));
                                "Review changes before applying".to_string()
                            }
                            Ok(Outcome::Applied(report, undo, name)) => {
                                let previous = name
                                    .as_ref()
                                    .map(|_| editor.settings.config_profile.clone());
                                state.undo = Some((undo, previous));
                                let summary =
                                    report.summary(name.as_deref().unwrap_or("Instance tweaks"));
                                if name.is_some() {
                                    update_profile = Some(name);
                                } else if report.skipped.is_empty() {
                                    editor.tweaks = TweakDraft::default();
                                }
                                summary
                            }
                            Ok(Outcome::Restored(previous)) => {
                                state.undo = None;
                                update_profile = previous;
                                "Undid tweaks and restored the previous files.".into()
                            }
                            Err(error) => format!("Tweaks failed: {error:#}"),
                        };
                        state.message = Some(message.clone());
                        v.data.status = message;
                        if let Some(profile) = update_profile {
                            v.edit_setting(&id, "config_profile", json!(profile), cx);
                            v.flush_instance_settings(&id, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            },
            cx,
        );
    }

    pub(super) fn tweak_settings(
        &mut self,
        id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = &self.instance_ui.editors[id];
        let state = &editor.review;
        let t = self.theme.clone();
        let target = id.to_string();
        let mut panel = div().flex().flex_col().gap_3();
        if let Some((preview, name)) = &state.pending {
            let label = name.as_deref().unwrap_or("Instance tweaks");
            let back = target.clone();
            let mut actions =
                div()
                    .flex()
                    .gap_2()
                    .child(
                        btn(&t, "Back", ButtonVariant::Outline).on_click(cx.listener(
                            move |v, _: &gpui::ClickEvent, _, cx| {
                                if !v.instance_is_busy(&back) {
                                    let state =
                                        &mut v.instance_ui.editors.get_mut(&back).unwrap().review;
                                    state.pending = None;
                                    state.message = None;
                                    cx.notify();
                                }
                            },
                        )),
                    );
            if !preview.changes.is_empty() {
                actions = actions.child(
                    btn(&t, "Apply changes", ButtonVariant::Primary)
                        .debug_selector(|| "instance-apply-tweaks".into())
                        .when(!enabled, |b| b.opacity(0.5).cursor_default())
                        .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                            v.confirm_tweaks(&target, cx);
                        })),
                );
            }
            panel = panel
                .child(div().text_sm().child(format!(
                    "{label} · {} changes in {} files",
                    preview.changes.len(),
                    preview.report.changed_files
                )))
                .child(actions);
            if preview.changes.is_empty() {
                panel = panel.child("No values need changing.");
            }
            for skip in &preview.report.skipped {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground())
                        .child(format!("Skipped · {skip}")),
                );
            }
            for change in &preview.changes {
                panel = panel.child(
                    crate::ui::card(&t)
                        .flex()
                        .flex_col()
                        .p_3()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground())
                                .child(format!(
                                    "{}/{} · line {}",
                                    change.root, change.file, change.line
                                )),
                        )
                        .child(div().text_sm().child(change.key.clone()))
                        .child(
                            div()
                                .text_sm()
                                .child(format!("{:?} → {:?}", change.before, change.after)),
                        ),
                );
            }
            return panel;
        }
        if let Some(message) = &state.message {
            panel = panel.child(div().text_xs().child(message.clone()));
        }
        if let Some((snapshot, previous)) = &state.undo {
            let undo = snapshot.clone();
            let previous = previous.clone();
            let instance = target.clone();
            panel = panel.child(
                btn(&t, "Undo last change", ButtonVariant::Outline)
                    .debug_selector(|| "instance-undo-tweaks".into())
                    .when(!enabled, |b| b.opacity(0.5).cursor_default())
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        v.request_tweaks(
                            &instance,
                            Request::Undo(undo.clone(), previous.clone()),
                            cx,
                        );
                    })),
            );
        }
        let draft = &editor.tweaks;
        let can_review = enabled && !draft.is_empty();
        panel = panel.child(div().text_sm().child("Choose changes for all worlds in this instance. Unselected settings stay as they are."))
            .child(btn(&t, "Review changes", ButtonVariant::Primary)
                .debug_selector(|| "instance-review-tweaks".into())
                .when(!can_review, |b| b.opacity(0.5).cursor_default())
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    if let Some(choice) = v.instance_ui.editors[&target].tweaks.choice() {
                        v.request_tweaks(&target, Request::Review(choice), cx);
                    }
                })))
            .child(self.guided_tweaks(TweakTarget::Instance(id.into()), draft, cx));
        let applied = editor.settings.config_profile.clone();
        panel.child(self.config_profile_card(id, applied.as_deref(), enabled, cx))
    }
}
