//! Per-instance artwork for the daybreak header.
use super::*;
use industrialis_backend::backgrounds;

const SCENES: [(&str, &str); 4] = [
    ("dawn.jpg", "Dawn"),
    ("dusk.jpg", "Dusk"),
    ("night.jpg", "Night"),
    ("eclipse.jpg", "Eclipse"),
];

// A stable scene per world keeps covers recognizable after sorting or filtering.
fn fallback_scene(id: &str) -> &'static str {
    let hash = id.bytes().fold(0u32, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as u32)
    });
    SCENES[hash as usize % SCENES.len()].0
}

impl LauncherRoot {
    pub(in crate::views) fn header_image(&self, id: &str) -> gpui::Img {
        let choice = self.workspace_ui.backgrounds.get(id).map(String::as_str);
        if let Some(path) = choice.and_then(|key| backgrounds::path(&self.data.paths, key)) {
            return img(path).with_fallback(|| {
                img("dawn.jpg")
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .into_any_element()
            });
        }
        let asset = SCENES
            .iter()
            .find(|(key, _)| Some(*key) == choice)
            .map(|entry| entry.0)
            .unwrap_or_else(|| fallback_scene(id));
        img(asset)
    }

    pub(super) fn background_button(
        &self,
        info: &InstanceInfo,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id = info.id.clone();
        icon_btn(&self.theme, "image", ButtonVariant::Ghost)
            .debug_selector(|| "change-background".into())
            .aria_label("Change instance background")
            .size(px(32.))
            .bg(rgba(0x070914aa))
            .text_color(rgb(0xffffff))
            .on_click(cx.listener(move |v, e: &gpui::ClickEvent, _, cx| {
                v.workspace_ui.background_error = None;
                v.workspace_ui.menu = Some((MenuTarget::Background(id.clone()), e.position()));
                cx.notify();
            }))
    }

    pub(super) fn background_menu(
        &self,
        id: &str,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Deferred {
        let t = &self.theme;
        let current = self
            .workspace_ui
            .backgrounds
            .get(id)
            .map(String::as_str)
            .unwrap_or_else(|| fallback_scene(id));
        let mut body = div().flex().flex_col().gap_1().child(
            div()
                .px_2()
                .py_1()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Instance background"),
        );
        let mut choices: Vec<_> = SCENES
            .iter()
            .map(|&(key, label)| (key.to_owned(), label, img(key)))
            .collect();
        if let Some(key) = self.workspace_ui.custom_images.get(id) {
            if let Some(path) = backgrounds::path(&self.data.paths, key) {
                choices.push((key.clone(), "My image", img(path)));
            }
        }
        for (key, label, preview) in choices {
            let id = id.to_owned();
            let selected = key == current;
            body = body.child(
                btn(t, "", ButtonVariant::MenuItem)
                    .id(format!("background-{label}"))
                    .debug_selector(move || format!("background-{label}").into())
                    .aria_label(label)
                    .w_full()
                    .h(px(46.))
                    .px_2()
                    .gap_2()
                    .justify_start()
                    .when(selected, |b| b.bg(mix(t.primary(), t.card(), 0.14)))
                    .child(
                        preview
                            .w(px(72.))
                            .h(px(36.))
                            .rounded(px(4.))
                            .object_fit(gpui::ObjectFit::Cover),
                    )
                    .child(div().flex_1().text_size(px(13.)).child(label))
                    .when(selected, |b| b.child(icon("check", 14.)))
                    .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                        v.workspace_ui.backgrounds.insert(id.clone(), key.clone());
                        v.workspace_ui.menu = None;
                        v.save_workspace(cx);
                        cx.notify();
                    })),
            );
        }
        let target = id.to_owned();
        let busy = self.workspace_ui.importing;
        body = body
            .child(
                btn(
                    t,
                    if busy {
                        "Importing…"
                    } else {
                        "Choose image…"
                    },
                    ButtonVariant::Outline,
                )
                .debug_selector(|| "background-import".into())
                .w_full()
                .on_click(cx.listener(move |v, _: &gpui::ClickEvent, _, cx| {
                    if !v.workspace_ui.importing {
                        v.browse_background(target.clone(), position, cx);
                    }
                })),
            )
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(11.))
                    .text_color(t.muted_foreground())
                    .child("PNG, JPEG or WebP · Up to 32 MB"),
            );
        if let Some(error) = &self.workspace_ui.background_error {
            body = body.child(
                div()
                    .px_2()
                    .text_size(px(12.))
                    .text_color(t.destructive())
                    .child(error.clone()),
            );
        }
        self.library_menu_overlay(body, position, 424., window, cx)
    }

    fn browse_background(&mut self, id: String, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.workspace_ui.importing = true;
        self.workspace_ui.background_error = None;
        self.workspace_ui.menu = None;
        let paths = self.data.paths.clone();
        let rt = self.data.rt.clone();
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose instance background".into()),
        });
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = async {
                let Some(source) = picker.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok::<_, anyhow::Error>(None);
                };
                Ok(Some(rt.spawn(backgrounds::import(paths, source)).await??))
            }
            .await;
            let _ = view.update(cx, |v, cx| {
                v.workspace_ui.importing = false;
                match result {
                    Ok(Some(key)) => {
                        v.workspace_ui.custom_images.insert(id.clone(), key.clone());
                        v.workspace_ui.backgrounds.insert(id, key);
                        v.save_workspace(cx);
                    }
                    Ok(None) => {}
                    Err(err) => {
                        let message = format!("Could not load image. {err}");
                        v.data.status = message.clone();
                        v.workspace_ui.background_error = Some(message);
                        if v.selected_id.as_deref() == Some(&id)
                            && v.tab == super::super::Tab::Instances
                        {
                            v.workspace_ui.menu = Some((MenuTarget::Background(id), position));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
