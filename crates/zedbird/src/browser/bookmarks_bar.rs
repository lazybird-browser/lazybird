//! The bookmarks bar under the toolbar.

use gpui::{
    AnyElement, Context, MouseButton, MouseMoveEvent, SharedString, Window, div, img, prelude::*,
    px,
};

use super::{Browser, ToggleBookmark};
use crate::{engine::ShowBookmarksBar, theme::Theme};

pub const BOOKMARKS_BAR_HEIGHT: f32 = 30.;

impl Browser {
    /// Bookmarks the active tab's page, or removes its bookmark.
    pub(super) fn toggle_bookmark(
        &mut self,
        _: &ToggleBookmark,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let (url, title) = (tab.url.clone(), tab.title.clone());
        if !super::can_bookmark(&url) {
            return;
        }
        self.bookmarks.toggle(&url, &title);
        self.sync_location_bar(cx);
        cx.notify();
    }

    pub(super) fn active_tab_is_bookmarked(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| !tab.url.is_empty() && self.bookmarks.contains(&tab.url))
    }

    fn open_bookmark(
        &mut self,
        url: &str,
        in_new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (&self.engine, self.active_tab) {
            (Some(engine), Some(tab)) if !in_new_tab => {
                engine.load(tab, url);
                window.focus(&self.page_focus, cx);
            }
            _ => self.open_tab(url, window, cx),
        }
    }

    /// Whether the bookmarks bar shows, as the settings say, when there are bookmarks to show in it.
    pub(super) fn shows_bookmarks_bar(&self) -> bool {
        if self.bookmarks.is_empty() {
            return false;
        }
        match self.appearance_settings.show_bookmarks_bar {
            ShowBookmarksBar::Always => true,
            ShowBookmarksBar::Never => false,
            ShowBookmarksBar::OnNewTabPage => self.active_tab_is_new_tab_page(),
            ShowBookmarksBar::OnHover => self.bookmarks_bar_hovered,
        }
    }

    /// Changes when the bookmarks bar shows, in the settings, which tell the browser back.
    pub(super) fn set_show_bookmarks_bar(&mut self, show: ShowBookmarksBar) {
        if let Some(engine) = &self.engine {
            engine.set_show_bookmarks_bar(show);
        }
    }

    /// The bookmarks bar floating over the page while the pointer is over the toolbar or the bar, when the settings say to
    /// show it on hover. The rest of the row under it notices the pointer leave, which GPUI does not hear over the page's
    /// native view.
    pub(super) fn render_hovered_bookmarks_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.appearance_settings.show_bookmarks_bar != ShowBookmarksBar::OnHover {
            return Vec::new();
        }
        let Some(bar) = self.render_bookmarks_bar(theme, cx) else {
            return Vec::new();
        };
        let end_hover = cx.listener(|this: &mut Self, _: &MouseMoveEvent, _, cx| {
            this.bookmarks_bar_hovered = false;
            cx.notify();
        });
        vec![
            div()
                .id("bookmarks-bar-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_move(end_hover)
                .into_any_element(),
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .shadow_md()
                .occlude()
                .child(bar)
                .into_any_element(),
        ]
    }

    /// The bookmarks bar, while it shows.
    pub(super) fn render_bookmarks_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.shows_bookmarks_bar() {
            return None;
        }
        let bar = div()
            .id("bookmarks-bar")
            .h(px(BOOKMARKS_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .overflow_hidden()
            .bg(theme.chrome)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.));

        let bar = bar.children(self.bookmarks.iter().enumerate().map(|(index, bookmark)| {
            let url = bookmark.url.clone();
            let title: SharedString = if bookmark.title.is_empty() {
                bookmark.url.clone()
            } else {
                bookmark.title.clone()
            };
            // The bookmark shows the favicon of a tab that has its page open.
            let favicon = self
                .tabs
                .iter()
                .find(|tab| tab.url == url)
                .and_then(|tab| tab.favicon.clone());
            let initial: SharedString = title
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "•".into())
                .into();

            div()
                .id(("bookmark", index))
                .group("bookmark")
                .flex_none()
                .max_w(px(180.))
                .h(px(24.))
                .pl_1p5()
                .pr_1()
                .flex()
                .items_center()
                .gap_1p5()
                .rounded_md()
                .cursor_pointer()
                .text_color(theme.text)
                .hover(|this| this.bg(theme.hover))
                .child(match favicon {
                    Some(favicon) => img(favicon).size(px(14.)).flex_none().into_any_element(),
                    None => div()
                        .size(px(14.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .bg(theme.hover)
                        .text_color(theme.muted_text)
                        .text_size(px(9.))
                        .child(initial)
                        .into_any_element(),
                })
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(title),
                )
                .child(
                    div()
                        .id(("remove-bookmark", index))
                        .flex_none()
                        .size(px(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .text_color(theme.muted_text)
                        .invisible()
                        .group_hover("bookmark", |this| this.visible())
                        .hover(|this| this.bg(theme.selected).text_color(theme.text))
                        .child("×")
                        .on_click(cx.listener({
                            let url = url.clone();
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.bookmarks.remove(&url);
                                cx.notify();
                            }
                        })),
                )
                .on_click(cx.listener({
                    let url = url.clone();
                    move |this, event: &gpui::ClickEvent, window, cx| {
                        this.open_bookmark(&url, event.modifiers().platform, window, cx)
                    }
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| {
                        this.open_bookmark(&url, true, window, cx)
                    }),
                )
        }));
        Some(bar.into_any_element())
    }
}
