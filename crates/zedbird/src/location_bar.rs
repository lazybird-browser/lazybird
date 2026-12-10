//! The field at the top of the window that shows the active tab's URL and takes what to load.
//!
//! It is gpui-component's text input, which edits anywhere in the text, selects, and takes input methods. While the
//! user is not editing it, it shows the URL without `https://`, warns of a page that came over plain HTTP, and holds
//! the star that bookmarks the page.

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use gpui_component::{
    Icon,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use crate::{engine::EditCommand, theme::Theme};

pub enum LocationBarEvent {
    /// The user asked to load what they typed.
    Submit(String),
    /// The user gave up on editing.
    Cancel,
    /// The user clicked the star.
    ToggleBookmark,
}

/// Whether the page can be bookmarked, and whether it is.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct BookmarkState {
    pub can_bookmark: bool,
    pub is_bookmarked: bool,
}

pub struct LocationBar {
    input: Entity<InputState>,
    /// The active tab's URL, which shows while the field is not being edited.
    url: String,
    bookmark: BookmarkState,
    theme: Theme,
    _subscription: Subscription,
}

impl LocationBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter an address"));
        let subscription = cx.subscribe_in(&input, window, Self::handle_input_event);
        Self {
            input,
            url: String::new(),
            bookmark: BookmarkState::default(),
            theme: Theme::default(),
            _subscription: subscription,
        }
    }

    fn handle_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // The field shows the whole URL while it is edited, all selected, so that typing replaces it.
            InputEvent::Focus => {
                // The new tab page is left out, so that the field is ready to take what to load.
                let url = if display_url(&self.url).is_empty() {
                    String::new()
                } else {
                    self.url.clone()
                };
                self.set_value(url, window, cx);
                input.update(cx, |input, cx| input.select_all(window, cx));
                cx.notify();
            }
            // What the user typed and left goes, and the URL shows again.
            InputEvent::Blur => {
                self.show_url(window, cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let text = input.read(cx).value().trim().to_owned();
                if !text.is_empty() {
                    cx.emit(LocationBarEvent::Submit(text));
                }
            }
            InputEvent::Change => {}
        }
    }

    fn set_value(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(value, window, cx));
    }

    pub fn set_url(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.url == url {
            return;
        }
        self.url = url.to_owned();
        // What the user is typing stays until they are done.
        if !self.is_focused(window, cx) {
            self.show_url(window, cx);
        }
        cx.notify();
    }

    pub fn set_bookmark_state(&mut self, bookmark: BookmarkState, cx: &mut Context<Self>) {
        if self.bookmark != bookmark {
            self.bookmark = bookmark;
            cx.notify();
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn show_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = display_url(&self.url);
        self.set_value(text, window, cx);
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.select_all(window, cx));
    }

    fn render_security(&self, is_focused: bool) -> Option<impl IntoElement + use<>> {
        if security(&self.url) != Security::Insecure {
            return None;
        }
        let theme = self.theme;
        Some(
            div()
                .id("not-secure")
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .mr_1()
                .text_color(theme.warning)
                .child(Icon::new(IconName::TriangleAlert).size(px(14.)))
                .when(!is_focused, |this| {
                    this.child(div().text_size(px(12.)).child("Not Secure"))
                })
                .tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new(
                        "The connection to this site is not encrypted, so others on the network can read and change it.",
                    )
                    .build(window, cx)
                }),
        )
    }

    fn render_star(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let BookmarkState {
            can_bookmark,
            is_bookmarked,
        } = self.bookmark;
        let label: SharedString = if is_bookmarked {
            "Remove Bookmark (⌘D)".into()
        } else {
            "Bookmark This Page (⌘D)".into()
        };
        div()
            .id("bookmark-star")
            .flex_none()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .when(!can_bookmark, |this| this.invisible())
            .text_color(if is_bookmarked {
                theme.accent
            } else {
                theme.muted_text
            })
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover).text_color(theme.text))
            .child(Icon::new(IconName::Star).size(px(14.)))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                // The press is the star's, not the field's, which would take the keyboard.
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(LocationBarEvent::ToggleBookmark);
            }))
    }
}

impl Render for LocationBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.is_focused(window, cx);
        div()
            .id("location-bar")
            .key_context("LocationBar")
            .flex_1()
            .min_w_0()
            // The field leaves Escape when it has nothing of its own to dismiss.
            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                this.show_url(window, cx);
                cx.emit(LocationBarEvent::Cancel);
            }))
            // A press in the field is not one that moves the window, as a press on the rest of the toolbar is.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Input::new(&self.input)
                    .h(px(30.))
                    .when_some(self.render_security(is_focused), |input, security| {
                        input.prefix(security)
                    })
                    .suffix(self.render_star(cx)),
            )
    }
}

impl EventEmitter<LocationBarEvent> for LocationBar {}

impl Focusable for LocationBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

/// Carries out an edit from the Edit menu in the gpui-component field that has the keyboard, whose own key bindings
/// already cover it.
pub fn edit_focused_input(command: EditCommand, window: &mut Window, cx: &mut App) {
    let action: Box<dyn gpui::Action> = match command {
        EditCommand::Cut => Box::new(input::Cut),
        EditCommand::Copy => Box::new(input::Copy),
        EditCommand::Paste => Box::new(input::Paste),
        EditCommand::SelectAll => Box::new(input::SelectAll),
        EditCommand::Undo => Box::new(input::Undo),
        EditCommand::Redo => Box::new(input::Redo),
    };
    window.dispatch_action(action, cx);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Security {
    /// Over HTTPS, or one of the browser's own pages.
    Secure,
    /// Over plain HTTP, to another machine.
    Insecure,
}

fn security(url: &str) -> Security {
    let Some(rest) = url.strip_prefix("http://") else {
        return Security::Secure;
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit_once('@')
        .map_or(
            rest.split(['/', '?', '#']).next().unwrap_or_default(),
            |(_, host)| host,
        );
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.split_once(']'))
        .map_or_else(
            || host.split(':').next().unwrap_or_default(),
            |(host, _)| host,
        );
    // Pages served from this machine never cross the network.
    if host == "localhost"
        || host.ends_with(".localhost")
        || host == "::1"
        || host.starts_with("127.")
    {
        return Security::Secure;
    }
    Security::Insecure
}

/// The URL as the field shows it while it is not edited: without `https://`, and without the `/` of a site's root.
/// The new tab page shows nothing, so that the field offers to search.
pub fn display_url(url: &str) -> String {
    if url == "about:newtab" || url == "about:blank" {
        return String::new();
    }
    match url.strip_prefix("https://") {
        Some(rest) => match rest.strip_suffix('/') {
            Some(site) if !site.contains(['/', '?', '#']) => site.to_owned(),
            _ => rest.to_owned(),
        },
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_url_hides_https_and_the_root_slash() {
        assert_eq!(display_url("https://ladybird.org/"), "ladybird.org");
        assert_eq!(
            display_url("https://ladybird.org/news/"),
            "ladybird.org/news/"
        );
        assert_eq!(display_url("https://a.org/?q=1"), "a.org/?q=1");
        assert_eq!(display_url("http://example.com/"), "http://example.com/");
        assert_eq!(display_url("about:newtab"), "");
        assert_eq!(display_url("about:settings"), "about:settings");
    }

    #[test]
    fn plain_http_is_insecure_except_to_this_machine() {
        assert!(security("http://example.com/") == Security::Insecure);
        assert!(security("http://user@example.com:8080/") == Security::Insecure);
        assert!(security("http://localhost:3000/") == Security::Secure);
        assert!(security("http://127.0.0.1/") == Security::Secure);
        assert!(security("http://[::1]:80/") == Security::Secure);
        assert!(security("https://example.com/") == Security::Secure);
        assert!(security("about:blank") == Security::Secure);
    }
}
