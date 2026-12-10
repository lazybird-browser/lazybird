//! The bookmarks bar under the toolbar, with each bookmark's menu and the dialog that edits a bookmark.

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Entity, Focusable as _, MouseButton, MouseMoveEvent, SharedString,
    Subscription, Window, div, img, prelude::*, px,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    input::{self, Input, InputEvent, InputState},
};

use super::{
    Browser, ToggleBookmark,
    page_popups::{Entry, Handler},
};
use crate::{engine::ShowBookmarksBar, theme::Theme};

pub const BOOKMARKS_BAR_HEIGHT: f32 = 30.;

/// What a menu item does to the browser.
type BrowserAction = Rc<dyn Fn(&mut Browser, &mut Window, &mut Context<Browser>)>;

/// The dialog that renames a bookmark, or changes its URL.
pub(super) struct BookmarkEditor {
    index: usize,
    name: Entity<InputState>,
    url: Entity<InputState>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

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

    fn show_bookmark_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bookmark) = self.bookmarks.get(index) else {
            return;
        };
        let url = bookmark.url.to_string();
        let browser = cx.entity().downgrade();
        let action = |f: BrowserAction| -> Handler {
            let browser = browser.clone();
            Rc::new(move |window, cx| {
                let f = f.clone();
                browser.update(cx, |this, cx| f(this, window, cx)).ok();
            })
        };
        let entries = vec![
            Entry::item(
                "Open",
                action(Rc::new({
                    let url = url.clone();
                    move |this, window, cx| this.open_bookmark(&url, false, window, cx)
                })),
            ),
            Entry::item(
                "Open in New Tab",
                action(Rc::new({
                    let url = url.clone();
                    move |this, window, cx| this.open_bookmark(&url, true, window, cx)
                })),
            ),
            Entry::Separator,
            Entry::item(
                "Copy Link",
                action(Rc::new({
                    let url = url.clone();
                    move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()))
                    }
                })),
            ),
            Entry::item(
                "Edit\u{2026}",
                action(Rc::new(move |this, window, cx| {
                    this.edit_bookmark(index, window, cx)
                })),
            ),
            Entry::Separator,
            Entry::item(
                "Delete",
                action(Rc::new(move |this, _, cx| {
                    this.bookmarks.remove(&url);
                    this.sync_location_bar(cx);
                    cx.notify();
                })),
            ),
        ];
        self.show_chrome_menu(entries, window, cx);
    }

    fn edit_bookmark(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bookmark) = self.bookmarks.get(index) else {
            return;
        };
        let (title, url) = (bookmark.title.to_string(), bookmark.url.to_string());
        let name = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("Name");
            field.set_value(title, window, cx);
            field
        });
        let url = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("URL");
            field.set_value(url, window, cx);
            field
        });
        let on_event = |this: &mut Self,
                        _: &Entity<InputState>,
                        event: &InputEvent,
                        window: &mut Window,
                        cx: &mut Context<Self>| {
            if let InputEvent::PressEnter { .. } = event {
                this.save_bookmark_edit(window, cx);
            }
        };
        let subscriptions = vec![
            cx.subscribe_in(&name, window, on_event),
            cx.subscribe_in(&url, window, on_event),
        ];
        window.focus(&name.focus_handle(cx), cx);
        name.update(cx, |field, cx| field.select_all(window, cx));
        self.bookmark_editor = Some(BookmarkEditor {
            index,
            name,
            url,
            error: None,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn save_bookmark_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.bookmark_editor else {
            return;
        };
        let title = editor.name.read(cx).value().to_string();
        let url = editor.url.read(cx).value().to_string();
        match self.bookmarks.edit(editor.index, &url, &title) {
            Ok(()) => self.close_bookmark_editor(window, cx),
            Err(error) => {
                editor.error = Some(error.into());
                cx.notify();
            }
        }
        self.sync_location_bar(cx);
    }

    fn close_bookmark_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bookmark_editor.take().is_some() {
            window.focus(&self.page_focus, cx);
            cx.notify();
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
                .unwrap_or_else(|| "\u{2022}".into())
                .into();

            div()
                .id(("bookmark", index))
                .flex_none()
                .max_w(px(180.))
                .h(px(24.))
                .px_1p5()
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
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.show_bookmark_menu(index, window, cx)
                    }),
                )
        }));
        Some(bar.into_any_element())
    }

    /// The dialog that edits a bookmark, over a scrim that dims the window.
    pub(super) fn render_bookmark_editor(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.bookmark_editor.as_ref()?;
        let label = |text: &'static str| {
            div()
                .text_size(px(12.))
                .text_color(theme.muted_text)
                .child(text)
        };
        Some(
            gpui::deferred(
                div()
                    .id("bookmark-editor-scrim")
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(96.))
                    .bg(gpui::black().opacity(if theme.is_dark { 0.45 } else { 0.2 }))
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| this.close_bookmark_editor(window, cx)),
                    )
                    .child(
                        div()
                            .id("bookmark-editor")
                            .w(px(420.))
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
                            .key_context("BookmarkEditor")
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                                this.close_bookmark_editor(window, cx)
                            }))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Edit Bookmark"),
                            )
                            .child(label("Name"))
                            .child(Input::new(&editor.name).h(px(30.)))
                            .child(label("URL"))
                            .child(Input::new(&editor.url).h(px(30.)))
                            .when_some(editor.error.clone(), |this, error| {
                                this.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.warning)
                                        .child(error),
                                )
                            })
                            .child(
                                div()
                                    .pt_2()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("bookmark-cancel")
                                            .label("Cancel")
                                            .ghost()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_bookmark_editor(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("bookmark-save")
                                            .label("Save")
                                            .primary()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.save_bookmark_edit(window, cx)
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
