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
    browser::{Privacy, bookmarks_bar::DraggedPage},
    engine::{
        EditCommand, Engine, ExtensionKeyword, ExtensionSuggestion, LocationBarDestination,
        LocationBarUse, Omnibox, OmniboxEvent, PageAddress, Suggestion, SuggestionKind, TabId,
    },
    theme::Theme,
};

gpui::actions!(location_bar, [DeleteSuggestion]);

pub enum LocationBarEvent {
    /// `used` is `None` when there is nothing to learn, for example when the user pressed Enter on the URL that the
    /// field showed.
    Submit {
        text: String,
        destination_kind: LocationBarDestination,
        used: Option<LocationBarUse>,
        in_new_tab: bool,
    },
    Cancel,
    ToggleBookmark,
    ToggleReaderView,
    ShowSiteSettings,
    ResetZoom,
    ShowMenu,
    /// The user drags the page by the button at the start of its address.
    PageDragged,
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
    address: PageAddress,
    bookmark: BookmarkState,
    reader_view: ReaderView,
    zoom: f64,
    theme: Theme,
    /// The theme of the field itself, when an extension colors it.
    field_theme: Option<Theme>,
    engine: Option<Engine>,
    /// The active tab of the window.
    tab: Option<TabId>,
    /// The tab that an extension knows the user's input to be for, while the user types it.
    extension_input_tab: Option<TabId>,
    privacy: Privacy,
    /// Decides what completes, which rows show and where Enter goes.
    omnibox: Omnibox,
    /// The rows under the field.
    suggestions: Vec<Suggestion>,
    selected: Option<usize>,
    /// The field has the keyboard, or had it when its window became inactive. So it shows the user's text, not the URL.
    is_editing: bool,
    /// The window is inactive while the user edits. The field keeps its text and hides the rows until they come back.
    is_suspended: bool,
    /// The user changed the text since they started to edit.
    is_edited: bool,
    /// What the omnibox commits next opens in a new tab.
    commits_to_new_tab: bool,
    /// The text that the omnibox knows the field to show. The field differs from it only until its `Change` comes.
    shown: String,
    /// The length of the text when the user pressed a key that deletes. The field changes its text after the key, and
    /// not at all when there is nothing to delete.
    length_before_deleting: Option<usize>,
    /// The bounds of the site settings button at the last paint. The site settings hang from these bounds.
    site_settings_button: Rc<Cell<Bounds<Pixels>>>,
    _subscriptions: [Subscription; 2],
}

impl LocationBar {
    pub fn new(privacy: Privacy, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter an address"));
        let subscriptions = [
            cx.subscribe_in(&input, window, Self::handle_input_event),
            // The field reports a move of the caret only as a change of itself.
            cx.observe_in(&input, window, |this, _, window, cx| {
                this.caret_may_have_moved(window, cx)
            }),
        ];
        Self {
            input,
            url: String::new(),
            address: PageAddress::default(),
            bookmark: BookmarkState::default(),
            reader_view: ReaderView::default(),
            zoom: 1.,
            theme: Theme::default(),
            field_theme: None,
            engine: None,
            tab: None,
            extension_input_tab: None,
            privacy,
            omnibox: Omnibox::new(),
            suggestions: Vec::new(),
            selected: None,
            is_editing: false,
            is_suspended: false,
            is_edited: false,
            commits_to_new_tab: false,
            shown: String::new(),
            length_before_deleting: None,
            site_settings_button: Rc::default(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_engine(&mut self, engine: Option<Engine>) {
        self.engine = engine;
    }

    pub fn set_extension_keywords(
        &mut self,
        keywords: &[ExtensionKeyword],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_private = self.privacy.is_private();
        self.omnibox.set_extension_keywords(
            keywords
                .iter()
                .filter(|keyword| !is_private || keyword.runs_in_private_windows),
        );
        self.follow_omnibox(window, cx);
    }

    pub fn extension_suggestions_arrived(
        &mut self,
        extension_load: u64,
        query: u64,
        suggestions: &[ExtensionSuggestion],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.omnibox
            .extension_suggestions_arrived(extension_load, query, suggestions);
        self.follow_omnibox(window, cx);
    }

    pub fn set_tab(&mut self, tab: Option<TabId>) {
        self.tab = tab;
    }

    fn change_extension_input(&mut self, extension_load: u64, query: u64, text: &str) {
        let Some(engine) = &self.engine else {
            return;
        };
        let tab = self.tab.filter(|_| !text.is_empty());
        if let Some(old_tab) = self.extension_input_tab
            && Some(old_tab) != tab
        {
            engine.change_extension_input(old_tab, extension_load, 0, "");
        }
        if let Some(tab) = tab {
            engine.change_extension_input(tab, extension_load, query, text);
        }
        self.extension_input_tab = tab;
    }

    pub fn suggestions_arrived(
        &mut self,
        query: u64,
        suggestions: &[Suggestion],
        is_final: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.omnibox
            .suggestions_arrived(query, suggestions, is_final);
        self.follow_omnibox(window, cx);
    }

    /// Does what the omnibox decided in the calls since the last time.
    fn follow_omnibox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for event in self.omnibox.take_events() {
            match event {
                OmniboxEvent::Query { id, text } if text.trim().is_empty() => {
                    if let Some(engine) = &self.engine {
                        engine.cancel_suggestions();
                    }
                    self.suggestions_arrived(id, &[], true, window, cx);
                }
                OmniboxEvent::Query { id, text } => {
                    if let Some(engine) = &self.engine {
                        engine.query_suggestions(id, &text, self.privacy.is_private());
                    }
                }
                OmniboxEvent::CancelQuery => {
                    if let Some(engine) = &self.engine {
                        engine.cancel_suggestions();
                    }
                }
                OmniboxEvent::Display {
                    text,
                    selection_start,
                } => {
                    let selection = selection_start..text.len();
                    self.show_text(text, window, cx);
                    self.input
                        .update(cx, |input, cx| input.set_selected_range(selection, cx));
                }
                OmniboxEvent::Popup {
                    suggestions,
                    selected,
                } => {
                    self.suggestions = suggestions;
                    self.selected = selected;
                    cx.notify();
                }
                OmniboxEvent::Commit {
                    text,
                    destination_kind,
                    used,
                } => self.submit(text, destination_kind, used, cx),
                OmniboxEvent::ExtensionInputChanged {
                    extension_load,
                    query,
                    text,
                } => self.change_extension_input(extension_load, query, &text),
                OmniboxEvent::ExtensionInputEntered {
                    extension_load,
                    suggestion,
                    text,
                } => {
                    self.extension_input_tab = None;
                    if let (Some(engine), Some(tab)) = (&self.engine, self.tab) {
                        engine.enter_extension_input(
                            tab,
                            extension_load,
                            suggestion,
                            &text,
                            self.commits_to_new_tab,
                        );
                    }
                }
                OmniboxEvent::DeleteExtensionSuggestion {
                    extension_load,
                    suggestion,
                } => {
                    if let (Some(engine), Some(tab)) = (&self.engine, self.extension_input_tab) {
                        engine.delete_extension_suggestion(tab, extension_load, suggestion);
                    }
                }
                OmniboxEvent::ExtensionInputAccepted => {
                    self.show_url(window, cx);
                    cx.emit(LocationBarEvent::Cancel);
                }
            }
        }
    }

    /// Goes to the copied text as if the user had typed it over the old text.
    pub fn go_to_copied(&mut self, text: &str, in_new_tab: bool, cx: &mut Context<Self>) {
        let text = on_one_line(text);
        if !text.is_empty() {
            cx.emit(LocationBarEvent::Submit {
                text,
                destination_kind: LocationBarDestination::Url,
                used: None,
                in_new_tab,
            });
        }
    }

    fn submit(
        &mut self,
        text: String,
        destination_kind: LocationBarDestination,
        used: Option<LocationBarUse>,
        cx: &mut Context<Self>,
    ) {
        let in_new_tab = std::mem::take(&mut self.commits_to_new_tab);
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        // The field shows the URL decoded, and that text could read as another address or as a search.
        let (text, destination_kind, used) = if self.is_edited {
            (text.to_owned(), destination_kind, used)
        } else {
            (self.url.clone(), LocationBarDestination::Url, None)
        };
        cx.emit(LocationBarEvent::Submit {
            text,
            destination_kind,
            used,
            in_new_tab,
        });
    }

    fn caret_may_have_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        if !self.is_editing || self.is_suspended || input.value() != self.shown {
            return;
        }
        let selection = input.selected_range();
        self.omnibox.caret_moved(selection.end == self.shown.len());
        // The caret left the selected completion at its end, as with the right arrow key.
        if selection == (self.shown.len()..self.shown.len()) {
            self.omnibox.accept_completion();
        }
        let shown = self.shown.clone();
        self.follow_omnibox(window, cx);
        // Without its completion, the text ends earlier. The caret stays where the user put it.
        if self.shown != shown && selection.end <= self.shown.len() {
            self.input
                .update(cx, |input, cx| input.set_selected_range(selection, cx));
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
            // GPUI also sends this when the window becomes active again. The user goes on with the text they left.
            InputEvent::Focus => {
                self.start_editing(window, cx);
                self.set_suspended(false, window, cx);
            }
            InputEvent::Blur => {
                // GPUI also sends this when the window becomes inactive, and the field still has the keyboard then.
                if self.is_focused(window, cx) {
                    self.set_suspended(true, window, cx);
                } else {
                    self.show_url(window, cx);
                }
                cx.notify();
            }
            InputEvent::PressEnter { secondary, .. } => {
                self.commits_to_new_tab = *secondary;
                self.omnibox.return_pressed();
                self.follow_omnibox(window, cx);
                self.commits_to_new_tab = false;
            }
            // gpui-component sends `Change` only for edits by the user, not for `set_value`.
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                // GPUI sends this for the Enter key too, which changes nothing and can have ended the editing.
                if !self.is_editing && text == self.shown {
                    return;
                }
                let caret = input.read(cx).selected_range();
                let deleted = self
                    .length_before_deleting
                    .take()
                    .is_some_and(|length| text.len() < length);
                if !self.is_editing {
                    self.is_editing = true;
                    self.omnibox.begin_editing(&text);
                }
                self.is_edited = true;
                self.shown = text;
                self.omnibox.text_edited(
                    &self.shown,
                    deleted,
                    caret == (self.shown.len()..self.shown.len()),
                );
                self.follow_omnibox(window, cx);
            }
        }
    }

    fn set_suspended(&mut self, suspended: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_suspended = suspended;
        self.omnibox.set_suspended(suspended);
        self.follow_omnibox(window, cx);
        cx.notify();
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn selected_text(&self, cx: &App) -> String {
        let input = self.input.read(cx);
        input.value()[input.selected_range()].to_owned()
    }

    /// The rows that show under the field.
    pub fn suggestions(&self) -> &[Suggestion] {
        if self.is_suspended {
            &[]
        } else {
            &self.suggestions
        }
    }

    pub fn selected_suggestion(&self) -> Option<usize> {
        self.selected.filter(|_| !self.is_suspended)
    }

    fn will_delete(&mut self, cx: &mut Context<Self>) {
        self.length_before_deleting = Some(self.input.read(cx).value().len());
    }

    fn show_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.shown.clone_from(&text);
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// An `address` that the engine did not report yet shows the URL itself.
    pub fn set_url(
        &mut self,
        url: &str,
        address: PageAddress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.url == url && self.address == address {
            return;
        }
        self.url = url.to_owned();
        self.address = address;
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

    pub fn set_theme(&mut self, theme: Theme, field_theme: Option<Theme>, cx: &mut Context<Self>) {
        self.theme = theme;
        self.field_theme = field_theme;
        cx.notify();
    }

    fn show_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.omnibox.end_editing();
        self.follow_omnibox(window, cx);
        self.is_editing = false;
        self.is_suspended = false;
        let text = self.text_for_url(&self.address.display_text);
        self.show_text(text, window, cx);
    }

    fn text_for_url(&self, reported: &str) -> String {
        if hides_address(&self.url) {
            String::new()
        } else if reported.is_empty() {
            self.url.clone()
        } else {
            reported.to_owned()
        }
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
        self.is_edited = false;
        let text = self.text_for_url(&self.address.address_text);
        self.omnibox.begin_editing(&text);
        self.follow_omnibox(window, cx);
        self.show_text(text, window, cx);
        self.select_all(window, cx);
        cx.notify();
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.select_all(window, cx));
    }

    fn render_security(&self, is_focused: bool) -> Option<impl IntoElement + use<>> {
        if !self.address.is_insecure {
            return None;
        }
        let theme = self.field_theme.unwrap_or(self.theme);
        Some(
            div()
                .id("not-secure")
                .debug_selector(|| "not-secure".into())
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
        if hides_address(&self.url) {
            return None;
        }
        let theme = self.field_theme.unwrap_or(self.theme);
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
                }))
                .when(self.bookmark.can_bookmark, |this| {
                    let page = DraggedPage {
                        address: self.text_for_url(&self.address.display_text).into(),
                        theme,
                    };
                    let location_bar = cx.entity().downgrade();
                    this.on_drag(page, move |page, _, _, cx| {
                        location_bar
                            .update(cx, |_, cx| cx.emit(LocationBarEvent::PageDragged))
                            .ok();
                        cx.new(|_| page.clone())
                    })
                }),
        )
    }

    fn render_reader_view_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let theme = self.field_theme.unwrap_or(self.theme);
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
        let theme = self.field_theme.unwrap_or(self.theme);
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
        let theme = self.field_theme.unwrap_or(self.theme);
        let BookmarkState {
            can_bookmark,
            is_bookmarked,
        } = self.bookmark;
        let (action, icon, selector) = if is_bookmarked {
            (
                "Remove Bookmark",
                IconName::StarFill,
                "bookmark-star-filled",
            )
        } else {
            (
                "Bookmark This Page",
                IconName::Star,
                "bookmark-star-outlined",
            )
        };
        let label: SharedString =
            format!("{action} ({}D)", crate::platform_text::SECONDARY_KEY).into();
        div()
            .id("bookmark-star")
            .debug_selector(|| selector.into())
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
            .child(Icon::new(icon).size(px(14.)))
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
            .debug_selector(|| "location-field".into())
            .key_context("LocationBar")
            .relative()
            .flex_1()
            .min_w_0()
            // The input lets Escape through when it has nothing of its own to dismiss. The first Escape then closes the
            // suggestions. The next Escape gives up the keyboard focus.
            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                let closed_suggestions = this.omnibox.escape_pressed();
                this.follow_omnibox(window, cx);
                if closed_suggestions {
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
            .on_action(cx.listener(|this, _: &DeleteSuggestion, window, cx| {
                if this.omnibox.delete_selected_suggestion() {
                    this.follow_omnibox(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &input::MoveUp, window, cx| {
                this.omnibox.select_previous();
                this.follow_omnibox(window, cx)
            }))
            .on_action(cx.listener(|this, _: &input::MoveDown, window, cx| {
                this.omnibox.select_next();
                this.follow_omnibox(window, cx)
            }))
            // A press on the rest of the toolbar moves the window. A press in the field must not move it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Input::new(&self.input)
                    .h(px(30.))
                    .when_some(self.field_theme, |this, theme| {
                        this.bg(theme.field)
                            .border_color(theme.border)
                            .text_color(theme.text)
                    })
                    // The browser shows its own menu. An empty one of gpui-component shows nothing.
                    .context_menu({
                        let location_bar = cx.entity().downgrade();
                        move |menu, _, cx| {
                            location_bar
                                .update(cx, |_, cx| cx.emit(LocationBarEvent::ShowMenu))
                                .ok();
                            menu
                        }
                    })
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
    fn choose_suggestion(
        &mut self,
        index: usize,
        in_new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commits_to_new_tab = in_new_tab;
        self.omnibox.suggestion_clicked(index);
        self.follow_omnibox(window, cx);
        self.commits_to_new_tab = false;
    }

    fn render_suggestions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.suggestions().is_empty() {
            return None;
        }
        let theme = self.theme;
        let rows = self
            .suggestions()
            .iter()
            .enumerate()
            .map(|(index, suggestion)| {
                let is_selected = self.selected == Some(index);
                let icon = match suggestion.kind {
                    SuggestionKind::Url | SuggestionKind::RemoteUrl => IconName::Globe,
                    SuggestionKind::BrowserPage => IconName::AppWindow,
                    SuggestionKind::History => IconName::Clock,
                    SuggestionKind::Bookmark => IconName::Star,
                    SuggestionKind::Search | SuggestionKind::ChooseSearchEngine => IconName::Search,
                    SuggestionKind::Extension => IconName::Puzzle,
                };

                let (primary, secondary): (SharedString, Option<SharedString>) =
                    match (&suggestion.title, suggestion.kind) {
                        (
                            Some(title),
                            SuggestionKind::History
                            | SuggestionKind::Bookmark
                            | SuggestionKind::BrowserPage
                            | SuggestionKind::Extension,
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
                    .debug_selector(move || format!("suggestion-{index}"))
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
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            let in_new_tab = event.modifiers().secondary(cx);
                            this.choose_suggestion(index, in_new_tab, window, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.choose_suggestion(index, true, window, cx)
                        }),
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

/// A copied address can be broken into lines.
pub fn on_one_line(text: &str) -> String {
    let separator = if text.contains("://") { "" } else { " " };
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.join(separator).trim().to_owned()
}

pub fn zoom_percent(zoom: f64) -> String {
    format!("{}%", (zoom * 100.).round() as i64)
}

/// The new tab page shows an empty field. So the field shows its placeholder, which offers to search.
fn hides_address(url: &str) -> bool {
    matches!(url, "" | "about:newtab" | "about:blank")
}
