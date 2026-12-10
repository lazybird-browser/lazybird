//! The field at the top of the window that shows the active tab's URL and takes what to load.
//!
//! It edits at its end only, which is enough for typing a URL or a search, pasting one, or replacing the whole text.

use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    SharedString, Window, div, prelude::*, px,
};

use crate::theme::Theme;

pub enum LocationBarEvent {
    /// The user asked to load what they typed.
    Submit(String),
    /// The user gave up on editing.
    Cancel,
}

pub struct LocationBar {
    focus_handle: FocusHandle,
    /// The active tab's URL, which shows while the field is not being edited.
    url: String,
    /// What the user is typing.
    text: String,
    all_selected: bool,
}

impl LocationBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        cx.on_focus(&focus_handle, window, |this, _, cx| {
            this.text = this.url.clone();
            this.all_selected = true;
            cx.notify();
        })
        .detach();
        cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.text = this.url.clone();
            this.all_selected = false;
            cx.notify();
        })
        .detach();

        Self {
            focus_handle,
            url: String::new(),
            text: String::new(),
            all_selected: false,
        }
    }

    pub fn set_url(&mut self, url: &str, window: &Window, cx: &mut Context<Self>) {
        if self.url == url {
            return;
        }
        self.url = url.to_owned();
        // What the user is typing stays until they are done.
        if !self.focus_handle.is_focused(window) {
            self.text = self.url.clone();
        }
        cx.notify();
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.all_selected = true;
        cx.notify();
    }

    pub fn copy(&self, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.text.clone()));
    }

    pub fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        self.text.clear();
        self.all_selected = false;
        cx.notify();
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        // A URL pasted from somewhere else can carry a line break, which a URL never has.
        let text = text.lines().map(str::trim).collect::<String>();
        self.insert(&text, cx);
    }

    fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.all_selected {
            self.text.clear();
            self.all_selected = false;
        }
        self.text.push_str(text);
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        if modifiers.platform || modifiers.control {
            // Shortcuts that are not bound to an action are not for this field.
            return;
        }

        match keystroke.key.as_str() {
            "enter" => {
                let text = self.text.trim().to_owned();
                if !text.is_empty() {
                    cx.emit(LocationBarEvent::Submit(text));
                }
            }
            "escape" => {
                self.text = self.url.clone();
                self.all_selected = false;
                cx.emit(LocationBarEvent::Cancel);
            }
            "backspace" => {
                if self.all_selected {
                    self.text.clear();
                    self.all_selected = false;
                } else if modifiers.alt {
                    let trimmed = self.text.trim_end_matches(|c: char| !c.is_alphanumeric());
                    let word_start = trimmed
                        .rfind(|c: char| !c.is_alphanumeric())
                        .map_or(0, |index| index + 1);
                    self.text.truncate(word_start);
                } else {
                    self.text.pop();
                }
            }
            "left" | "right" | "home" | "end" | "up" | "down" => self.all_selected = false,
            "tab" => return,
            _ => match keystroke.key_char.as_deref() {
                Some(text) if !text.chars().any(char::is_control) => self.insert(text, cx),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for LocationBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let focused = self.focus_handle.is_focused(window);
        let text: SharedString = if focused {
            self.text.clone().into()
        } else if self.url.is_empty() {
            "Search or enter an address".into()
        } else {
            self.url.clone().into()
        };
        let placeholder = !focused && self.url.is_empty() || focused && self.text.is_empty();

        div()
            .id("location-bar")
            .key_context("LocationBar")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.focus_handle.is_focused(window) {
                        window.focus(&this.focus_handle, cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .occlude()
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .px_3()
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded_md()
            .bg(theme.field)
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .cursor_text()
            .child(
                div()
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(
                        div()
                            .when(
                                focused && self.all_selected && !self.text.is_empty(),
                                |this| this.bg(theme.selection).rounded_sm(),
                            )
                            .text_color(if placeholder && !focused {
                                theme.muted_text
                            } else {
                                theme.text
                            })
                            .when(!placeholder || !focused, |this| this.child(text)),
                    )
                    .when(focused && !self.all_selected, |this| {
                        this.child(div().w(px(1.5)).h(px(16.)).bg(theme.accent))
                    }),
            )
    }
}

impl EventEmitter<LocationBarEvent> for LocationBar {}

impl Focusable for LocationBar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
