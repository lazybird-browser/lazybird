//! On macOS, each pane is a native view that shows its own remote layer. So both pages go from the Compositor to the
//! screen without the shell. Elsewhere, each pane shows copies of its tab's frames. The main page host holds the left
//! tab, and a second page host holds the right tab. Either tab can be the active tab. The keyboard and the toolbar follow
//! the active tab. When the user chooses a tab outside the pair, the split hides, and it shows again with either of its
//! tabs.

use std::{cell::RefCell, num::NonZeroU32, rc::Rc};

use gpui::{
    AnyElement, Context, DragMoveEvent, Empty, FocusHandle, Subscription, Window, div, prelude::*,
    px, relative,
};

use crate::browser::{Browser, EngineState, ToggleSplitView, new_tab_page, sidebar::DraggedTab};
use crate::{
    engine::{PageCursor, Pane, TabId},
    page::{PageContents, PageSizing, PageState, page, synchronized_page_size_tracker},
    page_view::PageView,
    theme::Theme,
};

const MIN_RATIO: f32 = 0.2;
const DIVIDER_WIDTH: f32 = 6.;

pub(in crate::browser) struct Split {
    pub(in crate::browser) left: TabId,
    pub(in crate::browser) right: TabId,
    /// The fraction of the page area's width that the left pane takes.
    ratio: f32,
}

impl Split {
    pub(in crate::browser) fn contains(&self, tab: TabId) -> bool {
        self.left == tab || self.right == tab
    }
}

/// The shell makes this pane the first time a split opens. The pane stays after the split ends.
pub(in crate::browser) struct SplitPane {
    /// The pane has a native view where the main pane has one.
    pub(in crate::browser) view: Option<PageView>,
    layer: Option<NonZeroU32>,
    /// The native view's focus, where the pane has a native view.
    focus: FocusHandle,
    state: Rc<RefCell<PageState>>,
    _focus: Subscription,
}

pub struct DraggedDivider;

impl Render for DraggedDivider {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Browser {
    /// The tab shows in the split.
    pub(in crate::browser) fn is_split(&self, tab: TabId) -> bool {
        self.split.as_ref().is_some_and(|split| split.contains(tab))
    }

    /// The split of the tab, which shows or waits for one of its tabs to show.
    pub(in crate::browser) fn split_of(&self, tab: TabId) -> Option<&Split> {
        self.split
            .iter()
            .chain(&self.hidden_splits)
            .find(|split| split.contains(tab))
    }

    /// The other tab of a split that does not show stops showing too. The split keeps its tabs and its divider.
    pub(in crate::browser) fn hide_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(split) = self.split.take() else {
            return;
        };
        if let Some(engine) = self.engine.clone() {
            engine.set_split_tab(self.window_id, None);
            // `activate_tab` hides the active tab as it hides any tab that stops showing.
            for tab in [split.left, split.right] {
                if self.active_tab != Some(tab) {
                    engine.set_tab_active(tab, false);
                    let frame = self.tab_mut(tab).and_then(|tab| tab.frame.take());
                    if let Some((image, _)) = frame {
                        cx.drop_image(image, Some(window));
                    }
                }
            }
        }
        if let Some(view) = self.split_pane.as_ref().and_then(|pane| pane.view.as_ref()) {
            view.set_tab(None);
        }
        self.hidden_splits.push(split);
    }

    /// Returns false when the tab is in no hidden split.
    pub(in crate::browser) fn show_hidden_split(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self
            .hidden_splits
            .iter()
            .position(|split| split.contains(tab))
        else {
            return false;
        };
        let split = self.hidden_splits.remove(index);
        self.activate_tab(split.left, window, cx);
        if self.active_tab == Some(split.left) {
            self.open_split(split.right, window, cx);
            if let Some(shown) = &mut self.split {
                shown.ratio = split.ratio;
            }
            self.activate_tab(tab, window, cx);
        }
        true
    }

    /// A split's tabs sit side by side in the tab list, in one group. Moving one of them away ends the split. A pinned
    /// tab keeps its place among the pinned tabs, so its split never shares a row.
    pub(in crate::browser) fn end_splits_moved_apart(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs = &self.tabs;
        let apart = |split: &Split| {
            let Some(index) = tabs.iter().position(|tab| tab.id == split.left) else {
                return false;
            };
            let Some(right) = tabs.iter().find(|tab| tab.id == split.right) else {
                return false;
            };
            let left = &tabs[index];
            !left.pinned
                && !right.pinned
                && (tabs.get(index + 1).map(|next| next.id) != Some(right.id)
                    || left.group != right.group)
        };
        let hidden_count = self.hidden_splits.len();
        self.hidden_splits.retain(|split| !apart(split));
        let shown_apart = self.split.as_ref().is_some_and(apart);
        if shown_apart {
            self.close_split(window, cx);
        } else if self.hidden_splits.len() != hidden_count {
            cx.notify();
        }
    }

    /// `tab` takes the place of `replaced` in its split. `replaced` stays open beside the split.
    pub(in crate::browser) fn replace_in_split(
        &mut self,
        replaced: TabId,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(split) = self.split_of(replaced) else {
            return;
        };
        let (left, right, ratio) = (split.left, split.right, split.ratio);
        let partner = if replaced == left { right } else { left };
        if tab == left || tab == right || self.tab_index(tab).is_none() {
            return;
        }
        // A tab is in one split at most.
        self.end_split_of(tab, window, cx);
        self.drop_tab_beside(tab, partner, replaced == right, cx);
        let (new_left, new_right) = if replaced == left {
            (tab, right)
        } else {
            (left, tab)
        };
        if !self.is_split(replaced) {
            if let Some(split) = self
                .hidden_splits
                .iter_mut()
                .find(|split| split.contains(replaced))
            {
                split.left = new_left;
                split.right = new_right;
            }
            // The tab that shows brings its new split with it.
            if self.active_tab == Some(tab) {
                self.show_hidden_split(tab, window, cx);
            }
            cx.notify();
            return;
        }
        let shows = if self.active_tab == Some(partner) {
            partner
        } else {
            tab
        };
        self.close_split(window, cx);
        self.activate_tab(new_left, window, cx);
        if self.active_tab == Some(new_left) {
            self.open_split(new_right, window, cx);
            if let Some(split) = &mut self.split {
                split.ratio = ratio;
            }
            self.activate_tab(shows, window, cx);
        }
    }

    /// Both tabs are in one split.
    pub(in crate::browser) fn are_split_partners(&self, tab: TabId, other: TabId) -> bool {
        tab != other
            && self
                .split_of(tab)
                .is_some_and(|split| split.contains(other))
    }

    /// The tabs of the tab's split trade panes and places in the tab list. Each keeps the width of its pane.
    pub(in crate::browser) fn swap_split_sides(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(split) = self.split_of(tab) else {
            return;
        };
        let (left, right, ratio) = (split.left, split.right, split.ratio);
        if !self.is_split(tab) {
            if let Some(split) = self
                .hidden_splits
                .iter_mut()
                .find(|split| split.contains(tab))
            {
                split.left = right;
                split.right = left;
                split.ratio = 1. - ratio;
            }
            self.drop_tab_beside(left, right, true, cx);
            return;
        }
        let shows = self.active_tab;
        // The main page host holds the left tab, so the panes take their tabs again.
        self.close_split(window, cx);
        self.activate_tab(right, window, cx);
        if self.active_tab == Some(right) {
            self.open_split(left, window, cx);
            if let Some(split) = &mut self.split {
                split.ratio = 1. - ratio;
            }
            if let Some(shows) = shows {
                self.activate_tab(shows, window, cx);
            }
        }
    }

    /// The tab shows alone again, in a split or not.
    pub(in crate::browser) fn end_split_of(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_split(tab) {
            self.close_split(window, cx);
        } else {
            self.hidden_splits.retain(|split| !split.contains(tab));
            cx.notify();
        }
    }

    pub(in crate::browser) fn main_pane_tab(&self) -> Option<TabId> {
        match &self.split {
            Some(split) => Some(split.left),
            None => self.active_tab,
        }
    }

    /// A system menu takes the release of the button that opened it. So each pane's page gets the releases of the
    /// buttons that went down over it.
    pub(in crate::browser) fn release_buttons_taken_by_menu(&self, window: &Window) {
        let Some(engine) = &self.engine else {
            return;
        };
        let pointer = window.mouse_position();
        let right = self.split.as_ref().map(|split| split.right);
        let panes = [(
            self.page_view.as_ref(),
            &self.page_state,
            self.main_pane_tab(),
        )]
        .into_iter()
        .chain(
            self.split_pane
                .as_ref()
                .map(|pane| (pane.view.as_ref(), &pane.state, right)),
        )
        .chain(self.extension_sidebar_pane());
        for (view, state, tab) in panes {
            if let Some(view) = view {
                view.release_buttons_taken_by_menu();
            }
            if let Some(tab) = tab {
                state.borrow_mut().release_buttons(engine, tab, pointer);
            }
        }
    }

    /// Converts a position on the tab's page, in device pixels, to a position in the window. Either pane can show the
    /// tab.
    pub(in crate::browser) fn page_to_window(
        &self,
        tab: TabId,
        x: f32,
        y: f32,
    ) -> Option<gpui::Point<gpui::Pixels>> {
        // The engine lays out the extension popup's page at the scale of the window's pages. So use the main page's
        // scale factor.
        if self.extension_popup_tab() == Some(tab) {
            let origin = self.extension_popup_origin()?;
            let (_, scale_factor) = self.page_state.borrow().last_size()?;
            return Some(
                origin + gpui::point(gpui::px(x / scale_factor), gpui::px(y / scale_factor)),
            );
        }
        if self.shown_extension_sidebar_tab() == Some(tab) {
            return self.extension_sidebars.state.borrow().to_window(x, y);
        }
        match (&self.split, &self.split_pane) {
            (Some(split), Some(pane)) if split.right == tab => pane.state.borrow().to_window(x, y),
            _ => self.page_state.borrow().to_window(x, y),
        }
    }

    /// The native view that shows the tab's page through a remote layer, if one does.
    pub(in crate::browser) fn native_page_view_of(&self, tab: TabId) -> Option<&PageView> {
        match (&self.split, &self.split_pane) {
            (Some(split), Some(pane)) if split.right == tab => {
                pane.view.as_ref().filter(|_| pane.layer.is_some())
            }
            _ if self.main_pane_tab() == Some(tab) && self.shows_remote_layer() => {
                self.page_view.as_ref()
            }
            _ => None,
        }
    }

    pub(in crate::browser) fn native_page_views(&self) -> impl Iterator<Item = &PageView> {
        self.page_view
            .iter()
            .chain(self.split_pane.as_ref().and_then(|pane| pane.view.as_ref()))
    }

    pub(in crate::browser) fn active_pane_focus(&self) -> gpui::FocusHandle {
        match (&self.split, &self.split_pane, self.active_tab) {
            (Some(split), Some(pane), Some(active)) if split.right == active => pane.focus.clone(),
            _ => self.page_focus.clone(),
        }
    }

    pub(in crate::browser) fn open_split(
        &mut self,
        right: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(engine), Some(left)) = (self.engine.clone(), self.active_tab) else {
            return;
        };
        if left == right || !matches!(self.engine_state, EngineState::Running) {
            return;
        }
        self.close_split(window, cx);
        // A tab is in one split at most.
        self.hidden_splits
            .retain(|split| !split.contains(left) && !split.contains(right));
        if self.split_pane.is_none() {
            let view = match self
                .page_view
                .is_some()
                .then(|| PageView::new(engine.clone(), window, cx))
            {
                None => None,
                Some(Ok(view)) => Some(view),
                Some(Err(error)) => {
                    log::error!("Unable to make the split's page view: {error:#}");
                    return;
                }
            };
            let focus = match &view {
                Some(view) => view.focus_handle(cx),
                None => cx.focus_handle(),
            };
            let subscription = cx.on_focus(&focus, window, |this, window, cx| {
                if let Some(split) = &this.split {
                    let right = split.right;
                    this.activate_tab(right, window, cx);
                }
            });
            self.split_pane = Some(SplitPane {
                view,
                layer: None,
                focus,
                state: Rc::default(),
                _focus: subscription,
            });
        }
        // As in Firefox, the two tabs sit side by side in the tab list, in the group of the active tab. A pinned tab
        // keeps its place among the pinned tabs.
        if !self.tab_is_pinned(left) && !self.tab_is_pinned(right) {
            self.drop_tab_beside(right, left, true, cx);
        }
        self.load_tab(right, false, window);
        engine.set_split_tab(self.window_id, Some(right));
        if let Some(pane) = &self.split_pane {
            pane.state.borrow_mut().forget_reported_size();
            if let Some(view) = &pane.view {
                view.set_tab(Some(right));
                view.set_remote_layer(pane.layer);
                let cursor = self
                    .tabs
                    .iter()
                    .find(|tab| tab.id == right)
                    .map(|tab| tab.cursor.clone());
                view.set_cursor(&cursor.unwrap_or_default());
            }
        }
        self.split = Some(Split {
            left,
            right,
            ratio: 0.5,
        });
        cx.notify();
    }

    /// The active tab of the two stays and fills the whole page area.
    pub(in crate::browser) fn close_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(split) = self.split.take() else {
            return;
        };
        if let Some(engine) = &self.engine {
            engine.set_split_tab(self.window_id, None);
        }
        if let Some(view) = self.split_pane.as_ref().and_then(|pane| pane.view.as_ref()) {
            view.set_tab(None);
        }
        // If the right tab was the active tab, the main page host must show it now. So activate it again.
        if self.active_tab == Some(split.right) {
            if let Some(engine) = &self.engine {
                engine.set_tab_active(split.left, false);
            }
            self.active_tab = None;
            self.activate_tab(split.right, window, cx);
        } else {
            self.page_state.borrow_mut().forget_reported_size();
        }
        cx.notify();
    }

    pub(in crate::browser) fn toggle_split_view(
        &mut self,
        _: &ToggleSplitView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.split.is_some() {
            self.close_split(window, cx);
            return;
        }
        let Some(active) = self.active_tab else {
            return;
        };
        let other = self
            .previous_active_tabs
            .iter()
            .rev()
            .copied()
            .find(|tab| *tab != active && self.tab_index(*tab).is_some());
        match other {
            Some(other) => self.open_split(other, window, cx),
            None => {
                let Some(tab) = self.open_tab_with(
                    "",
                    crate::browser::OpenTab {
                        placement: crate::browser::TabPlacement::After(active),
                        background: true,
                        ..Default::default()
                    },
                    window,
                    cx,
                ) else {
                    return;
                };
                self.open_split(tab, window, cx);
            }
        }
    }

    pub(in crate::browser) fn split_layer_changed(&mut self, layer: Option<NonZeroU32>) {
        if let Some(pane) = &mut self.split_pane {
            pane.layer = layer;
            if let Some(view) = &pane.view {
                view.set_remote_layer(layer);
            }
        }
    }

    pub(in crate::browser) fn split_tab_cursor_changed(&self, tab: TabId, cursor: &PageCursor) {
        if let (Some(split), Some(pane)) = (&self.split, &self.split_pane)
            && split.right == tab
            && let Some(view) = &pane.view
        {
            view.set_cursor(cursor);
        }
    }

    fn resize_split(&mut self, event: &DragMoveEvent<DraggedDivider>, cx: &mut Context<Self>) {
        let Some(split) = &mut self.split else {
            return;
        };
        let bounds = event.bounds;
        let ratio = ((event.event.position.x - bounds.left()) / bounds.size.width)
            .clamp(MIN_RATIO, 1. - MIN_RATIO);
        if (ratio - split.ratio).abs() > f32::EPSILON {
            split.ratio = ratio;
            cx.notify();
        }
    }

    pub(in crate::browser) fn render_split(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let split = self.split.as_ref()?;
        let engine = self.engine.clone()?;
        let left = self.tabs.iter().find(|tab| tab.id == split.left)?;
        let right = self.tabs.iter().find(|tab| tab.id == split.right)?;
        let pane = self.split_pane.as_ref()?;

        // A pane without a native view that shows a layer shows copies of the frames.
        let render_pane = |tab: &crate::browser::Tab,
                           pane: Pane,
                           view: Option<&PageView>,
                           state: Rc<RefCell<PageState>>,
                           focus: FocusHandle,
                           cx: &mut Context<Self>|
         -> AnyElement {
            let is_active = self.active_tab == Some(tab.id);
            let content: AnyElement = if new_tab_page::is_new_tab_page(&tab.url) {
                self.new_tab_page_drop_target(tab.id, cx)
                    .child(self.render_new_tab_page(theme, cx))
                    .into_any_element()
            } else {
                let page: AnyElement = match view {
                    Some(view) => {
                        view.set_background(self.page_background(tab.id), cx);
                        div()
                            .size_full()
                            .relative()
                            .child(view.native_view())
                            .child(synchronized_page_size_tracker(
                                engine.clone(),
                                tab.id,
                                state,
                                self.resize_sync.clone(),
                                pane,
                            ))
                            .into_any_element()
                    }
                    None => div()
                        .size_full()
                        .track_focus(&focus)
                        .child(page(
                            engine.clone(),
                            tab.id,
                            PageContents {
                                frame: tab.page_frame(),
                                background: self.page_background(tab.id),
                            },
                            tab.cursor.style(),
                            state,
                            focus,
                            PageSizing::FillsElement,
                        ))
                        .into_any_element(),
                };
                self.file_drop_target(tab.id, cx)
                    .child(page)
                    .children(self.render_crash_screen(tab, theme, cx))
                    .into_any_element()
            };
            div()
                .relative()
                .h_full()
                .min_w_0()
                .child(content)
                .children(self.render_screenshot(tab.id, theme, cx))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(2.))
                        .when(is_active, |this| this.bg(theme.accent)),
                )
                .into_any_element()
        };

        let main_view = self
            .page_view
            .as_ref()
            .filter(|_| self.shows_remote_layer());
        let left_pane = render_pane(
            left,
            Pane::Main,
            main_view,
            self.page_state.clone(),
            self.page_focus.clone(),
            cx,
        );
        let right_view = pane.view.as_ref().filter(|_| pane.layer.is_some());
        let right_pane = render_pane(
            right,
            Pane::Split,
            right_view,
            pane.state.clone(),
            pane.focus.clone(),
            cx,
        );

        Some(
            div()
                .id("split")
                .debug_selector(|| "split".into())
                .size_full()
                .flex()
                .on_drag_move(
                    cx.listener(|this, event: &DragMoveEvent<DraggedDivider>, _, cx| {
                        this.resize_split(event, cx)
                    }),
                )
                .child(
                    div()
                        .h_full()
                        .w(relative(split.ratio))
                        .flex_none()
                        .child(left_pane),
                )
                .child(
                    div()
                        .id("split-divider")
                        .h_full()
                        .w(px(DIVIDER_WIDTH))
                        .flex_none()
                        .bg(theme.border)
                        .cursor_col_resize()
                        .hover(|this| this.bg(theme.accent.opacity(0.5)))
                        .on_drag(DraggedDivider, |_, _, _, cx| cx.new(|_| DraggedDivider))
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                            if event.click_count() == 2
                                && let Some(split) = &mut this.split
                            {
                                split.ratio = 0.5;
                                cx.notify();
                            }
                        })),
                )
                .child(div().h_full().flex_1().min_w_0().child(right_pane))
                .into_any_element(),
        )
    }

    /// While a tab is dragged, this zone covers the page to take the drop. GPUI does not see the pointer over the page's
    /// native view, so the zone must cover the view.
    pub(in crate::browser) fn render_split_drop_zone(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !cx.has_active_drag() || self.active_tab.is_none() {
            return None;
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .child(div().flex_1().h_full().occlude())
                .child(
                    div()
                        .id("split-drop-zone")
                        .flex_1()
                        .h_full()
                        .occlude()
                        .drag_over::<DraggedTab>(move |style, _, _, _| {
                            style
                                .bg(theme.accent.opacity(0.18))
                                .border_2()
                                .border_color(theme.accent)
                        })
                        .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                            this.open_split(dragged.tab, window, cx)
                        })),
                )
                .into_any_element(),
        )
    }
}
