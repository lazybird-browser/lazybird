//! The field at the top of the window that shows the active tab's URL and takes what to load.
//!
//! It is gpui-component's text input, which edits anywhere in the text, selects, and takes input methods. While the
//! user is not editing it, it shows the URL without `https://`, warns of a page that came over plain HTTP, and holds
//! the button that shows the site's settings and the star that bookmarks the page. While the user types, it lists Ladybird's suggestions under itself: pages from the
//! history, the browser's own pages, and searches.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton,
    Pixels, SharedString, Subscription, Window, canvas, deferred, div, prelude::*, px,
};
use gpui_component::{
    Icon,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use crate::{
    engine::{EditCommand, Engine, Suggestion, SuggestionKind},
    theme::Theme,
};

/// The most suggestions the list shows.
const MAX_SUGGESTIONS: usize = 8;

pub enum LocationBarEvent {
    /// The user asked to load what they typed.
    Submit(String),
    /// The user gave up on editing.
    Cancel,
    /// The user clicked the star.
    ToggleBookmark,
    /// The user clicked the button of the site's settings.
    ShowSiteSettings,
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
    engine: Option<Engine>,
    /// The query the shown suggestions answer, and the ones that came back for it.
    query: u64,
    suggestions: Vec<Suggestion>,
    /// The suggestion the arrow keys moved to, which Enter loads instead of what was typed.
    selected: Option<usize>,
    /// What the user typed, which the field shows again when the selection moves off the suggestions.
    typed: String,
    /// Where the button of the site's settings was last painted, which the settings hang from.
    site_settings_button: Rc<Cell<Bounds<Pixels>>>,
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
            engine: None,
            query: 0,
            suggestions: Vec::new(),
            selected: None,
            typed: String::new(),
            site_settings_button: Rc::default(),
            _subscription: subscription,
        }
    }

    pub fn set_engine(&mut self, engine: Option<Engine>) {
        self.engine = engine;
    }

    /// Shows the suggestions that came back for the query, if it is the newest one.
    pub fn set_suggestions(
        &mut self,
        query: u64,
        suggestions: Vec<Suggestion>,
        cx: &mut Context<Self>,
    ) {
        if query != self.query || self.typed.trim().is_empty() {
            return;
        }
        self.suggestions = suggestions;
        self.suggestions.truncate(MAX_SUGGESTIONS);
        self.selected = None;
        cx.notify();
    }

    fn close_suggestions(&mut self, cx: &mut Context<Self>) {
        // Answers still on their way are for text that is gone.
        self.query += 1;
        if let Some(engine) = &self.engine {
            engine.cancel_suggestions();
        }
        self.suggestions.clear();
        self.selected = None;
        cx.notify();
    }

    /// Moves the selection through the suggestions, showing the selected one in the field, or what was typed when the
    /// selection moves off them.
    fn move_selection(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            return;
        }
        // Off the list is one more place to be, past either end.
        let count = self.suggestions.len() as isize + 1;
        let current = self.selected.map_or(-1, |selected| selected as isize);
        let next = (current + 1 + offset).rem_euclid(count) - 1;
        self.selected = usize::try_from(next).ok();
        let text = match self.selected {
            Some(index) => self.suggestions[index].display_text.clone(),
            None => self.typed.clone(),
        };
        self.set_value(text, window, cx);
        cx.notify();
    }

    fn pick_suggestion(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(suggestion) = self.suggestions.get(index) else {
            return;
        };
        let text = suggestion.text.clone();
        self.close_suggestions(cx);
        cx.emit(LocationBarEvent::Submit(text));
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
                self.close_suggestions(cx);
                self.show_url(window, cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some(selected) = self.selected {
                    self.pick_suggestion(selected, cx);
                    return;
                }
                let text = input.read(cx).value().trim().to_owned();
                self.close_suggestions(cx);
                if !text.is_empty() {
                    cx.emit(LocationBarEvent::Submit(text));
                }
            }
            // The field only says it changed for what the user did, not for text set from here.
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                self.typed = text.clone();
                self.selected = None;
                if text.trim().is_empty() {
                    self.close_suggestions(cx);
                    return;
                }
                self.query += 1;
                if let Some(engine) = &self.engine {
                    engine.query_suggestions(self.query, &text);
                }
            }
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

    pub fn site_settings_button_bounds(&self) -> Bounds<Pixels> {
        self.site_settings_button.get()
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

    /// The button that shows the site's settings, which a page that is not from a website, such as the new tab page,
    /// shows too, to say so, as Ladybird's does.
    fn render_site_settings_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if display_url(&self.url).is_empty() {
            return None;
        }
        let theme = self.theme;
        let bounds = self.site_settings_button.clone();
        Some(
            div()
                .id("site-settings")
                .debug_selector(|| "site-settings-button".into())
                .relative()
                .flex_none()
                .size(px(22.))
                .mr_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .text_color(theme.muted_text)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                .child(Icon::new(IconName::SlidersHorizontal).size(px(14.)))
                .child(
                    canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new("Site Settings").build(window, cx)
                })
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    // The press is the button's, not the field's, which would take the keyboard.
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(LocationBarEvent::ShowSiteSettings);
                })),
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
            .relative()
            .flex_1()
            .min_w_0()
            // The field leaves Escape when it has nothing of its own to dismiss: first the suggestions go, then the
            // field gives up the keyboard.
            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                if !this.suggestions.is_empty() {
                    let typed = this.typed.clone();
                    this.close_suggestions(cx);
                    this.set_value(typed, window, cx);
                    return;
                }
                this.show_url(window, cx);
                cx.emit(LocationBarEvent::Cancel);
            }))
            .on_action(cx.listener(|this, _: &input::MoveUp, window, cx| {
                this.move_selection(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &input::MoveDown, window, cx| {
                this.move_selection(1, window, cx)
            }))
            // A press in the field is not one that moves the window, as a press on the rest of the toolbar is.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Input::new(&self.input)
                    .h(px(30.))
                    .prefix(
                        div()
                            .flex()
                            .items_center()
                            .children(self.render_site_settings_button(cx))
                            .children(self.render_security(is_focused)),
                    )
                    .suffix(self.render_star(cx)),
            )
            .children(self.render_suggestions(cx))
    }
}

impl LocationBar {
    /// The suggestions, in a list that hangs under the field, over the page.
    fn render_suggestions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.suggestions.is_empty() {
            return None;
        }
        let theme = self.theme;
        let rows = self
            .suggestions
            .iter()
            .enumerate()
            .map(|(index, suggestion)| {
                let is_selected = self.selected == Some(index);
                let icon = match suggestion.kind {
                    SuggestionKind::Url => IconName::Globe,
                    SuggestionKind::BrowserPage => IconName::AppWindow,
                    SuggestionKind::History => IconName::Clock,
                    SuggestionKind::Bookmark => IconName::Star,
                    SuggestionKind::Search | SuggestionKind::ChooseSearchEngine => IconName::Search,
                };
                // A page shows its title, with its address beside it; anything else shows what it says.
                let (primary, secondary): (SharedString, Option<SharedString>) =
                    match (&suggestion.title, suggestion.kind) {
                        (
                            Some(title),
                            SuggestionKind::History
                            | SuggestionKind::Bookmark
                            | SuggestionKind::BrowserPage,
                        ) => (
                            title.clone().into(),
                            Some(suggestion.display_text.clone().into()),
                        ),
                        (Some(title), _) => (
                            title.clone().into(),
                            suggestion.subtitle.clone().map(Into::into),
                        ),
                        (None, _) => (
                            suggestion.display_text.clone().into(),
                            suggestion.subtitle.clone().map(Into::into),
                        ),
                    };
                div()
                    .id(("suggestion", index))
                    .h(px(30.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(is_selected, |this| this.bg(theme.accent.opacity(0.2)))
                    .when(!is_selected, |this| this.hover(|this| this.bg(theme.hover)))
                    .child(
                        div()
                            .flex_none()
                            .text_color(theme.muted_text)
                            .child(Icon::new(icon).size(px(14.))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(gpui::relative(0.6))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(primary),
                    )
                    .when_some(secondary, |this, secondary| {
                        this.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(theme.muted_text)
                                .child(format!("— {secondary}")),
                        )
                    })
                    // The press would take the keyboard from the field, which closes the list before the click.
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_suggestion(index, cx)))
            });
        Some(
            deferred(
                div()
                    .id("suggestions")
                    .absolute()
                    .top(px(34.))
                    .left_0()
                    .right_0()
                    .p_1()
                    .flex()
                    .flex_col()
                    .rounded_lg()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xl()
                    .text_color(theme.text)
                    .occlude()
                    .children(rows),
            )
            .with_priority(2)
            .into_any_element(),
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
