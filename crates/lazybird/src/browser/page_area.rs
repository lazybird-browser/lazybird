use gpui::{AnyElement, KeyDownEvent, KeyUpEvent, Window, div, prelude::*, px};

use super::{Browser, EngineState, message};
use crate::{
    engine::{KeyEventKind, Pane, ShowBookmarksBar},
    page::{PageContents, PageSizing, modifier_bits, page, synchronized_page_size_tracker},
    page_accessibility::accessible_page,
    theme::Theme,
};

impl Browser {
    pub(super) fn handle_page_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Fields over the page, for example the find bar, handle their own keys. While an input method composes text,
        // it gets the keys.
        if !self.active_pane_focus().is_focused(window) || self.is_composing() {
            return;
        }
        let keystroke = &event.keystroke;
        if self.active_tab().is_some_and(|tab| tab.crash.is_some()) {
            if keystroke.key == "enter" {
                self.with_active_tab(|engine, tab| engine.reload(tab));
                cx.stop_propagation();
            }
            return;
        }
        // The page types the text of a key itself, so the key must not reach the input method. The input method gets
        // the other keys, for example dead keys. A dead key types nothing until the next key.
        let dead_key = keystroke
            .key_char
            .as_deref()
            .is_some_and(super::text_input::is_dead_key_text);
        if !dead_key
            && keystroke
                .key_char
                .as_deref()
                .is_some_and(|text| !text.is_empty())
        {
            cx.stop_propagation();
        }
        let text = keystroke.key_char.as_deref().filter(|_| !dead_key);
        if self.tooltip.is_some() || self.validation_message.is_some() {
            self.dismiss_page_bubbles();
            cx.notify();
        }
        self.with_active_tab(|engine, tab| {
            engine.key_event(
                tab,
                KeyEventKind::Down,
                &keystroke.key,
                text,
                modifier_bits(&keystroke.modifiers),
                event.is_held,
            )
        });
    }

    pub(super) fn handle_page_key_up(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        if !self.active_pane_focus().is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        self.with_active_tab(|engine, tab| {
            engine.key_event(
                tab,
                KeyEventKind::Up,
                &keystroke.key,
                None,
                modifier_bits(&keystroke.modifiers),
                false,
            )
        });
    }

    /// The bookmarks bar spans the page column, not the window, as in Ladybird's own UI.
    pub(super) fn render_page_column(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut extension_sidebar = self.render_extension_sidebar(theme, window, cx);
        let on_left = self.extension_sidebar_on_left();
        let shows_bookmarks_bar = !self.toolbar_in_sidebar() && !self.shows_welcome();
        let floats = self.appearance_settings.show_bookmarks_bar == ShowBookmarksBar::OnHover;
        div()
            .id("page-column")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .children(self.render_title_bar_over_page(theme, window))
            // A bookmarks bar that shows on hover floats over the page. It does not push the page down.
            .when(shows_bookmarks_bar && !floats, |this| {
                this.children(
                    self.render_bookmarks_bar(theme, cx)
                        .map(|bar| self.slide(bar)),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(on_left, |this| this.children(extension_sidebar.take()))
                    .child(self.render_page_area(theme, window, cx))
                    .children(extension_sidebar),
            )
            .when(shows_bookmarks_bar, |this| {
                this.children(self.render_hovered_bookmarks_bar(theme, cx))
            })
    }

    /// GPUI draws the window again when an assistive technology starts to read it. Only then does the active tab's page
    /// keep its accessibility tree up to date.
    pub(super) fn request_accessibility_tree(&mut self, window: &Window) {
        // GPUI takes every node again on each draw, and copied frames draw the window for each frame of the page. On
        // Windows, more than screen readers ask for the tree, such as the touch keyboard, so long pages scrolled at 5
        // frames a second for people who use none. The location bar stays in the tree.
        // https://github.com/zed-industries/gpui/pull/1013
        let gives_pages = window.is_a11y_active() && !cfg!(target_os = "windows");
        if !gives_pages && !self.automation_reads_accessibility {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if !matches!(self.engine_state, EngineState::Running) {
            return;
        }
        let Some(tab) = self.active_tab.and_then(|tab| self.tab_mut(tab)) else {
            return;
        };
        if tab.unloaded || tab.accessibility.is_some() {
            return;
        }
        tab.accessibility = Some(Default::default());
        engine.request_accessibility_tree(tab.id);
    }

    pub(super) fn render_page_area(
        &self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // The page view and the accessible document track the page's focus themselves. Elsewhere, the page area tracks
        // the focus. It has no accessibility node, so if it tracked the document's focus too, GPUI would log that on
        // every frame.
        let mut content_tracks_focus = false;
        let content: AnyElement = match (&self.engine_state, &self.engine, self.active_tab()) {
            (EngineState::Running, Some(_), _) if self.shows_welcome() => {
                self.render_welcome(theme, window, cx)
            }
            (EngineState::Running, Some(_), Some(_)) if self.split.is_some() => {
                content_tracks_focus = true;
                div()
                    .size_full()
                    .relative()
                    .children(self.render_split(theme, cx))
                    .children(self.render_swipe_indicator(theme))
                    .children(self.render_page_dialog(theme, cx))
                    .children(self.render_notice(theme, cx))
                    .children(self.render_pointer_lock_notice(theme))
                    .into_any_element()
            }
            (EngineState::Running, Some(_), Some(tab))
                if super::new_tab_page::is_new_tab_page(&tab.url) =>
            {
                self.new_tab_page_drop_target(tab.id, cx)
                    .child(self.render_new_tab_page(theme, cx))
                    .children(self.render_page_dialog(theme, cx))
                    .children(self.render_notice(theme, cx))
                    .into_any_element()
            }
            (EngineState::Running, Some(engine), Some(tab)) => {
                content_tracks_focus = tab.accessibility.is_some();
                let page = match (&self.page_view, self.shows_remote_layer()) {
                    (Some(page_view), true) => {
                        content_tracks_focus = true;
                        page_view.set_background(self.page_background(tab.id), cx);
                        page_view.native_view().into_element().relative().child(
                            synchronized_page_size_tracker(
                                engine.clone(),
                                tab.id,
                                self.page_state.clone(),
                                self.resize_sync.clone(),
                                Pane::Main,
                            ),
                        )
                    }
                    _ => div().size_full().child(page(
                        engine.clone(),
                        tab.id,
                        PageContents {
                            frame: tab.page_frame(),
                            background: self.page_background(tab.id),
                        },
                        tab.cursor.style(),
                        self.page_state.clone(),
                        self.page_focus.clone(),
                        PageSizing::FillsElement,
                    )),
                };
                let page = accessible_page(
                    page,
                    tab.id,
                    tab.accessibility.clone(),
                    &self.page_focus,
                    engine.clone(),
                    f64::from(window.scale_factor()) * tab.zoom,
                );
                self.file_drop_target(tab.id, cx)
                    .child(page)
                    .children(self.render_crash_screen(tab, theme, cx))
                    .children(self.render_find_markers(theme))
                    .children(self.render_split_drop_zone(theme, cx))
                    .children(self.render_find_bar(theme, cx))
                    .children(self.render_screenshot(tab.id, theme, cx))
                    .children(self.render_swipe_indicator(theme))
                    .children(self.render_page_dialog(theme, cx))
                    .children(self.render_notice(theme, cx))
                    .children(self.render_pointer_lock_notice(theme))
                    .when_some(tab.hovered_link.clone(), |this, link| {
                        this.child(
                            div()
                                .absolute()
                                .left_0()
                                .bottom_0()
                                .max_w(px(600.))
                                .px_2()
                                .py_1()
                                .rounded_tr_md()
                                .bg(theme.status)
                                .border_t_1()
                                .border_r_1()
                                .border_color(theme.border)
                                .text_size(px(12.))
                                .text_color(theme.muted_text)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(link),
                        )
                    })
                    .into_any_element()
            }
            (EngineState::Running, _, None) => message(
                format!(
                    "No tabs are open. Press {}T to open one.",
                    crate::platform_text::SECONDARY_KEY
                ),
                theme,
            ),
            (EngineState::Starting, _, _) => message("Starting Ladybird…", theme),
            (EngineState::Failed(error), _, _) => {
                message(format!("Ladybird did not start: {error}"), theme)
            }
            (EngineState::Stopped, _, _) | (EngineState::Running, None, Some(_)) => {
                message("Ladybird stopped.", theme)
            }
        };

        div()
            .id("page-area")
            .debug_selector(|| "page-area".into())
            .relative()
            .flex_1()
            .min_w_0()
            .when(!content_tracks_focus, |this| {
                this.track_focus(&self.page_focus)
            })
            .key_context("Page")
            .on_key_down(cx.listener(Self::handle_page_key_down))
            .on_key_up(cx.listener(Self::handle_page_key_up))
            .child(content)
            .child({
                // While the page has the keyboard, the page gets the window's text input from the system's input
                // methods.
                let browser = cx.entity();
                let focus = self.active_pane_focus();
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus,
                            gpui::ElementInputHandler::new(bounds, browser.clone()),
                            cx,
                        )
                    },
                )
                .absolute()
                .size_full()
            })
    }
}
