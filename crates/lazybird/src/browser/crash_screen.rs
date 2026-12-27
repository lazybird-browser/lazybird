//! What a tab shows after its page crashed. Ladybird leaves this screen to its UI.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use gpui_component::{
    Icon,
    button::{Button, ButtonVariants as _},
};
use gpui_kit_assets::IconName;

use super::{Browser, Tab};
use crate::{
    engine::{PageCrash, PasskeyAnswer, TabId},
    theme::Theme,
};

impl Browser {
    pub(super) fn page_crash_changed(
        &mut self,
        tab: TabId,
        crash: Option<PageCrash>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.tab_mut(tab) else {
            return;
        };
        state.crash = crash;
        cx.notify();
        if crash.is_none() {
            return;
        }
        // The bridge withdraws the permission prompts.
        state.hovered_link = None;
        let passkey_request = state.passkey.as_ref().map(|state| state.prompt().request);
        self.drop_dialog_of_crashed_page(tab, window, cx);
        if let Some(request) = passkey_request {
            self.answer_passkey_prompt(tab, request, PasskeyAnswer::Nothing, window, cx);
        }
        self.page_closed_select_dropdown(tab, cx);
        self.dismiss_page_bubbles_of(tab);
        self.close_screenshot_of(tab, window, cx);
        self.reset_reader_view(tab, cx);
        if self
            .pointer_lock
            .as_ref()
            .is_some_and(|lock| lock.tab() == tab)
        {
            self.release_pointer_lock(false, cx);
        }
    }

    pub(super) fn render_crash_screen(
        &self,
        tab: &Tab,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, explanation) = match tab.crash? {
            PageCrash::Crashed => (
                "This tab crashed",
                "Something went wrong while showing this page. Your other tabs are fine.",
            ),
            PageCrash::OutOfMemory => (
                "This tab ran out of memory",
                "This page used too much memory, so it was stopped.",
            ),
        };
        let id = tab.id;
        Some(
            div()
                .id(("crash-screen", id))
                .debug_selector(move || format!("crash-screen-{id}"))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .cursor_default()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .p_4()
                .bg(theme.sidebar)
                .text_color(theme.text)
                .child(
                    Icon::new(IconName::TriangleAlert)
                        .size(px(32.))
                        .text_color(theme.muted_text),
                )
                .child(div().text_size(px(18.)).child(title))
                .child(
                    div()
                        .max_w(px(480.))
                        .text_center()
                        .text_size(px(13.))
                        .text_color(theme.muted_text)
                        .child(explanation),
                )
                .child(
                    Button::new(("reload-crashed", id))
                        .debug_selector(move || format!("reload-crashed-{id}"))
                        .label("Reload")
                        .primary()
                        .on_click(cx.listener(move |this, _, _, _| {
                            if let Some(engine) = &this.engine {
                                engine.reload(id);
                            }
                        })),
                )
                .into_any_element(),
        )
    }
}
