//! The panel that lists the open tabs, of this window or of other machines, and searches them. It hangs from its button,
//! beside the tabs.

mod other_devices;

use gpui::{
    Anchor, AnyElement, App, Context, Entity, FocusHandle, Focusable as _, MouseButton, Pixels,
    ScrollHandle, SharedString, Size, Subscription, Window, anchored, canvas, deferred, div,
    prelude::*, px,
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
use crate::{engine::TabId, tab_groups::GroupColor, theme::Theme};
use other_devices::{Favicons, SyncedTabId};

const PANEL_WIDTH: f32 = 560.;
const PANEL_MAX_HEIGHT: f32 = 560.;
const ROW_HEIGHT: f32 = 34.;
const MAX_SITE_WIDTH: f32 = 180.;
const NO_MATCH: &str = "No tabs match.";
const WINDOW_MARGIN: f32 = 8.;
/// The room that the panel leaves above or below it for its button.
const ROOM_FOR_BUTTON: f32 = 56.;

/// What the panel lists. The user switches between them at the top of the panel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    OpenTabs,
    OtherDevices,
}

impl Mode {
    const ALL: [Self; 2] = [Self::OpenTabs, Self::OtherDevices];

    fn label(self) -> &'static str {
        match self {
            Self::OpenTabs => "Open Tabs",
            Self::OtherDevices => "Other Devices",
        }
    }

    fn selector(self) -> &'static str {
        match self {
            Self::OpenTabs => "tab-view-open-tabs",
            Self::OtherDevices => "tab-view-other-devices",
        }
    }
}

pub(super) struct TabView {
    mode: Mode,
    query: Entity<InputState>,
    /// The tab that the user moved to with the keyboard, or the first match of the query.
    selected: Option<TabId>,
    /// The same among the tabs of other machines.
    selected_synced: Option<SyncedTabId>,
    favicons: Favicons,
    /// Has the keyboard while a message shows in place of the tabs of other machines.
    message_focus: FocusHandle,
    scroll: ScrollHandle,
    window_size: Size<Pixels>,
    _subscription: Subscription,
}

fn search_words(query: &Entity<InputState>, cx: &App) -> Vec<String> {
    let query = query.read(cx).value().to_lowercase();
    query.split_whitespace().map(str::to_owned).collect()
}

/// Whether each word is in one of the texts.
fn matches_query(words: &[String], texts: &[&str]) -> bool {
    let searched = texts.join(" ").to_lowercase();
    words.iter().all(|word| searched.contains(word))
}

fn group_mark(
    id: gpui::ElementId,
    selector: SharedString,
    name: SharedString,
    color: GroupColor,
) -> AnyElement {
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .flex_none()
        .size(px(10.))
        .rounded_xs()
        .bg(color.hsla())
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(name.clone()).build(window, cx)
        })
        .into_any_element()
}

fn row_title(title: SharedString, is_active: bool, group_mark: Option<AnyElement>) -> gpui::Div {
    div()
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
                .when(is_active, |this| {
                    this.font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .child(title),
        )
        .children(group_mark)
}

fn row_site(site: SharedString, theme: Theme) -> gpui::Div {
    div()
        .flex_none()
        .max_w(px(MAX_SITE_WIDTH))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(12.))
        .text_color(theme.muted_text)
        .child(site)
}

fn pin_mark(theme: Theme) -> gpui::Div {
    div()
        .flex_none()
        .size(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.muted_text)
        .child(Icon::new(IconName::Pin).size(px(12.)))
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
            |this, query, event: &InputEvent, window, cx| match (event, this.tab_view_mode()) {
                (InputEvent::Change, Some(Mode::OtherDevices)) => this.synced_search_changed(cx),
                (InputEvent::PressEnter { .. }, Some(Mode::OtherDevices)) => {
                    this.open_selected_synced_tab(window, cx)
                }
                (InputEvent::Change, _) => {
                    let first_match = if search_words(query, cx).is_empty() {
                        None
                    } else {
                        this.tabs_in_view(cx).first().map(|tab| tab.id)
                    };
                    this.select_in_tab_view(first_match, cx);
                }
                (InputEvent::PressEnter { .. }, _) => {
                    if let Some(tab) = this.selected_in_tab_view(cx) {
                        this.go_to_tab_in_view(tab, window, cx);
                    }
                }
                (InputEvent::Focus | InputEvent::Blur, _) => {}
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
            selected_synced: None,
            favicons: Favicons::new(),
            message_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            window_size: window.viewport_size(),
            _subscription: subscription,
        });
        self.select_in_tab_view(None, cx);
    }

    fn tab_view_mode(&self) -> Option<Mode> {
        self.tab_view.as_ref().map(|view| view.mode)
    }

    fn set_tab_view_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.tab_view else {
            return;
        };
        if view.mode == mode {
            return;
        }
        view.mode = mode;
        // The query stays, and finds other tabs now.
        match mode {
            Mode::OpenTabs => self.select_in_tab_view(None, cx),
            Mode::OtherDevices => {
                view.scroll.set_offset(gpui::Point::default());
                self.other_devices_shown(cx);
                self.synced_search_changed(cx);
            }
        }
        self.fit_tab_view_focus(window, cx);
        cx.notify();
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

    /// The open tabs without those that show a new tab page.
    fn listed_open_tabs(&self, cx: &App) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().filter(|tab| {
            // A tab has no address until its first page starts to load.
            !tab.url.is_empty()
                && !is_new_tab_page(&tab.url)
                && !self.is_custom_new_tab_page(&tab.url, cx)
        })
    }

    /// The tabs that match the query, in the order of the tab list. The name of a group finds its tabs.
    fn tabs_in_view(&self, cx: &gpui::App) -> Vec<&Tab> {
        let Some(view) = &self.tab_view else {
            return Vec::new();
        };
        let words = search_words(&view.query, cx);
        self.listed_open_tabs(cx)
            .filter(|tab| {
                let group = tab.group.and_then(|id| self.group(id));
                let group = group.map_or("", |group| &group.name);
                matches_query(&words, &[&self.shown_tab_title(tab), &tab.url, group])
            })
            .collect()
    }

    /// The active tab, or the first one if the list leaves it out, until the user selects another one.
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
        if self.tab_view_mode() == Some(Mode::OtherDevices) {
            return self.move_synced_selection(offset, cx);
        }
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
            .children(self.render_tab_view(self.theme, cx))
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
            Mode::OtherDevices => self.render_other_devices(view, theme, cx),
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
            Mode::OpenTabs => Some(self.listed_open_tabs(cx).count()),
            Mode::OtherDevices => other_devices::count(cx),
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
            .children(count.map(|count| {
                div()
                    .text_size(px(12.))
                    .text_color(theme.muted_text)
                    .child(count.to_string())
            }))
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
            .on_click(
                cx.listener(move |this, _, window, cx| this.set_tab_view_mode(mode, window, cx)),
            )
            .into_any_element()
    }

    fn render_open_tabs(
        &self,
        view: &TabView,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let selected = self.selected_in_tab_view(cx);
        let rows: Vec<AnyElement> = self
            .tabs_in_view(cx)
            .into_iter()
            .map(|tab| self.render_tab_view_row(tab, selected == Some(tab.id), theme, cx))
            .collect();
        let empty_text = if self.listed_open_tabs(cx).next().is_none() {
            "No open tabs."
        } else {
            NO_MATCH
        };
        self.render_searched_list(view, rows, empty_text, theme)
    }

    fn render_searched_list(
        &self,
        view: &TabView,
        rows: Vec<AnyElement>,
        empty_text: &'static str,
        theme: Theme,
    ) -> Vec<AnyElement> {
        let has_no_match = rows.is_empty();
        vec![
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
                            .child(empty_text),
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
        let site = tab.site().to_owned();
        let group = tab.group.and_then(|group| self.group(group));

        let group = group.map(|group| {
            group_mark(
                ("tab-view-group", id).into(),
                format!("tab-view-group-{id}").into(),
                group.display_name(),
                group.color,
            )
        });
        let title = row_title(
            self.shown_tab_title(tab),
            self.active_tab == Some(id),
            group,
        );

        let end = if pinned {
            pin_mark(theme).into_any_element()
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
            .child(row_site(site.into(), theme))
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
