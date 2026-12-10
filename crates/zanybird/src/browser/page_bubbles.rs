//! Small bubbles over the page: the tooltip of the element the pointer rests on, from its title, the message of a form
//! control that did not take what the user entered, and the Paste button that lets a page read the clipboard.

use std::time::Duration;

use gpui::{
    AnyElement, Context, SharedString, Task, Window, anchored, deferred, div, point, prelude::*, px,
};
use gpui_component::{
    Disableable as _, Icon,
    button::{Button, ButtonVariants as _},
};
use gpui_kit_assets::IconName;

use super::Browser;
use crate::{engine::TabId, theme::Theme};

/// How long the pointer rests on an element before its tooltip shows, as long as AppKit waits.
const TOOLTIP_DELAY: Duration = Duration::from_millis(700);
/// How long a form control's message shows, unless another replaces it.
const VALIDATION_MESSAGE_DURATION: Duration = Duration::from_secs(5);

/// How long the Paste button stays disabled after it shows, so that a click or a key press meant for the page can't
/// press it, as in Ladybird's UI.
const PASTE_BUTTON_DELAY: Duration = Duration::from_secs(1);

/// The page asks to read the clipboard, which the user allows with a Paste button where they clicked.
pub(super) struct PastePrompt {
    tab: TabId,
    request: u64,
    position: (f32, f32),
    enabled: bool,
    _timer: Task<()>,
}

/// A bubble over a tab's page, at a position in device pixels of the page.
pub(super) struct PageBubble {
    tab: TabId,
    position: (f32, f32),
    text: SharedString,
    /// Whether it shows yet, as a tooltip waits until the pointer rests.
    shown: bool,
    _timer: Task<()>,
}

impl PastePrompt {
    /// Whether the Paste button can be pressed yet.
    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }
}

impl PageBubble {
    /// What the bubble says, once it shows.
    pub(super) fn shown_text(&self) -> Option<&str> {
        self.shown.then_some(self.text.as_ref())
    }
}

impl Browser {
    pub(super) fn tooltip_changed(
        &mut self,
        tab: TabId,
        position: (f32, f32),
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = text else {
            self.tooltip = None;
            return;
        };
        // The tooltip stays where it is while the pointer moves within the element, as AppKit's does.
        if self
            .tooltip
            .as_ref()
            .is_some_and(|tooltip| tooltip.tab == tab && tooltip.text.as_ref() == text)
        {
            return;
        }
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(TOOLTIP_DELAY).await;
            this.update(cx, |this, cx| {
                if let Some(tooltip) = &mut this.tooltip {
                    tooltip.shown = true;
                }
                cx.notify();
            })
            .ok();
        });
        self.tooltip = Some(PageBubble {
            tab,
            position,
            text: text.into(),
            shown: false,
            _timer: timer,
        });
    }

    pub(super) fn show_validation_message(
        &mut self,
        tab: TabId,
        position: (f32, f32),
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if message.is_empty() {
            self.validation_message = None;
            return;
        }
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(VALIDATION_MESSAGE_DURATION)
                .await;
            this.update(cx, |this, cx| {
                this.validation_message = None;
                cx.notify();
            })
            .ok();
        });
        // A message takes the place of a tooltip, which would cover it.
        self.tooltip = None;
        self.validation_message = Some(PageBubble {
            tab,
            position,
            text: message.into(),
            shown: true,
            _timer: timer,
        });
    }

    pub(super) fn show_paste_prompt(
        &mut self,
        tab: TabId,
        request: u64,
        position: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.answer_paste_prompt(false);
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PASTE_BUTTON_DELAY).await;
            this.update(cx, |this, cx| {
                if let Some(prompt) = &mut this.paste_prompt {
                    prompt.enabled = true;
                }
                cx.notify();
            })
            .ok();
        });
        self.paste_prompt = Some(PastePrompt {
            tab,
            request,
            position,
            enabled: false,
            _timer: timer,
        });
    }

    pub(super) fn cancel_paste_prompt(&mut self, tab: TabId, request: u64) {
        if self
            .paste_prompt
            .as_ref()
            .is_some_and(|prompt| prompt.tab == tab && prompt.request == request)
        {
            self.paste_prompt = None;
        }
    }

    /// Answers the page that asked to read the clipboard, if one did, and takes the button away.
    pub(super) fn answer_paste_prompt(&mut self, accepted: bool) {
        if let Some(prompt) = self.paste_prompt.take()
            && let Some(engine) = &self.engine
        {
            engine.answer_paste(prompt.tab, prompt.request, accepted && prompt.enabled);
        }
    }

    /// Takes away the bubbles of a page that the user goes on in, as by typing, which makes them out of date.
    pub(super) fn dismiss_page_bubbles(&mut self) {
        self.tooltip = None;
        self.validation_message = None;
    }

    /// Whether the tab's page is on screen, in either pane, which its bubbles show over.
    fn shows_page_of(&self, tab: TabId) -> bool {
        self.active_tab == Some(tab) || self.split.as_ref().is_some_and(|split| split.right == tab)
    }

    pub(super) fn render_page_bubbles(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut bubbles = Vec::new();
        if let Some(prompt) = &self.paste_prompt
            && self.shows_page_of(prompt.tab)
            && let Some(position) =
                self.page_to_window(prompt.tab, prompt.position.0, prompt.position.1)
        {
            let card = div()
                .id("paste-prompt")
                .debug_selector(|| "paste-prompt".into())
                .occlude()
                .p_1p5()
                .rounded_lg()
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.answer_paste_prompt(false);
                    cx.notify();
                }))
                .child(
                    Button::new("paste-prompt-paste")
                        .debug_selector(|| "paste-prompt-paste".into())
                        .label("Paste")
                        .primary()
                        .disabled(!prompt.enabled)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.answer_paste_prompt(true);
                            cx.notify();
                        })),
                );
            bubbles.push(
                deferred(
                    anchored()
                        .position(position + point(px(0.), px(8.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(card),
                )
                .with_priority(2)
                .into_any_element(),
            );
        }
        if let Some(message) = &self.validation_message
            && self.shows_page_of(message.tab)
            && let Some(position) =
                self.page_to_window(message.tab, message.position.0, message.position.1)
        {
            let bubble = div()
                .debug_selector(|| "validation-message".into())
                .max_w(px(320.))
                .flex()
                .items_start()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .text_color(theme.text)
                .font_family(".SystemUIFont")
                .text_size(px(13.))
                .child(
                    div()
                        .flex_none()
                        .pt(px(1.))
                        .text_color(theme.warning)
                        .child(Icon::new(IconName::TriangleAlert).size(px(15.))),
                )
                .child(div().whitespace_normal().child(message.text.clone()));
            bubbles.push(
                deferred(
                    anchored()
                        .position(position + point(px(0.), px(4.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(bubble),
                )
                .with_priority(1)
                .into_any_element(),
            );
        }
        if let Some(tooltip) = &self.tooltip
            && tooltip.shown
            && self.shows_page_of(tooltip.tab)
            && let Some(position) =
                self.page_to_window(tooltip.tab, tooltip.position.0, tooltip.position.1)
        {
            let bubble = div()
                .debug_selector(|| "tooltip".into())
                .max_w(px(360.))
                .px_2()
                .py_1()
                .rounded_md()
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .shadow_md()
                .text_color(theme.text)
                .font_family(".SystemUIFont")
                .text_size(px(12.))
                .whitespace_normal()
                .child(tooltip.text.clone());
            bubbles.push(
                deferred(
                    anchored()
                        // Under the pointer, clear of the cursor's arrow.
                        .position(position + point(px(4.), px(20.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(bubble),
                )
                .with_priority(1)
                .into_any_element(),
            );
        }
        bubbles
    }
}
