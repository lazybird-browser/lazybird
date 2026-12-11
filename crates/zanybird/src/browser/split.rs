//! Split view: two tabs side by side in the page area, each in a native view of its own that shows its own remote
//! layer, so both pages go from the Compositor to the screen without passing through the shell. The tab on the left
//! is in the main page host, the one on the right in a second one. Either can be the active tab, which the keyboard and
//! the toolbar follow; choosing a tab outside the pair ends the split.
//!
//! A tab dropped on the right half of the page opens beside the active one.

use std::{cell::RefCell, num::NonZeroU32, rc::Rc};

use gpui::{
    AnyElement, Context, DragMoveEvent, Empty, Subscription, Window, div, prelude::*, px, relative,
};

use super::{Browser, EngineState, ToggleSplitView, new_tab_page, sidebar::DraggedTab};
use crate::{
    engine::TabId,
    page::{PageState, page_size_tracker},
    page_view::PageView,
    theme::Theme,
};

const MIN_RATIO: f32 = 0.2;
const DIVIDER_WIDTH: f32 = 6.;

pub(super) struct Split {
    pub(super) left: TabId,
    pub(super) right: TabId,
    /// How much of the page area the left pane takes.
    ratio: f32,
}

impl Split {
    pub(super) fn contains(&self, tab: TabId) -> bool {
        self.left == tab || self.right == tab
    }
}

/// The second pane's native view, made the first time a split opens.
pub(super) struct SplitPane {
    pub(super) view: PageView,
    layer: Option<NonZeroU32>,
    state: Rc<RefCell<PageState>>,
    _focus: Subscription,
}

/// The divider between the panes, being dragged.
pub struct DraggedDivider;

impl Render for DraggedDivider {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Browser {
    pub(super) fn is_split(&self, tab: TabId) -> bool {
        self.split.as_ref().is_some_and(|split| split.contains(tab))
    }

    /// The tab that the main page view shows: the left one of a split, or the active one.
    pub(super) fn main_pane_tab(&self) -> Option<TabId> {
        match &self.split {
            Some(split) => Some(split.left),
            None => self.active_tab,
        }
    }

    /// Where a position on the tab's page, in device pixels, is in the window, whichever pane shows it.
    pub(super) fn page_to_window(
        &self,
        tab: TabId,
        x: f32,
        y: f32,
    ) -> Option<gpui::Point<gpui::Pixels>> {
        // The extension popup's page is laid out at the scale of the window's pages.
        if self.extension_popup_tab() == Some(tab) {
            let origin = self.extension_popup_origin()?;
            let (_, scale_factor) = self.page_state.borrow().last_size()?;
            return Some(
                origin + gpui::point(gpui::px(x / scale_factor), gpui::px(y / scale_factor)),
            );
        }
        match (&self.split, &self.split_pane) {
            (Some(split), Some(pane)) if split.right == tab => pane.state.borrow().to_window(x, y),
            _ => self.page_state.borrow().to_window(x, y),
        }
    }

    /// The focus handle of the pane that shows the active tab.
    pub(super) fn active_pane_focus(&self, cx: &gpui::App) -> gpui::FocusHandle {
        match (&self.split, &self.split_pane, self.active_tab) {
            (Some(split), Some(pane), Some(active)) if split.right == active => {
                pane.view.focus_handle(cx)
            }
            _ => self.page_focus.clone(),
        }
    }

    /// Shows the tab beside the active one.
    pub(super) fn open_split(&mut self, right: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(engine), Some(left)) = (self.engine.clone(), self.active_tab) else {
            return;
        };
        if left == right || !matches!(self.engine_state, EngineState::Running) {
            return;
        }
        self.close_split(window, cx);
        if self.split_pane.is_none() {
            let view = match PageView::new(engine.clone(), window, cx) {
                Ok(view) => view,
                Err(error) => {
                    log::error!("Unable to make the split's page view: {error:#}");
                    return;
                }
            };
            // Clicking into the pane makes its tab the active one.
            let focus = cx.on_focus(&view.focus_handle(cx), window, |this, window, cx| {
                if let Some(split) = &this.split {
                    let right = split.right;
                    this.activate_tab(right, window, cx);
                }
            });
            self.split_pane = Some(SplitPane {
                view,
                layer: None,
                state: Rc::default(),
                _focus: focus,
            });
        }
        // The tab leaves the list's order where it is, and its group.
        self.load_tab(right, false, window);
        engine.set_split_tab(self.window_id, Some(right));
        if let Some(pane) = &self.split_pane {
            pane.view.set_tab(Some(right));
            pane.view.set_remote_layer(pane.layer);
            pane.state.borrow_mut().forget_reported_size();
            let cursor = self
                .tabs
                .iter()
                .find(|tab| tab.id == right)
                .map(|tab| tab.cursor);
            pane.view.set_cursor(cursor.unwrap_or_default());
        }
        self.split = Some(Split {
            left,
            right,
            ratio: 0.5,
        });
        cx.notify();
    }

    /// Ends the split. The active tab of the two stays shown, in the whole page area.
    pub(super) fn close_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(split) = self.split.take() else {
            return;
        };
        if let Some(engine) = &self.engine {
            engine.set_split_tab(self.window_id, None);
        }
        if let Some(pane) = &self.split_pane {
            pane.view.set_tab(None);
        }
        // The right tab goes back to the main page host, which shows it if it was the active one.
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

    /// Splits the active tab with the tab that was active before it, or a new tab; or ends the split.
    pub(super) fn toggle_split_view(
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
                    super::OpenTab {
                        after: Some(active),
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

    pub(super) fn split_layer_changed(&mut self, layer: Option<NonZeroU32>) {
        if let Some(pane) = &mut self.split_pane {
            pane.layer = layer;
            pane.view.set_remote_layer(layer);
        }
    }

    pub(super) fn split_tab_cursor_changed(&self, tab: TabId, cursor: gpui::CursorStyle) {
        if let (Some(split), Some(pane)) = (&self.split, &self.split_pane)
            && split.right == tab
        {
            pane.view.set_cursor(cursor);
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

    /// The page area of a split: the two panes, and the divider between them.
    pub(super) fn render_split(&self, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let split = self.split.as_ref()?;
        let engine = self.engine.clone()?;
        let left = self.tabs.iter().find(|tab| tab.id == split.left)?;
        let right = self.tabs.iter().find(|tab| tab.id == split.right)?;
        let pane = self.split_pane.as_ref()?;

        let render_pane = |tab: &super::Tab,
                           view: Option<&PageView>,
                           state: Rc<RefCell<PageState>>,
                           cx: &mut Context<Self>|
         -> AnyElement {
            let is_active = self.active_tab == Some(tab.id);
            let content: AnyElement = if new_tab_page::is_new_tab_page(&tab.url) {
                self.render_new_tab_page(theme, cx)
            } else {
                match view {
                    Some(view) => div()
                        .size_full()
                        .relative()
                        .child(view.native_view())
                        .child(page_size_tracker(engine.clone(), tab.id, state))
                        .into_any_element(),
                    None => super::message("The page has no layer to show it in.", theme),
                }
            };
            div()
                .relative()
                .h_full()
                .min_w_0()
                .child(content)
                .children(self.render_screenshot(tab.id, theme, cx))
                // The active pane is marked along its top.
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
        let left_pane = render_pane(left, main_view, self.page_state.clone(), cx);
        let right_pane = render_pane(right, Some(&pane.view), pane.state.clone(), cx);

        Some(
            div()
                .id("split")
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

    /// While a tab is dragged, the right half of the page takes it, to show it beside the active tab. GPUI does not see
    /// the pointer over the page's native view, so the zone covers it while the drag lasts.
    pub(super) fn render_split_drop_zone(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !cx.has_active_drag() || self.active_tab.is_none() || !self.shows_remote_layer() {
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
