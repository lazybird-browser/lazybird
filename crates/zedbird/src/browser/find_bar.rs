//! Find in page: a bar at the top right of the page with toggles for matching case, whole words and regular
//! expressions, and marks beside the page's scrollbar where the matches are.
//!
//! Plain text is found by the engine, which highlights the matches itself. Whole words and regular expressions are
//! found by a script in the page, which highlights them with the CSS Custom Highlight API. The script also says where
//! every match is, for the marks, in either case.

use gpui::{
    AnyElement, Context, Entity, Focusable as _, MouseButton, SharedString, Subscription, Window,
    div, prelude::*, px, relative,
};
use gpui_component::{
    Icon,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;
use serde::Deserialize;

use super::{Browser, FindNext, FindPrevious};
use crate::{engine::TabId, theme::Theme};

const FIND_SCRIPT: &str = include_str!("find_in_page.js");
const FIND_BAR_WIDTH: f32 = 420.;

pub(super) struct FindBar {
    tab: TabId,
    field: Entity<InputState>,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    current: usize,
    count: Option<usize>,
    /// Where the matches are down the page, from 0 at its top to 1 at its bottom.
    markers: Vec<f32>,
    error: Option<SharedString>,
    /// The script run last, whose result is the one that counts.
    request: u64,
    /// What was found last.
    query: String,
    _subscription: Subscription,
}

#[derive(Deserialize)]
struct ScriptResult {
    #[serde(default)]
    count: usize,
    #[serde(default)]
    index: usize,
    #[serde(default)]
    markers: Vec<f32>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Search,
    Next,
    Previous,
    End,
}

impl FindBar {
    pub(super) fn tab_id(&self) -> TabId {
        self.tab
    }

    /// Whether the script finds the matches, rather than the engine.
    fn script_finds(&self) -> bool {
        self.whole_word || self.regex
    }
}

/// Runs the script that finds in the page, with the bar's options. Ending a search that the engine made leaves the page's
/// highlights alone, which the engine clears.
fn evaluate_find(bar: &FindBar, query: &str, action: Action, engine: &crate::engine::Engine) {
    let options = serde_json::json!({
        "action": match action {
            Action::Search => "search",
            Action::Next => "next",
            Action::Previous => "previous",
            Action::End => "end",
        },
        "query": query,
        "caseSensitive": bar.case_sensitive,
        "word": bar.whole_word,
        "regex": bar.regex,
        "select": bar.script_finds(),
    });
    let script = FIND_SCRIPT.replace("__OPTIONS__", &options.to_string());
    engine.evaluate(bar.tab, bar.request, &script);
}

impl Browser {
    /// Opens the find bar for the active tab, or puts the keyboard back in it.
    pub(super) fn open_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab else {
            return;
        };
        if let Some(bar) = &self.find_bar
            && bar.tab == tab
        {
            let field = bar.field.clone();
            window.focus(&field.focus_handle(cx), cx);
            field.update(cx, |field, cx| field.select_all(window, cx));
            return;
        }
        self.close_find_bar(window, cx);

        // The bar starts with what was found last.
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Find in page"));
        let subscription = cx.subscribe_in(
            &field,
            window,
            |this, _: &Entity<InputState>, event: &InputEvent, _, cx| match event {
                // NB: The field reports a change for Enter too, which changes nothing.
                InputEvent::Change => {
                    if this
                        .find_bar
                        .as_ref()
                        .is_some_and(|bar| *bar.field.read(cx).value() != *bar.query)
                    {
                        this.run_find(Action::Search, cx)
                    }
                }
                InputEvent::PressEnter { shift, .. } => this.run_find(
                    if *shift {
                        Action::Previous
                    } else {
                        Action::Next
                    },
                    cx,
                ),
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        if let Some(previous) = self.last_find_query.clone() {
            field.update(cx, |field, cx| field.set_value(previous, window, cx));
        }
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.select_all(window, cx));
        self.find_bar = Some(FindBar {
            tab,
            field,
            case_sensitive: false,
            whole_word: false,
            regex: false,
            current: 0,
            count: None,
            markers: Vec::new(),
            error: None,
            request: 0,
            query: String::new(),
            _subscription: subscription,
        });
        self.run_find(Action::Search, cx);
        cx.notify();
    }

    pub(super) fn close_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.find_bar.take() else {
            return;
        };
        let query = bar.field.read(cx).value().to_string();
        if !query.is_empty() {
            self.last_find_query = Some(query);
        }
        if let Some(engine) = &self.engine {
            engine.find_end(bar.tab);
            evaluate_find(&bar, "", Action::End, engine);
        }
        if bar.field.focus_handle(cx).is_focused(window) {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    /// Finds again, as after the page loads.
    pub(super) fn refresh_find(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.find_bar.as_ref().is_some_and(|bar| bar.tab == tab) {
            self.run_find(Action::Search, cx);
        }
    }

    fn run_find(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let Some(bar) = &mut self.find_bar else {
            return;
        };
        let query = bar.field.read(cx).value().to_string();
        self.next_script_request += 1;
        bar.request = self.next_script_request;
        bar.error = None;
        if action == Action::Search {
            bar.current = 0;
            bar.count = None;
            bar.markers.clear();
            bar.query = query.clone();
        }
        let bar = self.find_bar.as_ref().expect("the bar is open");
        if !bar.script_finds() {
            match action {
                Action::Search if query.is_empty() => engine.find_end(bar.tab),
                Action::Search => engine.find(bar.tab, &query, bar.case_sensitive),
                Action::Next => engine.find_next(bar.tab),
                Action::Previous => engine.find_previous(bar.tab),
                Action::End => engine.find_end(bar.tab),
            }
        } else {
            engine.find_end(bar.tab);
        }
        // The script says where the matches are, and finds them itself where the engine cannot. Moving between the
        // matches the engine found moves nothing for the script.
        if bar.script_finds() || action == Action::Search {
            evaluate_find(bar, &query, action, &engine);
        }
        cx.notify();
    }

    pub(super) fn find_result(
        &mut self,
        tab: TabId,
        current: usize,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if let Some(bar) = &mut self.find_bar
            && bar.tab == tab
            && !bar.script_finds()
        {
            bar.current = current;
            bar.count = count;
            cx.notify();
        }
    }

    /// Reads what the script found, unless a later run replaced it.
    pub(super) fn script_result(
        &mut self,
        tab: TabId,
        request: u64,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(bar) = &mut self.find_bar else {
            return false;
        };
        if bar.tab != tab || bar.request != request {
            return false;
        }
        let Some(result) = text
            .filter(|text| !text.is_empty())
            .and_then(|text| serde_json::from_str::<ScriptResult>(&text).ok())
        else {
            return true;
        };
        if let Some(error) = result.error {
            bar.error = Some(error.into());
            bar.count = Some(0);
            bar.markers.clear();
        } else {
            bar.markers = result.markers;
            if bar.script_finds() {
                bar.current = result.index;
                bar.count = Some(result.count);
            }
        }
        cx.notify();
        true
    }

    fn toggle_find_option(
        &mut self,
        option: fn(&mut FindBar) -> &mut bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(bar) = &mut self.find_bar {
            let value = option(bar);
            *value = !*value;
            self.run_find(Action::Search, cx);
        }
    }

    pub(super) fn find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_bar.is_none() {
            self.open_find_bar(window, cx);
            return;
        }
        self.run_find(Action::Next, cx);
    }

    pub(super) fn find_previous(
        &mut self,
        _: &FindPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find_bar.is_none() {
            self.open_find_bar(window, cx);
            return;
        }
        self.run_find(Action::Previous, cx);
    }

    pub(super) fn render_find_bar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let bar = self.find_bar.as_ref()?;
        if self.active_tab != Some(bar.tab) {
            return None;
        }
        let has_query = !bar.field.read(cx).value().is_empty();
        let result: SharedString = match (&bar.error, bar.count) {
            (Some(_), _) => "Invalid".into(),
            _ if !has_query => "".into(),
            (None, Some(0)) => "No matches".into(),
            (None, Some(count)) => format!("{} of {count}", bar.current + 1).into(),
            (None, None) => "\u{2026}".into(),
        };
        let toggle = |id: &'static str, icon: IconName, on: bool, tooltip: &'static str| {
            div()
                .id(id)
                .flex_none()
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .cursor_pointer()
                .when(on, |this| {
                    this.bg(theme.accent.opacity(0.25)).text_color(theme.accent)
                })
                .when(!on, |this| this.text_color(theme.muted_text))
                .hover(|this| this.bg(theme.hover))
                .child(Icon::new(icon).size(px(15.)))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tooltip).build(window, cx)
                })
        };
        let button = |id: &'static str, icon: IconName, enabled: bool| {
            div()
                .id(id)
                .flex_none()
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .when(enabled, |this| {
                    this.cursor_pointer()
                        .text_color(theme.text)
                        .hover(|this| this.bg(theme.hover))
                })
                .when(!enabled, |this| {
                    this.text_color(theme.muted_text).opacity(0.5)
                })
                .child(Icon::new(icon).size(px(15.)))
        };
        let can_move = bar.count.is_some_and(|count| count > 0);

        Some(
            div()
                .id("find-bar")
                .absolute()
                .top_2()
                .right_6()
                .w(px(FIND_BAR_WIDTH))
                .p_1()
                .flex()
                .items_center()
                .gap_1()
                .rounded_lg()
                .bg(theme.surface)
                .border_1()
                .border_color(if bar.error.is_some() {
                    theme.warning
                } else {
                    theme.border
                })
                .shadow_lg()
                .occlude()
                .key_context("FindBar")
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                    this.close_find_bar(window, cx)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&bar.field).appearance(false).h(px(26.))),
                )
                .child(
                    div()
                        .flex_none()
                        .px_1()
                        .text_size(px(12.))
                        .text_color(if bar.error.is_some() {
                            theme.warning
                        } else {
                            theme.muted_text
                        })
                        .child(result),
                )
                .child(
                    toggle(
                        "find-case",
                        IconName::CaseSensitive,
                        bar.case_sensitive,
                        "Match Case",
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_find_option(|bar| &mut bar.case_sensitive, cx)
                    })),
                )
                .child(
                    toggle(
                        "find-word",
                        IconName::WholeWord,
                        bar.whole_word,
                        "Match Whole Words",
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_find_option(|bar| &mut bar.whole_word, cx)
                    })),
                )
                .child(
                    toggle(
                        "find-regex",
                        IconName::Regex,
                        bar.regex,
                        "Use Regular Expression",
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_find_option(|bar| &mut bar.regex, cx)
                    })),
                )
                .child(div().w(px(1.)).h(px(18.)).bg(theme.border))
                .child(
                    button("find-previous", IconName::ChevronUp, can_move).on_click(cx.listener(
                        |this, _, window, cx| this.find_previous(&FindPrevious, window, cx),
                    )),
                )
                .child(
                    button("find-next", IconName::ChevronDown, can_move).on_click(
                        cx.listener(|this, _, window, cx| this.find_next(&FindNext, window, cx)),
                    ),
                )
                .child(
                    button("find-close", IconName::X, true).on_click(
                        cx.listener(|this, _, window, cx| this.close_find_bar(window, cx)),
                    ),
                )
                .into_any_element(),
        )
    }

    /// The marks beside the page's scrollbar where the matches are, which leave the mouse to the page.
    pub(super) fn render_find_markers(&self, theme: Theme) -> Option<AnyElement> {
        let bar = self.find_bar.as_ref()?;
        if self.active_tab != Some(bar.tab) || bar.markers.is_empty() {
            return None;
        }
        let current = bar.current;
        Some(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(12.))
                .children(bar.markers.iter().enumerate().map(|(index, &position)| {
                    let is_current = index == current;
                    div()
                        .absolute()
                        .right(px(1.))
                        .top(relative(position.clamp(0., 0.997)))
                        .w(px(if is_current { 10. } else { 7. }))
                        .h(px(if is_current { 4. } else { 3. }))
                        .rounded_sm()
                        .bg(if is_current {
                            gpui::rgb(0xff9632).into()
                        } else {
                            theme.accent.opacity(0.75)
                        })
                }))
                .into_any_element(),
        )
    }
}
