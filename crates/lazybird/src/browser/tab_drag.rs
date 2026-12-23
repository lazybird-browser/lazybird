//! A tab dragged out of its window moves to the browser window it is dropped on, or else to a new window.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, Bounds, Context, Div, DragMoveEvent, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, Stateful, Styled as _, Window, WindowHandle,
    canvas, point, px,
};

use super::{Browser, Privacy, TabLayout, WindowContents, sidebar::DraggedTab, windows::MovedTab};
use crate::{
    engine::{TabId, WindowId},
    hub::Hub,
};

/// Where each tab showed in the last frame.
type TabBounds = Rc<RefCell<Vec<(TabId, Bounds<Pixels>)>>>;

#[derive(Default)]
pub(super) struct TabDrag {
    /// The dragged tab, and where the pointer last was in the window.
    dragged: Option<(TabId, Point<Pixels>)>,
    /// A tab dropped from another window goes beside the tab under the pointer.
    tab_bounds: TabBounds,
}

impl Browser {
    pub(super) fn follow_tab_drags(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.tab_drag.tab_bounds.borrow_mut().clear();
        root.capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, _| {
            this.tab_drag.dragged = None;
        }))
        .on_drag_move(
            cx.listener(|this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                this.tab_drag.dragged = Some((event.drag(cx).tab, event.event.position));
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, event: &MouseUpEvent, window, cx| {
                this.release_tab_outside(event.position, window, cx)
            }),
        )
    }

    /// Fills the tab's element, to record where the tab shows.
    pub(super) fn tab_bounds_recorder(&self, tab: TabId) -> impl IntoElement {
        let tab_bounds = self.tab_drag.tab_bounds.clone();
        canvas(
            move |bounds, window, _| {
                // A tab scrolled out of the list doesn't show, so a drop there doesn't go beside it.
                let shown = bounds.intersect(&window.content_mask().bounds);
                if !shown.is_empty() {
                    tab_bounds.borrow_mut().push((tab, shown));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    fn release_tab_outside(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((tab, _)) = self.tab_drag.dragged.take() else {
            return;
        };
        let viewport = Bounds::new(Point::default(), window.viewport_size());
        if !cx.has_active_drag() || viewport.contains(&position) {
            return;
        }
        let origin = window.bounds().origin;
        let size = window.bounds().size;
        // The new window opens with its first tab under the pointer.
        let first_tab = self
            .tab_drag
            .tab_bounds
            .borrow()
            .first()
            .map_or(point(px(100.), px(60.)), |(_, bounds)| bounds.center());
        let drop = TabDrop {
            source: self.window_id,
            privacy: self.privacy,
            tab,
            at: origin + position,
            new_window: Bounds::new(origin + position - first_tab, size),
        };
        cx.defer(move |cx| drop.carry_out(cx));
    }

    /// Puts the tab beside the tab under `at`, a point in this window, or else after the other tabs.
    fn adopt_dropped_tab(
        &mut self,
        moved: MovedTab,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = moved.id();
        let beside = self
            .tab_drag
            .tab_bounds
            .borrow()
            .iter()
            .find(|(_, bounds)| bounds.contains(&at))
            .copied();
        self.adopt_moved_tab(moved, window, cx);
        if let Some((target, bounds)) = beside {
            let across = self.tab_layout() == TabLayout::Horizontal || self.tab_is_pinned(target);
            let after = if across {
                at.x > bounds.center().x
            } else {
                at.y > bounds.center().y
            };
            self.drop_tab_beside(id, target, after, cx);
        }
    }
}

struct TabDrop {
    source: WindowId,
    privacy: Privacy,
    tab: TabId,
    /// On the screen.
    at: Point<Pixels>,
    new_window: Bounds<Pixels>,
}

impl TabDrop {
    fn carry_out(self, cx: &mut App) {
        let Some(source) = Hub::global(cx).window(self.source) else {
            return;
        };
        match self.target_window(cx) {
            Some(target) => {
                let Some(moved) = source
                    .update(cx, |browser, window, cx| {
                        browser.detach_tab(self.tab, window, cx)
                    })
                    .ok()
                    .flatten()
                else {
                    return;
                };
                target
                    .update(cx, |browser, window, cx| {
                        window.activate_window();
                        let at = self.at - window.bounds().origin;
                        browser.adopt_dropped_tab(moved, at, window, cx);
                    })
                    .ok();
            }
            None => {
                let Some(moved) = source
                    .update(cx, |browser, window, cx| {
                        // Moving the only tab would leave this window empty.
                        if browser.tabs.len() < 2 {
                            return None;
                        }
                        browser.detach_tab(self.tab, window, cx)
                    })
                    .ok()
                    .flatten()
                else {
                    return;
                };
                Hub::open_window_at(
                    WindowContents::Tab(Box::new(moved)),
                    self.privacy,
                    self.new_window,
                    cx,
                );
            }
        }
    }

    /// The frontmost other browser window under the point, with the same privacy. A tab cannot leave its session.
    fn target_window(&self, cx: &mut App) -> Option<WindowHandle<Browser>> {
        let browsers = Hub::global(cx).handles();
        let front_to_back = match cx.window_stack() {
            Some(stack) => stack
                .iter()
                .filter_map(|handle| {
                    browsers
                        .iter()
                        .find(|browser| browser.window_id() == handle.window_id())
                        .copied()
                })
                .collect(),
            // Wayland doesn't tell where the windows are.
            None if cx.compositor_name() == "Wayland" => return None,
            // The other platforms without the order are those of tests. A later window opens in front.
            None => browsers.into_iter().rev().collect::<Vec<_>>(),
        };
        front_to_back.into_iter().find(|handle| {
            handle
                .update(cx, |browser, window, _| {
                    browser.window_id != self.source
                        && browser.privacy == self.privacy
                        && window.bounds().contains(&self.at)
                })
                .unwrap_or(false)
        })
    }
}
