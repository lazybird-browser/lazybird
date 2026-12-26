//! A tab dragged out of its window moves to the browser window it is dropped on, or else to a new window. The ghost of
//! the tab follows the pointer, inside the window and out.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, AppContext as _, Bounds, Context, Div, DragMoveEvent, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement as _, Pixels, Point,
    Render, Stateful, Styled as _, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, canvas, div, point, px,
};

use crate::browser::{
    Browser, Privacy, TabLayout, WindowContents, sidebar::DraggedTab, windows::MovedTab,
};
use crate::{
    engine::{TabId, WindowId},
    hub::Hub,
};

/// Where each tab showed in the last frame.
type TabBounds = Rc<RefCell<Vec<(TabId, Bounds<Pixels>)>>>;

#[derive(Default)]
pub(in crate::browser) struct TabDrag {
    /// The dragged tab, and where the pointer last was in the window.
    dragged: Option<(DraggedTab, Point<Pixels>)>,
    /// A tab dropped from another window goes beside the tab under the pointer.
    tab_bounds: TabBounds,
    ghost: Option<Rc<RefCell<Ghost>>>,
}

/// A window can draw nothing outside itself. So the tab's ghost is a window of its own, which the drag's own preview
/// would not be.
struct Ghost {
    /// The window opens a moment after it is asked for.
    window: Option<WindowHandle<TabGhost>>,
    /// On the screen.
    origin: Point<Pixels>,
    closed: bool,
}

/// The ghost's shadow shows in this margin.
const GHOST_MARGIN: f32 = 12.;

pub(in crate::browser) struct TabGhost(DraggedTab);

impl Render for TabGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p(px(GHOST_MARGIN)).child(self.0.look(0.5))
    }
}

fn ghost_bounds(dragged: &DraggedTab, origin: Point<Pixels>) -> Bounds<Pixels> {
    let margin = point(px(GHOST_MARGIN), px(GHOST_MARGIN));
    let size = dragged.size();
    Bounds::new(
        origin - margin,
        gpui::size(size.width + margin.x * 2., size.height + margin.y * 2.),
    )
}

impl Browser {
    pub(in crate::browser) fn follow_tab_drags(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.tab_drag.tab_bounds.borrow_mut().clear();
        root.capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.tab_drag.dragged = None;
            this.hide_tab_ghost(cx);
        }))
        .on_drag_move(
            cx.listener(|this, event: &DragMoveEvent<DraggedTab>, window, cx| {
                let position = event.event.position;
                let dragged = event.drag(cx).clone();
                this.tab_drag.dragged = Some((dragged.clone(), position));
                let origin = window.bounds().origin + position - dragged.grab.get();
                this.show_tab_ghost(dragged, origin, cx);
            }),
        )
        // A drop in the window ends the drag in the window's listeners. So the ghost goes before them.
        .capture_any_mouse_up(cx.listener(|this, _: &MouseUpEvent, _, cx| this.hide_tab_ghost(cx)))
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, event: &MouseUpEvent, window, cx| {
                this.release_tab_outside(event.position, window, cx)
            }),
        )
    }

    /// Returns whether a tab was being dragged. The caller ends GPUI's drag.
    pub(in crate::browser) fn forget_tab_drag(&mut self, cx: &mut Context<Self>) -> bool {
        self.hide_tab_ghost(cx);
        self.tab_drop_hint = None;
        self.tab_drag.dragged.take().is_some()
    }

    /// Fills the tab's element, to record where the tab shows.
    pub(in crate::browser) fn tab_bounds_recorder(&self, tab: TabId) -> impl IntoElement {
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
        self.hide_tab_ghost(cx);
        let Some((dragged, _)) = self.tab_drag.dragged.take() else {
            return;
        };
        let viewport = Bounds::new(Point::default(), window.viewport_size());
        if !cx.has_active_drag() || viewport.contains(&position) {
            return;
        }
        let origin = window.bounds().origin;
        let size = window.bounds().size;
        // The new window opens with its first tab where the ghost was.
        let first_tab = self
            .tab_drag
            .tab_bounds
            .borrow()
            .first()
            .map_or(point(px(8.), px(48.)), |(_, bounds)| bounds.origin);
        let at = origin + position;
        let drop = TabDrop {
            source: self.window_id,
            privacy: self.privacy,
            tab: dragged.tab,
            at,
            new_window: Bounds::new(at - dragged.grab.get() - first_tab, size),
        };
        cx.defer(move |cx| drop.carry_out(cx));
    }

    fn show_tab_ghost(
        &mut self,
        dragged: DraggedTab,
        origin: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !has_ghosts(cx) {
            return;
        }
        if let Some(ghost) = &self.tab_drag.ghost {
            let mut ghost = ghost.borrow_mut();
            ghost.origin = origin;
            if let Some(handle) = ghost.window {
                cx.defer(move |cx| move_ghost(handle, origin, cx));
            }
            return;
        }
        let ghost = Rc::new(RefCell::new(Ghost {
            window: None,
            origin,
            closed: false,
        }));
        self.tab_drag.ghost = Some(ghost.clone());
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(ghost_bounds(&dragged, origin))),
            titlebar: None,
            focus: false,
            // A pop-up floats above every window, and the window manager neither decorates nor moves it.
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            crate::floating_window::ignore_mouse(window);
            cx.new(|_| TabGhost(dragged))
        });
        cx.spawn(async move |_, cx| {
            let Ok(handle) = opening.await else {
                return;
            };
            let origin = {
                let mut ghost = ghost.borrow_mut();
                if !ghost.closed {
                    ghost.window = Some(handle);
                }
                (!ghost.closed).then_some(ghost.origin)
            };
            match origin {
                // The pointer moved while the window opened.
                Some(origin) => cx.update(|cx| move_ghost(handle, origin, cx)),
                None => {
                    handle
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
            }
        })
        .detach();
    }

    fn hide_tab_ghost(&mut self, cx: &mut Context<Self>) {
        let Some(ghost) = self.tab_drag.ghost.take() else {
            return;
        };
        let mut ghost = ghost.borrow_mut();
        ghost.closed = true;
        if let Some(handle) = ghost.window.take() {
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            });
        }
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

/// Wayland doesn't let a window say where it goes.
pub(in crate::browser) fn has_ghosts(cx: &App) -> bool {
    cx.compositor_name() != "Wayland"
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
                let bounds = on_screen(self.new_window, self.at, cx);
                Hub::open_window_at(
                    WindowContents::Tab(Box::new(moved)),
                    self.privacy,
                    bounds,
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

fn move_ghost(handle: WindowHandle<TabGhost>, origin: Point<Pixels>, cx: &mut App) {
    handle
        .update(cx, |ghost, window, _| {
            window.set_bounds(ghost_bounds(&ghost.0, origin), None)
        })
        .ok();
}

/// Moves the window into the part of the display under `at` that windows can use, so that none of it is off the screen.
fn on_screen(bounds: Bounds<Pixels>, at: Point<Pixels>, cx: &App) -> Bounds<Pixels> {
    let Some(display) = cx
        .displays()
        .into_iter()
        .find(|display| display.bounds().contains(&at))
    else {
        return bounds;
    };
    let usable = display.visible_bounds();
    let clamp = |origin: Pixels, length: Pixels, start: Pixels, end: Pixels| {
        origin.min(end - length).max(start)
    };
    Bounds::new(
        point(
            clamp(
                bounds.origin.x,
                bounds.size.width,
                usable.left(),
                usable.right(),
            ),
            clamp(
                bounds.origin.y,
                bounds.size.height,
                usable.top(),
                usable.bottom(),
            ),
        ),
        bounds.size,
    )
}
