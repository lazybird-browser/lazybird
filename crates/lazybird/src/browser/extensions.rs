//! Ladybird's own about:extensions page lists and manages the installed extensions. This module only gets the file of
//! an extension and asks the user before Ladybird installs it or gives it more permissions.

pub(super) mod buttons;
pub(super) mod sidebar;
pub(super) mod windows;

use gpui::{
    AnyElement, Context, FocusHandle, KeyDownEvent, MouseButton, Window, deferred, div, prelude::*,
    px,
};
use gpui_component::{
    Disableable as _,
    button::{Button, ButtonVariants as _},
};

use super::{Browser, prompts::click_delay::ClickDelay};
use crate::{
    engine::{ExtensionPrompt, ExtensionPromptKind, TabId},
    theme::Theme,
};

const FIREFOX_ADD_ONS_SITE: &str = "https://addons.mozilla.org/";
const FIREFOX_ADD_ONS_HOME: &str = "https://addons.mozilla.org/en-US/firefox/";
const FIREFOX_ADD_ONS_SITE_SCRIPT: &str = include_str!("scripts/firefox_add_ons_site.js");

/// Whether the URL is that of an extension's file on the Firefox add-ons site. `url` is as the engine serialized it.
pub(crate) fn is_firefox_add_on_file(url: &str) -> bool {
    url.strip_prefix(FIREFOX_ADD_ONS_SITE).is_some_and(|rest| {
        let path = rest.split(['?', '#']).next().unwrap_or_default();
        path.contains("downloads/") && path.ends_with(".xpi")
    })
}

pub(super) struct ExtensionPromptState {
    prompt: ExtensionPrompt,
    focus: FocusHandle,
    click_delay: ClickDelay,
}

impl Browser {
    pub(super) fn open_firefox_add_ons_site(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab(FIREFOX_ADD_ONS_HOME, window, cx);
    }

    /// Lets the user install extensions from the page, if it is one of the Firefox add-ons site. The script does nothing
    /// on a page that has it already.
    pub(super) fn adapt_firefox_add_ons_site(&self, tab: TabId) {
        if let Some(engine) = &self.engine
            && self.tabs.iter().any(|candidate| {
                candidate.id == tab && candidate.url.starts_with(FIREFOX_ADD_ONS_SITE)
            })
        {
            engine.run_script(tab, FIREFOX_ADD_ONS_SITE_SCRIPT);
        }
    }

    pub(super) fn choose_extension_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        // AppKit runs the events of the app while the panel shows. So the panel opens from its own task, outside of any
        // update.
        cx.spawn_in(window, async move |_, cx| {
            let accept = vec![".xpi".to_owned(), ".zip".to_owned()];
            let paths = crate::open_panel::choose_files(false, accept, "Install", cx).await;
            if let Some(path) = paths.first() {
                engine.install_extension(path);
            }
        })
        .detach();
    }

    pub(super) fn show_extension_prompt(
        &mut self,
        prompt: ExtensionPrompt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Only one prompt shows at a time. A new prompt replaces a prompt that the user did not answer, and the browser
        // declines that prompt.
        if let Some(previous) = self.extension_prompt.take()
            && let Some(engine) = &self.engine
        {
            engine.answer_extension_prompt(previous.prompt.kind, previous.prompt.request, false);
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.extension_prompt = Some(ExtensionPromptState {
            prompt,
            focus,
            click_delay: ClickDelay::start(cx),
        });
        cx.notify();
    }

    pub(super) fn extension_permission_prompt_withdrawn(
        &mut self,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The IDs of installs and of permissions count separately.
        let Some(state) = self.extension_prompt.take_if(|state| {
            state.prompt.kind == ExtensionPromptKind::Permissions && state.prompt.request == request
        }) else {
            return;
        };
        if state.focus.contains_focused(window, cx) {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    /// The title of the prompt that shows.
    pub(super) fn automation_extension_prompt(&self) -> Option<&str> {
        let state = self.extension_prompt.as_ref()?;
        Some(&state.prompt.title)
    }

    fn answer_extension_prompt(
        &mut self,
        accepted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.extension_prompt.take() else {
            return;
        };
        if let Some(engine) = &self.engine {
            engine.answer_extension_prompt(state.prompt.kind, state.prompt.request, accepted);
        }
        self.focus_page(window, cx);
        cx.notify();
    }

    pub(super) fn render_extension_prompt(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = self.extension_prompt.as_ref()?;
        let prompt = &state.prompt;
        let lines = prompt.lines.iter().map(|(is_heading, text)| {
            if *is_heading {
                div()
                    .pt_2()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(text.clone())
            } else {
                div()
                    .pl_3()
                    .text_color(theme.muted_text)
                    .child(format!("\u{2022} {text}"))
            }
        });
        Some(
            deferred(
                div()
                    .id("extension-prompt-scrim")
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(80.))
                    .bg(gpui::black().opacity(if theme.is_dark { 0.45 } else { 0.2 }))
                    .occlude()
                    .child(
                        div()
                            .id("extension-prompt")
                            .debug_selector(|| "extension-prompt".into())
                            .track_focus(&state.focus)
                            .w(px(460.))
                            .max_h(px(560.))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .rounded_xl()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_2xl()
                            .text_color(theme.text)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            // Enter does not accept the prompt. A key press that the user meant for the page could
                            // otherwise give the extension its permissions.
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "escape" {
                                    this.answer_extension_prompt(false, window, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(prompt.title.clone()),
                            )
                            .when_some(prompt.subtitle.clone(), |this, subtitle| {
                                this.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_text)
                                        .child(subtitle),
                                )
                            })
                            .child(
                                div()
                                    .id("extension-prompt-body")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().child(prompt.intro.clone()))
                                    .children(lines),
                            )
                            .when_some(prompt.notice.clone(), |this, notice| {
                                this.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.warning)
                                        .child(notice),
                                )
                            })
                            .child(
                                div()
                                    .pt_2()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("extension-cancel")
                                            .debug_selector(|| "extension-cancel".into())
                                            .label("Cancel")
                                            .ghost()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.answer_extension_prompt(false, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("extension-accept")
                                            .debug_selector(|| "extension-accept".into())
                                            .label(prompt.accept_label.clone())
                                            .primary()
                                            .disabled(!state.click_delay.is_over())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                // The prompt can be a newer one than the button was drawn for.
                                                if this.extension_prompt.as_ref().is_some_and(
                                                    |state| state.click_delay.is_over(),
                                                ) {
                                                    this.answer_extension_prompt(true, window, cx)
                                                }
                                            })),
                                    ),
                            ),
                    ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }
}
