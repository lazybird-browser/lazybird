//! The field at the top of the window that shows the active tab's URL and takes what to load.
//!
//! It is gpui-component's text input, which edits anywhere in the text, selects, and takes input methods.

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton, Subscription, Window,
    div, prelude::*,
};
use gpui_component::input::{self, Input, InputEvent, InputState};

use crate::engine::EditCommand;

pub enum LocationBarEvent {
    /// The user asked to load what they typed.
    Submit(String),
    /// The user gave up on editing.
    Cancel,
}

pub struct LocationBar {
    input: Entity<InputState>,
    /// The active tab's URL, which shows while the field is not being edited.
    url: String,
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
            // Focusing the field selects the URL, so that typing replaces it.
            InputEvent::Focus => input.update(cx, |input, cx| input.select_all(window, cx)),
            // What the user typed and left goes, and the URL shows again.
            InputEvent::Blur => self.show_url(window, cx),
            InputEvent::PressEnter { .. } => {
                let text = input.read(cx).value().trim().to_owned();
                if !text.is_empty() {
                    cx.emit(LocationBarEvent::Submit(text));
                }
            }
            InputEvent::Change => {}
        }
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
    }

    fn show_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url.clone();
        self.input
            .update(cx, |input, cx| input.set_value(url, window, cx));
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.select_all(window, cx));
    }

    /// Carries out an edit from the Edit menu, which the field's own key bindings already cover.
    pub fn edit(&mut self, command: EditCommand, window: &mut Window, cx: &mut Context<Self>) {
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
}

impl Render for LocationBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(Input::new(&self.input).h(gpui::px(28.)))
    }
}

impl EventEmitter<LocationBarEvent> for LocationBar {}

impl Focusable for LocationBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}
