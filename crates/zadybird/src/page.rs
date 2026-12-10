//! The element that shows a tab's page where there is no remote layer: it paints copies of the page's frames, tells the
//! engine when the page's size changes, and sends it the mouse input over the page. Where there is a remote layer,
//! [`crate::page_view`] shows the page instead.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{
    Bounds, Corners, CursorStyle, DispatchPhase, FocusHandle, HitboxBehavior, IntoElement,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels,
    Point, RenderImage, ScrollDelta, ScrollEvent, Styled as _, TouchPhase, canvas, fill, px, size,
    white,
};
use ladybird_sys as sys;

use crate::{
    engine::{DeviceSize, Engine, TabId},
    resize_sync::ResizeSync,
};

/// How far a line of a mouse wheel scrolls, in CSS pixels, as Ladybird's other frontends scroll.
const PIXELS_PER_WHEEL_LINE: f32 = 40.;

/// What the page element keeps from one frame to the next.
#[derive(Default)]
pub struct PageState {
    /// The size the engine was last told of, for which tab.
    reported: Option<(TabId, DeviceSize, f32)>,
    /// The size the page was last painted at, which new tabs start out with.
    last_size: Option<(DeviceSize, f32)>,
    /// Where the page was last painted, in the window.
    origin: Option<Point<Pixels>>,
    pressed_buttons: u32,
    /// Whether the primary button went down with Control held, which makes it the secondary button until it goes up.
    control_click: bool,
    hovered: bool,
    /// Whether the page has heard a step of the pinch the fingers are making, which the next steps continue.
    pinching: bool,
}

impl PageState {
    pub fn last_size(&self) -> Option<(DeviceSize, f32)> {
        self.last_size
    }

    /// Where the page was last painted, in the window.
    pub fn origin(&self) -> Option<Point<Pixels>> {
        self.origin
    }

    /// Where a position of the page, in device pixels, is in the window.
    pub fn to_window(&self, x: f32, y: f32) -> Option<Point<Pixels>> {
        let origin = self.origin?;
        let (_, scale_factor) = self.last_size?;
        Some(origin + gpui::point(px(x / scale_factor), px(y / scale_factor)))
    }

    /// Has the next paint tell the engine the page's size, as when another tab is shown.
    pub fn forget_reported_size(&mut self) {
        self.reported = None;
        self.pressed_buttons = 0;
        self.control_click = false;
        self.hovered = false;
    }
}

pub struct PageFrame {
    pub image: Arc<RenderImage>,
    pub scale_factor: f32,
}

pub fn page(
    engine: Engine,
    tab: TabId,
    frame: Option<PageFrame>,
    cursor: CursorStyle,
    state: Rc<RefCell<PageState>>,
    focus_handle: FocusHandle,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let scale_factor = window.scale_factor();
            report_size(&engine, tab, bounds, scale_factor, &state, None);

            // The page paints its own background, but has nothing to show until its first frame.
            window.paint_quad(fill(bounds, white()));
            if let Some(frame) = frame {
                // A frame laid out for another size is shown at its own size until the page catches up.
                let image_size = frame.image.size(0);
                let image_bounds = Bounds::new(
                    bounds.origin,
                    size(
                        px(image_size.width.0 as f32 / frame.scale_factor),
                        px(image_size.height.0 as f32 / frame.scale_factor),
                    ),
                );
                if let Err(error) = window.paint_image(
                    bounds,
                    image_bounds,
                    Corners::default(),
                    frame.image,
                    0,
                    false,
                ) {
                    log::error!("Unable to paint the page: {error:#}");
                }
            }

            window.set_cursor_style(cursor, &hitbox);

            let to_device = move |position: Point<Pixels>| {
                let offset = position - bounds.origin;
                (
                    offset.x.as_f32() * scale_factor,
                    offset.y.as_f32() * scale_factor,
                )
            };

            window.on_mouse_event({
                let engine = engine.clone();
                let state = state.clone();
                let hitbox = hitbox.clone();
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                        return;
                    }
                    let Some(mut button) = button_bit(event.button) else {
                        return;
                    };
                    focus_handle.focus(window, cx);
                    let buttons = {
                        let mut state = state.borrow_mut();
                        // A click with Control held is a secondary click on macOS.
                        if button == sys::ZB_BUTTON_PRIMARY && event.modifiers.control {
                            button = sys::ZB_BUTTON_SECONDARY;
                            state.control_click = true;
                        }
                        state.pressed_buttons |= button;
                        state.pressed_buttons
                    };
                    let (x, y) = to_device(event.position);
                    engine.mouse_event(
                        tab,
                        &sys::ZbMouseEvent {
                            r#type: sys::ZB_MOUSE_DOWN,
                            x,
                            y,
                            button,
                            buttons,
                            modifiers: modifier_bits(&event.modifiers),
                            click_count: event.click_count as u32,
                            ..Default::default()
                        },
                    );
                }
            });

            window.on_mouse_event({
                let engine = engine.clone();
                let state = state.clone();
                move |event: &MouseUpEvent, phase, _, _| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let Some(mut button) = button_bit(event.button) else {
                        return;
                    };
                    // Only a button that went down over the page goes up there, wherever the pointer went meanwhile.
                    let buttons = {
                        let mut state = state.borrow_mut();
                        if button == sys::ZB_BUTTON_PRIMARY
                            && std::mem::take(&mut state.control_click)
                        {
                            button = sys::ZB_BUTTON_SECONDARY;
                        }
                        if state.pressed_buttons & button == 0 {
                            return;
                        }
                        state.pressed_buttons &= !button;
                        state.pressed_buttons
                    };
                    let (x, y) = to_device(event.position);
                    engine.mouse_event(
                        tab,
                        &sys::ZbMouseEvent {
                            r#type: sys::ZB_MOUSE_UP,
                            x,
                            y,
                            button,
                            buttons,
                            modifiers: modifier_bits(&event.modifiers),
                            click_count: event.click_count as u32,
                            ..Default::default()
                        },
                    );
                }
            });

            window.on_mouse_event({
                let engine = engine.clone();
                let state = state.clone();
                let hitbox = hitbox.clone();
                move |event: &MouseMoveEvent, phase, window, _| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let is_hovered = hitbox.is_hovered(window);
                    let (was_hovered, buttons) = {
                        let mut state = state.borrow_mut();
                        let was_hovered = std::mem::replace(&mut state.hovered, is_hovered);
                        (was_hovered, state.pressed_buttons)
                    };
                    let (x, y) = to_device(event.position);
                    let modifiers = modifier_bits(&event.modifiers);
                    // A drag that started on the page follows the pointer out of it.
                    if is_hovered || buttons != 0 {
                        engine.mouse_event(
                            tab,
                            &sys::ZbMouseEvent {
                                r#type: sys::ZB_MOUSE_MOVE,
                                x,
                                y,
                                buttons,
                                modifiers,
                                ..Default::default()
                            },
                        );
                    } else if was_hovered {
                        engine.mouse_event(
                            tab,
                            &sys::ZbMouseEvent {
                                r#type: sys::ZB_MOUSE_LEAVE,
                                x,
                                y,
                                modifiers,
                                ..Default::default()
                            },
                        );
                    }
                }
            });

            window.on_mouse_event({
                let engine = engine.clone();
                let state = state.clone();
                let hitbox = hitbox.clone();
                move |event: &PinchEvent, phase, window, _| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let mut state = state.borrow_mut();
                    match event.phase {
                        TouchPhase::Started => state.pinching = false,
                        TouchPhase::Ended | TouchPhase::Cancelled => {
                            state.pinching = false;
                            return;
                        }
                        TouchPhase::Moved => {}
                    }
                    if !hitbox.is_hovered(window) || event.delta == 0. || !event.delta.is_finite() {
                        return;
                    }
                    let continues_gesture = std::mem::replace(&mut state.pinching, true);
                    engine.pinch_event(
                        tab,
                        to_device(event.position),
                        f64::from(event.delta),
                        modifier_bits(&event.modifiers),
                        continues_gesture,
                    );
                }
            });

            window.on_mouse_event({
                let state = state.clone();
                move |event: &ScrollEvent, phase, window, _| {
                    if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    // GPUI's deltas move the content, the page's move the viewport, so they point the other way.
                    let (delta, is_precise) = match event.delta {
                        ScrollDelta::Pixels(delta) => {
                            ((-delta.x.as_f32(), -delta.y.as_f32()), true)
                        }
                        ScrollDelta::Lines(delta) => (
                            (
                                -delta.x * PIXELS_PER_WHEEL_LINE,
                                -delta.y * PIXELS_PER_WHEEL_LINE,
                            ),
                            false,
                        ),
                    };
                    let (x, y) = to_device(event.position);
                    engine.mouse_event(
                        tab,
                        &sys::ZbMouseEvent {
                            r#type: sys::ZB_MOUSE_WHEEL,
                            x,
                            y,
                            buttons: state.borrow().pressed_buttons,
                            modifiers: modifier_bits(&event.modifiers),
                            wheel_delta_x: delta.0 * scale_factor,
                            wheel_delta_y: delta.1 * scale_factor,
                            wheel_is_precise: is_precise,
                            ..Default::default()
                        },
                    );
                }
            });
        },
    )
    .size_full()
}

/// An element that paints nothing and takes no input, which tells the engine the size of the page, as the page's native
/// view does not.
pub fn page_size_tracker(
    engine: Engine,
    tab: TabId,
    state: Rc<RefCell<PageState>>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            report_size(&engine, tab, bounds, window.scale_factor(), &state, None)
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A [`page_size_tracker`] that resizes the page together with the window, where the page shows in a remote layer.
pub fn synchronized_page_size_tracker(
    engine: Engine,
    tab: TabId,
    state: Rc<RefCell<PageState>>,
    resize_sync: Rc<ResizeSync>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            report_size(
                &engine,
                tab,
                bounds,
                window.scale_factor(),
                &state,
                Some(&resize_sync),
            )
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn report_size(
    engine: &Engine,
    tab: TabId,
    bounds: Bounds<Pixels>,
    scale_factor: f32,
    state: &RefCell<PageState>,
    resize_sync: Option<&Rc<ResizeSync>>,
) {
    let device_size = DeviceSize {
        width: (bounds.size.width.as_f32() * scale_factor).round().max(1.) as u32,
        height: (bounds.size.height.as_f32() * scale_factor).round().max(1.) as u32,
    };
    let mut state = state.borrow_mut();
    state.last_size = Some((device_size, scale_factor));
    state.origin = Some(bounds.origin);
    let reported = Some((tab, device_size, scale_factor));
    if state.reported != reported {
        // The same tab at another size is a resize of the page area, unlike a tab that shows for the first time.
        let resized = state
            .reported
            .is_some_and(|(reported_tab, _, reported_scale)| {
                reported_tab == tab && reported_scale == scale_factor
            });
        if resized && let Some(resize_sync) = resize_sync {
            resize_sync.will_resize(device_size);
        }
        state.reported = reported;
        engine.resize_tab(tab, device_size, scale_factor);
    }
}

fn button_bit(button: MouseButton) -> Option<u32> {
    match button {
        MouseButton::Left => Some(sys::ZB_BUTTON_PRIMARY),
        MouseButton::Right => Some(sys::ZB_BUTTON_SECONDARY),
        MouseButton::Middle => Some(sys::ZB_BUTTON_MIDDLE),
        MouseButton::Navigate(gpui::NavigationDirection::Back) => Some(sys::ZB_BUTTON_BACKWARD),
        MouseButton::Navigate(gpui::NavigationDirection::Forward) => Some(sys::ZB_BUTTON_FORWARD),
    }
}

pub fn modifier_bits(modifiers: &Modifiers) -> u32 {
    let Modifiers {
        control,
        alt,
        shift,
        platform,
        function: _,
    } = *modifiers;
    let mut bits = 0;
    if control {
        bits |= sys::ZB_MOD_CTRL;
    }
    if alt {
        bits |= sys::ZB_MOD_ALT;
    }
    if shift {
        bits |= sys::ZB_MOD_SHIFT;
    }
    if platform {
        bits |= sys::ZB_MOD_SUPER;
    }
    bits
}
