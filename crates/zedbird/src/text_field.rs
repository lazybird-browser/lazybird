//! A one-line field for short text, such as the name of a tab group.
//!
//! Like the location bar, it edits at its end only.

use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    SharedString, Window, div, prelude::*, px,
};

use crate::theme::Theme;

pub enum TextFieldEvent {
    Changed(String),
    /// The user pressed enter.
    Submit,
    /// The user pressed escape.
    Cancel,
}

pub struct TextField {
    focus_handle: FocusHandle,
    text: String,
    placeholder: SharedString,
    all_selected: bool,
}

impl TextField {
    pub fn new(
        text: impl Into<String>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            text: text.into(),
            placeholder: placeholder.into(),
            all_selected: false,
        }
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
        self.set_text(String::new(), cx);
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let text = text.lines().collect::<Vec<_>>().join(" ");
        self.insert(&text, cx);
    }

    fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        let mut new_text = if self.all_selected {
            String::new()
        } else {
            self.text.clone()
        };
        new_text.push_str(text);
        self.set_text(new_text, cx);
    }

    fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.all_selected = false;
        if self.text != text {
            self.text = text;
            cx.emit(TextFieldEvent::Changed(self.text.clone()));
        }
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
            "enter" => cx.emit(TextFieldEvent::Submit),
            "escape" => cx.emit(TextFieldEvent::Cancel),
            "backspace" => {
                let text = if self.all_selected {
                    String::new()
                } else if modifiers.alt {
                    let trimmed = self.text.trim_end_matches(|c: char| !c.is_alphanumeric());
                    let word_start = trimmed
                        .rfind(|c: char| !c.is_alphanumeric())
                        .map_or(0, |index| index + 1);
                    self.text[..word_start].to_owned()
                } else {
                    let mut text = self.text.clone();
                    text.pop();
                    text
                };
                self.set_text(text, cx);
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

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let focused = self.focus_handle.is_focused(window);
        let is_empty = self.text.is_empty();

        div()
            .id("text-field")
            .key_context("TextField")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    cx.stop_propagation();
                }),
            )
            .w_full()
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded_md()
            .bg(theme.field)
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .cursor_text()
            .whitespace_nowrap()
            .when(is_empty, |this| {
                this.child(
                    div()
                        .text_color(theme.muted_text)
                        .child(self.placeholder.clone()),
                )
            })
            .when(!is_empty, |this| {
                this.child(
                    div()
                        .when(focused && self.all_selected, |this| {
                            this.bg(theme.selection).rounded_sm()
                        })
                        .child(SharedString::from(self.text.clone())),
                )
            })
            .when(focused && !self.all_selected, |this| {
                this.child(div().flex_none().w(px(1.5)).h(px(16.)).bg(theme.accent))
            })
    }
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
