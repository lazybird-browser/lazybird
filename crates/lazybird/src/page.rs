//! This element shows the page only when there is no remote layer. When there is a remote layer, [`crate::page_view`]
//! shows the page.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{
    Bounds, Corners, CursorStyle, DispatchPhase, FocusHandle, HitboxBehavior, Hsla, IntoElement,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels,
    Point, RenderImage, ScrollDelta, ScrollEvent, Styled as _, TouchPhase, canvas, fill, px, size,
};
use ladybird_sys as sys;

use crate::{
    engine::{DeviceSize, Engine, Pane, TabId},
    frame_times,
    resize_sync::ResizeSync,
};

/// In CSS pixels. Ladybird's other frontends use the same value.
const PIXELS_PER_WHEEL_LINE: f32 = 40.;

#[derive(Default)]
pub struct PageState {
    /// The tab, the size and the scale factor that the engine got last.
    reported: Option<(TabId, DeviceSize, f32)>,
    /// The size and the scale factor of the last paint. New tabs start at this size.
    last_size: Option<(DeviceSize, f32)>,
    origin: Option<Point<Pixels>>,
    pressed_buttons: u32,
    /// The primary button went down with Control held. Until the button goes up, the page gets it as the secondary
    /// button.
    control_click: bool,
    hovered: bool,
    /// The page got a step of the current pinch. So the next steps continue the same gesture.
    pinching: bool,
}

impl PageState {
    pub fn last_size(&self) -> Option<(DeviceSize, f32)> {
        self.last_size
    }

    /// The origin of the last paint, in window coordinates.
    pub fn origin(&self) -> Option<Point<Pixels>> {
        self.origin
    }

    /// Converts a position in the page, in device pixels, to window coordinates.
    pub fn to_window(&self, x: f32, y: f32) -> Option<Point<Pixels>> {
        let origin = self.origin?;
        let (_, scale_factor) = self.last_size?;
        Some(origin + gpui::point(px(x / scale_factor), px(y / scale_factor)))
    }

    /// A system menu takes the release of the button that opened it. So the page gets the releases of the buttons that
    /// went down over it, at `position` in window coordinates.
    pub fn release_buttons(&mut self, engine: &Engine, tab: TabId, position: Point<Pixels>) {
        let pressed = std::mem::take(&mut self.pressed_buttons);
        self.control_click = false;
        let (Some(origin), Some((_, scale_factor)), true) =
            (self.origin, self.last_size, pressed != 0)
        else {
            return;
        };
        let offset = position - origin;
        let mut buttons = pressed;
        for button in [
            sys::LB_BUTTON_PRIMARY,
            sys::LB_BUTTON_SECONDARY,
            sys::LB_BUTTON_MIDDLE,
            sys::LB_BUTTON_BACKWARD,
            sys::LB_BUTTON_FORWARD,
        ] {
            if buttons & button == 0 {
                continue;
            }
            buttons &= !button;
            engine.mouse_event(
                tab,
                &sys::LbMouseEvent {
                    r#type: sys::LB_MOUSE_UP,
                    x: offset.x.as_f32() * scale_factor,
                    y: offset.y.as_f32() * scale_factor,
                    button,
                    buttons,
                    click_count: 1,
                    ..Default::default()
                },
            );
        }
    }

    /// The window takes the press over, as to move itself, so the page sees the press cancelled.
    pub fn cancel_press(&mut self, engine: &Engine, tab: TabId) {
        self.control_click = false;
        if std::mem::take(&mut self.pressed_buttons) == 0 {
            return;
        }
        engine.mouse_event(
            tab,
            &sys::LbMouseEvent {
                r#type: sys::LB_MOUSE_CANCEL,
                ..Default::default()
            },
        );
    }

    /// The next paint then tells the engine the page's size. Call this when the page area shows another tab.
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

/// What the page area shows of the page.
pub struct PageContents {
    pub frame: Option<PageFrame>,
    /// Where the frame does not cover the area: before the page's first frame, and while the page lays out for the size
    /// that the area grew to.
    pub background: Hsla,
}

/// Who decides the size of the page.
#[derive(Clone, Copy, PartialEq)]
pub enum PageSizing {
    /// The page fills the element, and the element tells the engine its size.
    FillsElement,
    /// The engine sizes the page itself, as it does for the popup of an extension.
    SetByEngine,
}

pub fn page(
    engine: Engine,
    tab: TabId,
    contents: PageContents,
    cursor: CursorStyle,
    state: Rc<RefCell<PageState>>,
    focus_handle: FocusHandle,
    sizing: PageSizing,
) -> impl IntoElement {
    let PageContents { frame, background } = contents;
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let scale_factor = window.scale_factor();
            match sizing {
                PageSizing::FillsElement => {
                    report_size(&engine, tab, bounds, scale_factor, &state, None)
                }
                PageSizing::SetByEngine => {
                    let mut state = state.borrow_mut();
                    state.origin = Some(bounds.origin);
                }
            }

            // The page paints its own background, but has no frame at first, or none of the size that it grew to yet.
            window.paint_quad(fill(bounds, background));
            if let Some(frame) = frame {
                // A frame can have a size that is not the page area's size, until the page lays out again. Paint the
                // frame at its own size.
                let image_size = frame.image.size(0);
                let image_bounds = Bounds::new(
                    bounds.origin,
                    size(
                        px(image_size.width.0 as f32 / frame.scale_factor),
                        px(image_size.height.0 as f32 / frame.scale_factor),
                    ),
                );
                let paint_started = frame_times::now();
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
                frame_times::painted(tab, paint_started, cx);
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
                        if button == sys::LB_BUTTON_PRIMARY
                            && event.modifiers.control
                            && cx.platform_info().is_mac()
                        {
                            button = sys::LB_BUTTON_SECONDARY;
                            state.control_click = true;
                        }
                        state.pressed_buttons |= button;
                        state.pressed_buttons
                    };
                    let (x, y) = to_device(event.position);
                    engine.mouse_event(
                        tab,
                        &sys::LbMouseEvent {
                            r#type: sys::LB_MOUSE_DOWN,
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
                    // The page gets a button up only for a button that went down over the page. The pointer can be
                    // anywhere when the button goes up.
                    let buttons = {
                        let mut state = state.borrow_mut();
                        if button == sys::LB_BUTTON_PRIMARY
                            && std::mem::take(&mut state.control_click)
                        {
                            button = sys::LB_BUTTON_SECONDARY;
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
                        &sys::LbMouseEvent {
                            r#type: sys::LB_MOUSE_UP,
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
                    // A drag that started on the page continues to send moves when the pointer leaves the page.
                    if is_hovered || buttons != 0 {
                        engine.mouse_event(
                            tab,
                            &sys::LbMouseEvent {
                                r#type: sys::LB_MOUSE_MOVE,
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
                            &sys::LbMouseEvent {
                                r#type: sys::LB_MOUSE_LEAVE,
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
                    // A GPUI delta moves the content. A page delta moves the viewport. So their signs are opposite.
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
                        ScrollDelta::Pages(delta) => (
                            (
                                -delta.x * bounds.size.width.as_f32(),
                                -delta.y * bounds.size.height.as_f32(),
                            ),
                            false,
                        ),
                    };
                    let (x, y) = to_device(event.position);
                    engine.mouse_event(
                        tab,
                        &sys::LbMouseEvent {
                            r#type: sys::LB_MOUSE_WHEEL,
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

/// The page's native view does not tell the engine the page's size. So this element does it, and resizes the page
/// together with the window. Use this only where the page shows in a remote layer.
pub fn synchronized_page_size_tracker(
    engine: Engine,
    tab: TabId,
    state: Rc<RefCell<PageState>>,
    resize_sync: Rc<ResizeSync>,
    pane: Pane,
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
                Some((&resize_sync, pane)),
            )
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Tells the engine the size of a page that shows in a remote layer, without synchronizing the window's resizes with the
/// page.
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

fn report_size(
    engine: &Engine,
    tab: TabId,
    bounds: Bounds<Pixels>,
    scale_factor: f32,
    state: &RefCell<PageState>,
    resize_sync: Option<(&Rc<ResizeSync>, Pane)>,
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
        // A new size for the same tab is a resize of the page area. A tab that shows for the first time is not.
        let resized = state
            .reported
            .is_some_and(|(reported_tab, _, reported_scale)| {
                reported_tab == tab && reported_scale == scale_factor
            });
        if resized && let Some((resize_sync, pane)) = resize_sync {
            resize_sync.will_resize(pane, device_size);
        }
        state.reported = reported;
        engine.resize_tab(tab, device_size, scale_factor);
    }
}

fn button_bit(button: MouseButton) -> Option<u32> {
    match button {
        MouseButton::Left => Some(sys::LB_BUTTON_PRIMARY),
        MouseButton::Right => Some(sys::LB_BUTTON_SECONDARY),
        MouseButton::Middle => Some(sys::LB_BUTTON_MIDDLE),
        MouseButton::Navigate(gpui::NavigationDirection::Back) => Some(sys::LB_BUTTON_BACKWARD),
        MouseButton::Navigate(gpui::NavigationDirection::Forward) => Some(sys::LB_BUTTON_FORWARD),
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
        bits |= sys::LB_MOD_CTRL;
    }
    if alt {
        bits |= sys::LB_MOD_ALT;
    }
    if shift {
        bits |= sys::LB_MOD_SHIFT;
    }
    if platform {
        bits |= sys::LB_MOD_SUPER;
    }
    bits
}
