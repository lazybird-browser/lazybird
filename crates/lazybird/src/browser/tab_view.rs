//! The panel that lists the open tabs and searches them. It hangs from its button, beside the tabs.

use gpui::{
    Anchor, AnyElement, Context, Entity, FocusHandle, Focusable as _, MouseButton, Pixels,
    ScrollHandle, Size, Subscription, Window, anchored, canvas, deferred, div, prelude::*, px,
};
use gpui_component::{
    Icon,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use super::{
    Browser, Tab, TabLayout, ToggleTabView,
    new_tab_page::is_new_tab_page,
    sidebar::{TabIconLook, tab_icon},
    toolbar::{toolbar_button, tooltip},
};
use crate::{engine::TabId, theme::Theme};

const PANEL_WIDTH: f32 = 560.;
const PANEL_MAX_HEIGHT: f32 = 560.;
const ROW_HEIGHT: f32 = 34.;
const MAX_SITE_WIDTH: f32 = 180.;
const WINDOW_MARGIN: f32 = 8.;
/// The room that the panel leaves above or below it for its button.
const ROOM_FOR_BUTTON: f32 = 56.;

/// What the panel lists. The user switches between them at the top of the panel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    OpenTabs,
}

impl Mode {
    const ALL: [Self; 1] = [Self::OpenTabs];

    fn label(self) -> &'static str {
        match self {
            Self::OpenTabs => "Open Tabs",
        }
    }

    fn selector(self) -> &'static str {
        match self {
            Self::OpenTabs => "tab-view-open-tabs",
        }
    }
}

pub(super) struct TabView {
    mode: Mode,
    query: Entity<InputState>,
    /// The tab that the user moved to with the keyboard, or the first match of the query.
    selected: Option<TabId>,
    scroll: ScrollHandle,
    window_size: Size<Pixels>,
    _subscription: Subscription,
}

impl Browser {
    pub(super) fn toggle_tab_view(
        &mut self,
        _: &ToggleTabView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab_view.is_some() {
            self.focus_page(window, cx);
        } else {
            self.open_tab_view(window, cx);
        }
    }

    fn open_tab_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search tabs"));
        let subscription = cx.subscribe_in(
            &query,
            window,
            |this, query, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let first_match = if query.read(cx).value().trim().is_empty() {
                        None
                    } else {
                        this.tabs_in_view(cx).first().map(|tab| tab.id)
                    };
                    this.select_in_tab_view(first_match, cx);
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(tab) = this.selected_in_tab_view(cx) {
                        this.go_to_tab_in_view(tab, window, cx);
                    }
                }
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        window.focus(&query.focus_handle(cx), cx);
        // The panel would cover the sidebar that opened over the page, and the pointer leaves it for the panel.
        self.sidebar.peek = false;
        self.sidebar.peek_task = None;
        self.hovered_tab = None;
        self.tab_view = Some(TabView {
            mode: Mode::OpenTabs,
            query,
            selected: None,
            scroll: ScrollHandle::new(),
            window_size: window.viewport_size(),
            _subscription: subscription,
        });
        self.select_in_tab_view(None, cx);
    }

    /// The panel closes whenever the keyboard goes to something else in the window.
    pub(super) fn close_tab_view(&mut self, cx: &mut Context<Self>) {
        if self.tab_view.take().is_some() {
            cx.notify();
        }
    }

    /// `None` while the panel is closed.
    pub(super) fn tab_view_focus(&self, cx: &gpui::App) -> Option<FocusHandle> {
        let view = self.tab_view.as_ref()?;
        Some(view.query.focus_handle(cx))
    }

    pub(super) fn fit_tab_view(&mut self, window: &Window) {
        if let Some(view) = &mut self.tab_view {
            view.window_size = window.viewport_size();
        }
    }

    fn go_to_tab_in_view(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        self.activate_tab(tab, window, cx);
        self.focus_active_tab(window, cx);
    }

    /// The tabs that match the query, in the order of the tab list. The name of a group finds its tabs.
    fn tabs_in_view(&self, cx: &gpui::App) -> Vec<&Tab> {
        let Some(view) = &self.tab_view else {
            return Vec::new();
        };
        let query = view.query.read(cx).value().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        self.tabs
            .iter()
            .filter(|tab| {
                let group = tab.group.and_then(|id| self.group(id));
                let searched = format!(
                    "{} {} {}",
                    self.shown_tab_title(tab),
                    tab.url,
                    group.map_or("", |group| &group.name)
                )
                .to_lowercase();
                words.iter().all(|word| searched.contains(word))
            })
            .collect()
    }

    /// The active tab, until the user selects another one.
    fn selected_in_tab_view(&self, cx: &gpui::App) -> Option<TabId> {
        let tabs = self.tabs_in_view(cx);
        let selected = self.tab_view.as_ref()?.selected;
        [selected, self.active_tab]
            .into_iter()
            .flatten()
            .find(|tab| tabs.iter().any(|shown| shown.id == *tab))
            .or_else(|| tabs.first().map(|tab| tab.id))
    }

    fn select_in_tab_view(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.tab_view {
            view.selected = tab;
        }
        let selected = self.selected_in_tab_view(cx);
        let row = self
            .tabs_in_view(cx)
            .iter()
            .position(|tab| Some(tab.id) == selected);
        if let (Some(view), Some(row)) = (&self.tab_view, row) {
            view.scroll.scroll_to_item(row);
        }
        cx.notify();
    }

    fn move_tab_view_selection(&mut self, offset: isize, cx: &mut Context<Self>) {
        let selected = self.selected_in_tab_view(cx);
        let tabs = self.tabs_in_view(cx);
        let Some(row) = tabs.iter().position(|tab| Some(tab.id) == selected) else {
            return;
        };
        let row = (row as isize + offset).rem_euclid(tabs.len() as isize) as usize;
        let tab = tabs[row].id;
        self.select_in_tab_view(Some(tab), cx);
    }

    pub(super) fn render_tab_view_button(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bounds = self.tab_view_button.clone();
        let is_open = self.tab_view.is_some();
        toolbar_button("tab-view", IconName::GalleryVerticalEnd, true, theme)
            .relative()
            .when(is_open, |this| this.bg(theme.hover))
            .when(!is_open, |this| this.tooltip(tooltip("Tab View")))
            .child(
                canvas(move |button, _, _| bounds.set(button), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .on_click(
                cx.listener(|this, _, window, cx| this.toggle_tab_view(&ToggleTabView, window, cx)),
            )
            .children(self.render_tab_view(theme, cx))
    }

    fn render_tab_view(&self, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.tab_view.as_ref()?;
        let width = px(PANEL_WIDTH).min(view.window_size.width - px(2. * WINDOW_MARGIN));
        let max_height = px(PANEL_MAX_HEIGHT)
            .min(view.window_size.height - px(ROOM_FOR_BUTTON + WINDOW_MARGIN))
            .max(px(4. * ROW_HEIGHT));

        let modes = div()
            .flex_none()
            .px_2()
            .flex()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .children(
                Mode::ALL.map(|mode| self.render_tab_view_mode(mode, view.mode == mode, theme, cx)),
            );
        let contents = match view.mode {
            Mode::OpenTabs => self.render_open_tabs(view, theme, cx),
        };

        let card = div()
            .id("tab-view-panel")
            .debug_selector(|| "tab-view-panel".into())
            .key_context("TabView")
            .occlude()
            .w(width)
            .max_h(max_height)
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_xl()
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The panel is a child of its button, which would close the panel.
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    // The button closes the panel itself. A press on the menu of a tab is outside the panel too.
                    if !this.page_popup_is_open()
                        && !this.tab_view_button.get().contains(&event.position)
                    {
                        this.focus_page(window, cx);
                    }
                }),
            )
            .on_action(
                cx.listener(|this, _: &input::Escape, window, cx| this.focus_page(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &input::MoveUp, _, cx| this.move_tab_view_selection(-1, cx)),
            )
            .on_action(
                cx.listener(|this, _: &input::MoveDown, _, cx| this.move_tab_view_selection(1, cx)),
            )
            .child(modes)
            .children(contents);

        // As a child of the button, the panel follows it to another place in the same frame.
        let (place, corner) = if self.tab_layout() == TabLayout::Horizontal {
            (div().bottom(px(-6.)), Anchor::TopLeft)
        } else {
            (div().top(px(-6.)), Anchor::BottomLeft)
        };
        Some(
            place
                .absolute()
                .left_0()
                .size_0()
                .child(
                    deferred(
                        anchored()
                            .anchor(corner)
                            .snap_to_window_with_margin(px(WINDOW_MARGIN))
                            .child(card),
                    )
                    .with_priority(1),
                )
                .into_any_element(),
        )
    }

    fn render_tab_view_mode(
        &self,
        mode: Mode,
        is_shown: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = match mode {
            Mode::OpenTabs => self.tabs.len(),
        };
        div()
            .id(mode.selector())
            .debug_selector(move || mode.selector().into())
            .relative()
            .h(px(36.))
            .px_2()
            .flex()
            .items_center()
            .gap_1p5()
            .when(!is_shown, |this| {
                this.text_color(theme.muted_text)
                    .hover(|this| this.text_color(theme.text))
            })
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(mode.label()),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.muted_text)
                    .child(count.to_string()),
            )
            .when(is_shown, |this| {
                this.child(
                    div()
                        .absolute()
                        .left_2()
                        .right_2()
                        .bottom_0()
                        .h(px(2.))
                        .rounded_full()
                        .bg(theme.accent),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(view) = &mut this.tab_view {
                    view.mode = mode;
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    fn render_open_tabs(
        &self,
        view: &TabView,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let selected = self.selected_in_tab_view(cx);
        let rows: Vec<AnyElement> = self
            .tabs_in_view(cx)
            .into_iter()
            .map(|tab| self.render_tab_view_row(tab, selected == Some(tab.id), theme, cx))
            .collect();
        let has_no_match = rows.is_empty();
        [
            div()
                .flex_none()
                .mx_2()
                .mt_2()
                .rounded_md()
                .bg(theme.hover)
                .child(
                    Input::new(&view.query).h(px(32.)).appearance(false).prefix(
                        Icon::new(IconName::Search)
                            .size(px(14.))
                            .text_color(theme.muted_text),
                    ),
                )
                .into_any_element(),
            div()
                .id("tab-view-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&view.scroll)
                .p_2()
                .flex()
                .flex_col()
                .children(rows)
                .when(has_no_match, |this| {
                    this.child(
                        div()
                            .debug_selector(|| "tab-view-no-match".into())
                            .p_2()
                            .text_color(theme.muted_text)
                            .child("No tabs match."),
                    )
                })
                .into_any_element(),
        ]
    }

    fn render_tab_view_row(
        &self,
        tab: &Tab,
        is_selected: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let pinned = tab.pinned;
        let site = if is_new_tab_page(&tab.url) {
            String::new()
        } else {
            tab.site().to_owned()
        };
        let group = tab.group.and_then(|group| self.group(group));

        let title = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(self.active_tab == Some(id), |this| {
                        this.font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .child(self.shown_tab_title(tab)),
            )
            .when_some(group, |this, group| {
                let name = group.display_name();
                this.child(
                    div()
                        .id(("tab-view-group", id))
                        .debug_selector(move || format!("tab-view-group-{id}"))
                        .flex_none()
                        .size(px(10.))
                        .rounded_xs()
                        .bg(group.color.hsla())
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(name.clone()).build(window, cx)
                        }),
                )
            });

        let end = if pinned {
            div()
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted_text)
                .child(Icon::new(IconName::Pin).size(px(12.)))
                .into_any_element()
        } else {
            div()
                .id(("tab-view-close", id))
                .debug_selector(move || format!("tab-view-close-{id}"))
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .text_color(theme.muted_text)
                .invisible()
                .group_hover("tab-view-row", |this| this.visible())
                .when(is_selected, |this| this.visible())
                .hover(|this| this.bg(theme.hover).text_color(theme.text))
                .child(Icon::new(IconName::X).size(px(13.)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_tab(id, window, cx);
                }))
                .into_any_element()
        };

        div()
            .id(("tab-view-row", id))
            .debug_selector(move || format!("tab-view-row-{id}"))
            .group("tab-view-row")
            .flex_none()
            .h(px(ROW_HEIGHT))
            .pl_2()
            .pr_1p5()
            .flex()
            .items_center()
            .gap_2p5()
            .rounded_md()
            .when(is_selected, |this| this.bg(theme.hover))
            .when(!is_selected, |this| {
                this.hover(|this| this.bg(theme.hover.opacity(0.6)))
            })
            .child(tab_icon(tab.favicon.clone(), TabIconLook::of(tab), theme))
            .child(title)
            .children(self.render_tab_indicators(tab, theme, cx))
            .child(
                div()
                    .flex_none()
                    .max_w(px(MAX_SITE_WIDTH))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.))
                    .text_color(theme.muted_text)
                    .child(site),
            )
            .child(end)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.go_to_tab_in_view(id, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    if !pinned {
                        this.close_tab(id, window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_tab_menu(id, window, cx)
                }),
            )
            .into_any_element()
    }
}
