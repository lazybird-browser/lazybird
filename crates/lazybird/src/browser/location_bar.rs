use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton,
    Pixels, SharedString, Subscription, Window, canvas, deferred, div, img, prelude::*, px,
};
use gpui_component::{
    Icon,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use crate::{
    engine::{
        EditCommand, Engine, LocationBarDestination, LocationBarUse, Suggestion, SuggestionKind,
    },
    theme::Theme,
};

const MAX_SUGGESTIONS: usize = 8;

pub enum LocationBarEvent {
    /// `used` is `None` when the user did not type the text, for example when they pressed Enter on the URL that the
    /// field showed.
    Submit {
        text: String,
        used: Option<LocationBarUse>,
    },
    Cancel,
    ToggleBookmark,
    ToggleReaderView,
    ShowSiteSettings,
    ResetZoom,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct BookmarkState {
    pub can_bookmark: bool,
    pub is_bookmarked: bool,
}

/// Whether the page has an article that reader view can show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReaderView {
    #[default]
    Unavailable,
    Available,
    /// The page is looking for its article.
    Opening,
    Open,
}

pub struct LocationBar {
    input: Entity<InputState>,
    url: String,
    /// The field shows this text for `url`, shortened while the user does not edit it.
    address_text: String,
    bookmark: BookmarkState,
    reader_view: ReaderView,
    zoom: f64,
    theme: Theme,
    engine: Option<Engine>,
    /// The ID of the newest query. Only the answer to this query shows.
    query: u64,
    suggestions: Vec<Suggestion>,
    /// Enter loads this suggestion instead of the typed text. `None` means that Enter loads the typed text.
    selected: Option<usize>,
    /// The field has the keyboard, or had it when its window became inactive. So it shows the user's text, not the URL.
    is_editing: bool,
    /// The field shows a selected suggestion in place of the typed text. So the field shows this text again when the
    /// selection moves off the suggestions.
    typed: String,
    /// The field shows the typed text completed to the selected suggestion, with the completion selected. So the next
    /// key replaces it, and Enter loads the suggestion.
    is_completed: bool,
    /// The user deleted text. Completing the rest again would bring back what they deleted, so the field waits for the
    /// next text they type.
    completion_suppressed: bool,
    /// The length of the text when the user pressed a key that deletes. The field changes its text after the key.
    length_before_deleting: Option<usize>,
    /// The bounds of the site settings button at the last paint. The site settings hang from these bounds.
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
            address_text: String::new(),
            bookmark: BookmarkState::default(),
            reader_view: ReaderView::default(),
            zoom: 1.,
            theme: Theme::default(),
            engine: None,
            query: 0,
            suggestions: Vec::new(),
            selected: None,
            is_editing: false,
            typed: String::new(),
            is_completed: false,
            completion_suppressed: false,
            length_before_deleting: None,
            site_settings_button: Rc::default(),
            _subscription: subscription,
        }
    }

    pub fn set_engine(&mut self, engine: Option<Engine>) {
        self.engine = engine;
    }

    /// Drops the answer to an old query, and an answer that arrives after the user cleared the field.
    pub fn set_suggestions(
        &mut self,
        query: u64,
        suggestions: Vec<Suggestion>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if query != self.query || self.typed.trim().is_empty() {
            return;
        }
        self.suggestions = suggestions;
        self.suggestions.truncate(MAX_SUGGESTIONS);
        self.selected = None;
        if self.is_completed {
            let shown = self.input.read(cx).value().to_string();
            // A new suggestion that completes the text the same way keeps the completion. Then the text does not
            // change under the user, who may have accepted it already.
            let same = self.suggestions.iter().position(|suggestion| {
                completion(&self.typed, suggestion)
                    .is_some_and(|rest| shown.get(self.typed.len()..) == Some(rest))
            });
            if same.is_some() {
                self.selected = same;
                cx.notify();
                return;
            }
            self.is_completed = false;
            // The user accepted the completion, so it is their text now.
            let untouched = self.input.read(cx).selected_range() == (self.typed.len()..shown.len());
            if !untouched {
                cx.notify();
                return;
            }
            let typed = self.typed.clone();
            self.set_value(typed, window, cx);
        }
        self.complete(window, cx);
        cx.notify();
    }

    /// Completes the typed text to the first suggestion, as Ladybird's location bar does.
    fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.completion_suppressed || self.selected.is_some() {
            return;
        }
        // Text completes only at its end. The user may have moved the caret back to edit.
        let at_end = self.input.read(cx).cursor() == self.typed.len();
        if !at_end {
            return;
        }
        // The row that offers a search engine stands first only while no engine is set. It is not where the user goes.
        let Some((index, suggestion)) = self
            .suggestions
            .iter()
            .enumerate()
            .find(|(_, suggestion)| suggestion.kind != SuggestionKind::ChooseSearchEngine)
        else {
            return;
        };
        if !suggestion.can_be_inline_completed {
            return;
        }
        let Some(rest) = completion(&self.typed, suggestion) else {
            return;
        };
        let start = self.typed.len();
        let text = format!("{}{rest}", self.typed);
        let end = text.len();
        self.set_value(text, window, cx);
        self.input
            .update(cx, |input, cx| input.set_selected_range(start..end, cx));
        self.selected = Some(index);
        self.is_completed = true;
    }

    fn close_suggestions(&mut self, cx: &mut Context<Self>) {
        // The answers that are still on their way are for text that is gone. A new query ID makes `set_suggestions`
        // drop them.
        self.query += 1;
        if let Some(engine) = &self.engine {
            engine.cancel_suggestions();
        }
        self.suggestions.clear();
        self.selected = None;
        self.is_completed = false;
        cx.notify();
    }

    fn move_selection(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            return;
        }
        // The position off the list counts as one more place, past either end. So the selection goes through the typed
        // text when it wraps.
        let count = self.suggestions.len() as isize + 1;
        let current = self.selected.map_or(-1, |selected| selected as isize);
        let next = (current + 1 + offset).rem_euclid(count) - 1;
        self.selected = usize::try_from(next).ok();
        self.is_completed = false;
        let text = match self.selected {
            Some(index) => self.suggestions[index].display_text.clone(),
            None => self.typed.clone(),
        };
        self.set_value(text, window, cx);
        cx.notify();
    }

    /// `was_explicit` is true when the user chose the suggestion with a click or the arrow keys.
    fn pick_suggestion(&mut self, index: usize, was_explicit: bool, cx: &mut Context<Self>) {
        let Some(suggestion) = self.suggestions.get(index) else {
            return;
        };
        let text = suggestion.text.clone();
        // Choosing a search engine is not where the typed text leads. So Ladybird does not learn from it.
        let used =
            (suggestion.kind != SuggestionKind::ChooseSearchEngine).then(|| LocationBarUse {
                input: self.typed.clone(),
                destination: text.clone(),
                destination_kind: match suggestion.kind {
                    SuggestionKind::Search => LocationBarDestination::Search,
                    _ => LocationBarDestination::Url,
                },
                was_explicit,
            });
        self.close_suggestions(cx);
        cx.emit(LocationBarEvent::Submit { text, used });
    }

    fn handle_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // GPUI also sends this when the window becomes active again. The user goes on with the text they left.
            InputEvent::Focus => self.start_editing(window, cx),
            InputEvent::Blur => {
                self.close_suggestions(cx);
                // GPUI also sends this when the window becomes inactive, and the field still has the keyboard then.
                if !self.is_focused(window, cx) {
                    self.show_url(window, cx);
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some(selected) = self.selected {
                    // A completion selects its suggestion without the user choosing it.
                    let was_explicit = !self.is_completed;
                    self.pick_suggestion(selected, was_explicit, cx);
                    return;
                }
                let text = input.read(cx).value().trim().to_owned();
                // The user typed the text if it is not the URL that the field shows when it gets the focus.
                let used = (!self.typed.trim().is_empty()).then(|| LocationBarUse {
                    input: self.typed.clone(),
                    destination: text.clone(),
                    destination_kind: LocationBarDestination::TypedText,
                    was_explicit: false,
                });
                self.close_suggestions(cx);
                if !text.is_empty() {
                    cx.emit(LocationBarEvent::Submit { text, used });
                }
            }
            // gpui-component sends `Change` only for edits by the user, not for `set_value`. So `typed` stays the text
            // that the user typed.
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                self.is_editing = true;
                self.typed = text.clone();
                self.selected = None;
                self.is_completed = false;
                self.completion_suppressed = self
                    .length_before_deleting
                    .take()
                    .is_some_and(|length| text.len() < length);
                if text.trim().is_empty() {
                    self.close_suggestions(cx);
                    return;
                }
                // While the user types into a completion, the suggestions for the shorter text still complete it. So
                // the completion does not flicker away until the new suggestions come.
                self.complete(window, cx);
                self.query += 1;
                if let Some(engine) = &self.engine {
                    engine.query_suggestions(self.query, &text);
                }
            }
        }
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn selected_text(&self, cx: &App) -> String {
        let input = self.input.read(cx);
        input.value()[input.selected_range()].to_owned()
    }

    pub fn suggestions(&self) -> &[Suggestion] {
        &self.suggestions
    }

    fn will_delete(&mut self, cx: &mut Context<Self>) {
        self.length_before_deleting = Some(self.input.read(cx).value().len());
    }

    fn set_value(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(value, window, cx));
    }

    /// An empty `address_text` shows the URL itself.
    pub fn set_url(
        &mut self,
        url: &str,
        address_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let address_text = if address_text.is_empty() {
            url
        } else {
            address_text
        };
        if self.url == url && self.address_text == address_text {
            return;
        }
        self.url = url.to_owned();
        self.address_text = address_text.to_owned();
        // Do not replace the text while the user types. The blur shows the new URL.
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

    pub fn set_reader_view(&mut self, reader_view: ReaderView, cx: &mut Context<Self>) {
        if self.reader_view != reader_view {
            self.reader_view = reader_view;
            cx.notify();
        }
    }

    pub fn set_zoom(&mut self, zoom: f64, cx: &mut Context<Self>) {
        if self.zoom != zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn show_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_editing = false;
        let text = if display_url(&self.url).is_empty() {
            String::new()
        } else {
            display_url(&self.address_text)
        };
        self.set_value(text, window, cx);
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub fn site_settings_button_bounds(&self) -> Bounds<Pixels> {
        self.site_settings_button.get()
    }

    /// Gives the field the keyboard, with its text selected.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.input.focus_handle(cx), cx);
        // The focus event comes only after the next draw, which can be after the first keys. It would replace their text.
        self.start_editing(window, cx);
        self.select_all(window, cx);
    }

    /// While the user edits, the field shows the whole URL, all selected. So typing replaces it.
    fn start_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_editing {
            return;
        }
        self.is_editing = true;
        // Do not show the URL of the new tab page. So the field is empty and ready for what the user types.
        let text = if display_url(&self.url).is_empty() {
            String::new()
        } else {
            self.address_text.clone()
        };
        self.set_value(text, window, cx);
        self.typed.clear();
        self.select_all(window, cx);
        cx.notify();
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// A page that is not from a website also shows this button, as Ladybird does. Its site settings then say that the
    /// page has no site.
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
                    // Keep the press from the field. The field would take the keyboard focus.
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(LocationBarEvent::ShowSiteSettings);
                })),
        )
    }

    fn render_reader_view_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let theme = self.theme;
        let is_open = match self.reader_view {
            ReaderView::Unavailable => return None,
            ReaderView::Available | ReaderView::Opening => false,
            ReaderView::Open => true,
        };
        let action = if is_open {
            "Close Reader View"
        } else {
            "Reader View"
        };
        let label: SharedString =
            format!("{action} ({}R)", crate::platform_text::SECONDARY_ALT_KEYS).into();
        Some(
            div()
                .id("reader-view-button")
                .debug_selector(|| "reader-view-button".into())
                .flex_none()
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .text_color(if is_open {
                    theme.accent
                } else {
                    theme.muted_text
                })
                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                .child(Icon::new(IconName::BookOpen).size(px(14.)))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    // Keep the press from the field. The field would take the keyboard focus.
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(LocationBarEvent::ToggleReaderView);
                })),
        )
    }

    fn render_zoom_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let percent = zoom_percent(self.zoom);
        if percent == "100%" {
            return None;
        }
        let theme = self.theme;
        let label: SharedString =
            format!("Reset Zoom ({}0)", crate::platform_text::SECONDARY_KEY).into();
        Some(
            div()
                .id("zoom-button")
                .debug_selector(|| "zoom-button".into())
                .flex_none()
                .h(px(22.))
                .px(px(8.))
                .mr(px(4.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(theme.hover)
                .text_xs()
                .text_color(theme.muted_text)
                .hover(|this| this.text_color(theme.text))
                .child(percent)
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    // Keep the press from the field. The field would take the keyboard focus.
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(LocationBarEvent::ResetZoom);
                })),
        )
    }

    fn render_star(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let BookmarkState {
            can_bookmark,
            is_bookmarked,
        } = self.bookmark;
        let action = if is_bookmarked {
            "Remove Bookmark"
        } else {
            "Bookmark This Page"
        };
        let label: SharedString =
            format!("{action} ({}D)", crate::platform_text::SECONDARY_KEY).into();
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
            .hover(|this| this.bg(theme.hover).text_color(theme.text))
            .child(Icon::new(IconName::Star).size(px(14.)))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                // Keep the press from the field. The field would take the keyboard focus.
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
        // GPUI sends no blur when the focus moves while the window is inactive, as when a click on the page activates it.
        if self.is_editing && !is_focused {
            cx.defer_in(window, |this, window, cx| {
                if this.is_editing && !this.is_focused(window, cx) {
                    this.show_url(window, cx);
                }
            });
        }
        div()
            .id("location-bar")
            .key_context("LocationBar")
            .relative()
            .flex_1()
            .min_w_0()
            // The input lets Escape through when it has nothing of its own to dismiss. The first Escape then closes the
            // suggestions. The next Escape gives up the keyboard focus.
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
            .capture_action(cx.listener(|this, _: &input::Backspace, _, cx| this.will_delete(cx)))
            .capture_action(cx.listener(|this, _: &input::Delete, _, cx| this.will_delete(cx)))
            .capture_action(
                cx.listener(|this, _: &input::DeleteToPreviousWordStart, _, cx| {
                    this.will_delete(cx)
                }),
            )
            .capture_action(
                cx.listener(|this, _: &input::DeleteToBeginningOfLine, _, cx| this.will_delete(cx)),
            )
            .capture_action(
                cx.listener(|this, _: &input::DeleteToEndOfLine, _, cx| this.will_delete(cx)),
            )
            .capture_action(
                cx.listener(|this, _: &input::DeleteToNextWordEnd, _, cx| this.will_delete(cx)),
            )
            .capture_action(cx.listener(|this, _: &input::Cut, _, cx| this.will_delete(cx)))
            .on_action(cx.listener(|this, _: &input::MoveUp, window, cx| {
                this.move_selection(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &input::MoveDown, window, cx| {
                this.move_selection(1, window, cx)
            }))
            // A press on the rest of the toolbar moves the window. A press in the field must not move it.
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
                    .suffix(
                        div()
                            .flex()
                            .items_center()
                            .children(self.render_zoom_button(cx))
                            .children(self.render_reader_view_button(cx))
                            .child(self.render_star(cx)),
                    ),
            )
            .children(self.render_suggestions(cx))
    }
}

impl LocationBar {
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
                    .when(is_selected, |this| this.bg(theme.accent.opacity(0.2)))
                    .when(!is_selected, |this| this.hover(|this| this.bg(theme.hover)))
                    .child(
                        div()
                            .flex_none()
                            .size(px(14.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(theme.muted_text)
                            .map(|this| match suggestion.favicon.clone() {
                                Some(favicon) => this.child(
                                    img(favicon)
                                        .debug_selector(move || {
                                            format!("suggestion-favicon-{index}")
                                        })
                                        .size(px(14.)),
                                ),
                                None => this.child(Icon::new(icon).size(px(14.))),
                            }),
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
                    // A press would take the keyboard focus from the field. The blur then closes the list before the
                    // click.
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.pick_suggestion(index, true, cx)),
                    )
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

/// Sends an Edit menu command to the gpui-component field that has the keyboard focus. The field already handles the
/// keyboard shortcuts of these commands.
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
    /// HTTPS, a page of the browser, or plain HTTP to this machine.
    Secure,
    /// Plain HTTP to another machine.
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
    // Pages from this machine do not cross the network. So plain HTTP is safe for them.
    if host == "localhost"
        || host.ends_with(".localhost")
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
    {
        return Security::Secure;
    }
    Security::Insecure
}

/// The rest of the suggestion after the typed text, in the first form of the suggestion that starts with the typed text:
/// as the location bar shows it, or without its scheme or `www.`.
fn completion<'a>(typed: &str, suggestion: &'a Suggestion) -> Option<&'a str> {
    let without_scheme = suggestion
        .text
        .split_once("://")
        .map_or(suggestion.text.as_str(), |(_, rest)| rest);
    let without_www = without_scheme
        .strip_prefix("www.")
        .unwrap_or(without_scheme);
    [
        suggestion.display_text.as_str(),
        without_www,
        without_scheme,
        suggestion.text.as_str(),
    ]
    .into_iter()
    .find_map(|form| {
        let start = form.get(..typed.len())?;
        let rest = &form[typed.len()..];
        (start.eq_ignore_ascii_case(typed) && !rest.is_empty()).then_some(rest)
    })
}

/// The new tab page shows an empty field. So the field shows its placeholder, which offers to search. `url` can be the
/// URL or its address text.
pub fn zoom_percent(zoom: f64) -> String {
    format!("{}%", (zoom * 100.).round() as i64)
}

pub fn display_url(url: &str) -> String {
    if url == "about:newtab" || url == "about:blank" {
        return String::new();
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return url.to_owned();
    };
    // "www.com" keeps its "www.", since the rest is not a host of its own.
    let host_end = rest.find(['/', '?', '#', ':']).unwrap_or(rest.len());
    let rest = match rest.strip_prefix("www.") {
        Some(without_www) if rest[4..host_end].contains('.') => without_www,
        _ => rest,
    };
    let shortened = match rest.strip_suffix('/') {
        Some(site) if !site.contains(['/', '?', '#']) => site,
        _ => rest,
    };
    // Without the scheme, text that starts right to left would lay out the address right to left, as Ladybird avoids.
    if starts_right_to_left(shortened) {
        return url.to_owned();
    }
    shortened.to_owned()
}

fn starts_right_to_left(text: &str) -> bool {
    use unicode_bidi::BidiClass;
    text.chars()
        .map(unicode_bidi::bidi_class)
        .find(|class| matches!(class, BidiClass::L | BidiClass::R | BidiClass::AL))
        .is_some_and(|class| class != BidiClass::L)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_url_hides_https_www_and_the_root_slash() {
        assert_eq!(display_url("https://ladybird.org/"), "ladybird.org");
        assert_eq!(display_url("https://www.reddit.com/"), "reddit.com");
        assert_eq!(
            display_url("https://www.reddit.com/r/rust/"),
            "reddit.com/r/rust/"
        );
        assert_eq!(display_url("https://www.com/"), "www.com");
        assert_eq!(
            display_url("https://www.example.com:8443/"),
            "example.com:8443"
        );
        assert_eq!(
            display_url("http://www.example.com/"),
            "http://www.example.com/"
        );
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
    fn display_url_keeps_the_scheme_of_an_address_that_starts_right_to_left() {
        assert_eq!(
            display_url("https://example.com/مرحبا"),
            "example.com/مرحبا"
        );
        assert_eq!(
            display_url("https://مثال.example/"),
            "https://مثال.example/"
        );
    }

    #[test]
    fn plain_http_is_insecure_except_to_this_machine() {
        assert!(security("http://example.com/") == Security::Insecure);
        assert!(security("http://user@example.com:8080/") == Security::Insecure);
        assert!(security("http://127.example.com/") == Security::Insecure);
        assert!(security("http://localhost:3000/") == Security::Secure);
        assert!(security("http://127.0.0.1/") == Security::Secure);
        assert!(security("http://[::1]:80/") == Security::Secure);
        assert!(security("https://example.com/") == Security::Secure);
        assert!(security("about:blank") == Security::Secure);
    }
}
