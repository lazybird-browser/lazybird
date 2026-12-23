//! On macOS, the page area is a native view. Its layer hosts a CoreAnimation context. Ladybird's Compositor commits the
//! active tab's frames into that context. So the frames go to the screen without passing through this process.
//!
//! The view sends the mouse input over the page to the engine itself. The view does not send key presses. GPUI
//! dispatches them from the view's element, and the page area sends them to the engine. So key bindings work as they do
//! in the rest of the window. GPUI never gets key releases. So the view sends key releases to the engine.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{CStr, c_char},
    num::NonZeroU32,
    ptr::{self, NonNull},
    rc::Rc,
    sync::OnceLock,
};

use anyhow::Result;
use gpui::{
    App, CursorStyle, FocusHandle, Focusable as _, Hsla, NativeView, Pixels, Point, Window, point,
    px,
};
use ladybird_sys as sys;
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel},
    sel,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_quartz_core::{CAAutoresizingMask, CALayer, CATransaction};

use crate::engine::{CursorImage, Engine, KeyEventKind, PageCursor, TabId};

pub const AVAILABLE: bool = true;

/// In CSS pixels. Ladybird's other frontends use the same value.
const PIXELS_PER_WHEEL_LINE: f64 = 40.;

// NSTrackingAreaOptions
const TRACKING_MOUSE_ENTERED_AND_EXITED: usize = 0x01;
const TRACKING_MOUSE_MOVED: usize = 0x02;
const TRACKING_ACTIVE_IN_ACTIVE_APP: usize = 0x40;
const TRACKING_ACTIVE_ALWAYS: usize = 0x80;
const TRACKING_IN_VISIBLE_RECT: usize = 0x200;

// NSEventPhase
const PHASE_BEGAN: usize = 1 << 0;
const PHASE_STATIONARY: usize = 1 << 1;
const PHASE_CHANGED: usize = 1 << 2;
const PHASE_ENDED: usize = 1 << 3;
const PHASE_CANCELLED: usize = 1 << 4;
const PHASE_MAY_BEGIN: usize = 1 << 5;

// NSEventSwipeTrackingOptions
const SWIPE_TRACKING_LOCK_DIRECTION: usize = 1 << 0;
const SWIPE_TRACKING_CLAMP_GESTURE_AMOUNT: usize = 1 << 1;

/// In points. A press that the page does not claim moves a picture-in-picture window once the pointer moves this far.
const WINDOW_DRAG_DISTANCE: f64 = 4.;

// NSEventMask
const MASK_MOUSE_MOVED: u64 = 1 << 5;
const MASK_LEFT_MOUSE_DRAGGED: u64 = 1 << 6;
const MASK_RIGHT_MOUSE_DRAGGED: u64 = 1 << 7;
const MASK_OTHER_MOUSE_DRAGGED: u64 = 1 << 27;

/// In AppKit's units of a swipe's gesture amount. The swipe navigates when the fingers lift after they moved this far.
const GESTURE_AMOUNT_TO_NAVIGATE: f64 = 0.3;

// NSEventModifierFlags
const MODIFIER_SHIFT: usize = 1 << 17;
const MODIFIER_CONTROL: usize = 1 << 18;
const MODIFIER_OPTION: usize = 1 << 19;
const MODIFIER_COMMAND: usize = 1 << 20;

type PointerListener = Box<dyn Fn(Option<Point<Pixels>>)>;

struct State {
    engine: Engine,
    tab: Cell<Option<TabId>>,
    /// The NSCursor of the page's cursor.
    cursor: RefCell<Retained<AnyObject>>,
    pressed_buttons: Cell<u32>,
    /// The primary button went down with Control held. Until the button goes up, the page gets it as the secondary
    /// button.
    control_click: Cell<bool>,
    hovered: Cell<bool>,
    /// Something that GPUI draws over the view covers the pointer, for example a screenshot's still image. AppKit sends
    /// the view the moves in its tracking area, even when something is in front of the view.
    covered: Cell<bool>,
    /// The number of the current touchpad gesture. With the number, the engine's answer about one gesture does not
    /// apply to the next gesture.
    gesture: Cell<u64>,
    /// The last scroll event of the current gesture while the fingers are on the touchpad. AppKit can track a swipe
    /// only from such an event.
    latest_finger_event: RefCell<Option<Retained<AnyObject>>>,
    /// The page got a step of the current pinch. So the next steps continue the same gesture.
    pinching: Cell<bool>,
    /// The stage of the last pressure event of a force touch trackpad: 1 for a click, 2 for a force click.
    pressure_stage: Cell<isize>,
    kind: PageViewKind,
    /// The press of the primary button in a picture-in-picture window, which can move the window.
    window_press: Cell<Option<WindowPress>>,
    /// Hears where the pointer moved over the view, or that it left it, with `None`.
    pointer_listener: RefCell<Option<PointerListener>>,
    pointer_lock: RefCell<Option<HeldPointer>>,
}

/// The pointer that the page locked. The cursor is hidden and detached from the mouse, so it stays where the lock began,
/// and AppKit still reports how far the mouse moves.
struct HeldPointer {
    /// In device pixels of the page.
    position: (f32, f32),
    monitor: Retained<AnyObject>,
}

/// What the view shows its page in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageViewKind {
    BrowserWindow,
    /// A window that floats above the others and shows a video. It follows the pointer also while Lazybird is in the
    /// background, since Ladybird shows the window's controls on hover. A drag of its page moves it, and nothing zooms
    /// its page, which is sized to the video.
    PictureInPicture,
}

#[derive(Clone, Copy)]
struct WindowPress {
    /// On the screen, in points.
    start: CGPoint,
    claim: PressClaim,
}

/// The window waits for the page to handle the press before it moves, rather than guess while the page is busy. The page
/// claims a press that it cancels, as its media controls do to scrub.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PressClaim {
    Unknown,
    Page,
    Window,
}

/// `progress` goes from 0 to 1 as the fingers move. `finished` is `None` while the fingers are on the touchpad. When
/// they lift, `finished` tells whether the swipe navigates.
#[derive(Clone, Copy, Debug)]
pub struct SwipeUpdate {
    pub progress: f64,
    pub finished: Option<bool>,
}

thread_local! {
    static STATES: RefCell<HashMap<usize, Rc<State>>> = RefCell::default();
}

fn state_of(view: &AnyObject) -> Option<Rc<State>> {
    let key = ptr::from_ref(view).addr();
    STATES.with_borrow(|states| states.get(&key).cloned())
}

pub struct PageView {
    native_view: NativeView,
    view: Retained<AnyObject>,
    root_layer: Retained<CALayer>,
    layer_host: RefCell<Option<Retained<CALayer>>>,
    background: Cell<Hsla>,
    state: Rc<State>,
}

impl PageView {
    pub fn new(engine: Engine, window: &mut Window, cx: &mut App) -> Result<Self> {
        Self::new_of_kind(engine, PageViewKind::BrowserWindow, window, cx)
    }

    pub fn new_of_kind(
        engine: Engine,
        kind: PageViewKind,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let root_layer = CALayer::layer();
        root_layer.setBackgroundColor(Some(&cg_color(gpui::white())));
        // While the window shrinks, a frame can be larger than the page area. Show only the part that fits.
        root_layer.setMasksToBounds(true);

        // SAFETY: The class is a subclass of NSView. Windows exist only on the main thread, so this code runs there.
        let view: Retained<AnyObject> = unsafe {
            let view: Allocated<AnyObject> = msg_send![page_view_class(), alloc];
            let view: Retained<AnyObject> = msg_send![view, initWithFrame: CGRect::ZERO];
            // `setLayer:` before `setWantsLayer:` makes a layer-hosting view. AppKit then leaves the layer tree to the
            // view.
            let _: () = msg_send![&*view, setLayer: &*root_layer];
            let _: () = msg_send![&*view, setWantsLayer: true];

            let active = match kind {
                PageViewKind::BrowserWindow => TRACKING_ACTIVE_IN_ACTIVE_APP,
                PageViewKind::PictureInPicture => TRACKING_ACTIVE_ALWAYS,
            };
            let options = TRACKING_MOUSE_ENTERED_AND_EXITED
                | TRACKING_MOUSE_MOVED
                | active
                | TRACKING_IN_VISIBLE_RECT;
            let area: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
            let area: Retained<AnyObject> = msg_send![
                area,
                initWithRect: CGRect::ZERO,
                options: options,
                owner: &*view,
                userInfo: ptr::null::<AnyObject>()
            ];
            let _: () = msg_send![&*view, addTrackingArea: &*area];
            view
        };

        let state = Rc::new(State {
            engine,
            tab: Cell::new(None),
            cursor: RefCell::new(native_cursor(&PageCursor::default())),
            pressed_buttons: Cell::new(0),
            control_click: Cell::new(false),
            hovered: Cell::new(false),
            covered: Cell::new(false),
            gesture: Cell::new(0),
            pinching: Cell::new(false),
            pressure_stage: Cell::new(0),
            latest_finger_event: RefCell::default(),
            kind,
            window_press: Cell::new(None),
            pointer_listener: RefCell::default(),
            pointer_lock: RefCell::default(),
        });
        STATES.with_borrow_mut(|states| {
            states.insert(Retained::as_ptr(&view).addr(), state.clone());
        });

        // SAFETY: `view` is a live NSView that is in no view hierarchy. GPUI retains it from here on.
        let native_view = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx)? };

        Ok(Self {
            native_view,
            view,
            root_layer,
            layer_host: RefCell::default(),
            background: Cell::new(gpui::white()),
            state,
        })
    }

    /// The color that shows where the page has no frame: before its first frame, and while it lays out for the size
    /// that the window grew to.
    pub fn set_background(&self, color: Hsla, cx: &mut App) {
        if self.background.replace(color) == color {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.root_layer.setBackgroundColor(Some(&cg_color(color)));
        CATransaction::commit();
        self.native_view.set_background(color, cx);
    }

    pub fn native_view(&self) -> NativeView {
        self.native_view.clone()
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.native_view.focus_handle(cx)
    }

    /// `None` shows nothing.
    pub fn set_remote_layer(&self, context_id: Option<NonZeroU32>) {
        let mut layer_host = self.layer_host.borrow_mut();
        if let Some(context_id) = context_id
            && let Some(host) = layer_host.as_ref()
        {
            // SAFETY: The layer is a CALayerHost. `layer_host_class` checked that the class has `contextId`.
            let current: u32 = unsafe { msg_send![&**host, contextId] };
            if current == context_id.get() {
                return;
            }
        }

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if let Some(host) = layer_host.take() {
            host.removeFromSuperlayer();
        }
        if let Some(context_id) = context_id {
            match layer_host_class() {
                Some(class) => {
                    // SAFETY: `layer_host_class` checked that the class is a CALayer subclass and that it has
                    // `setContextId:`.
                    let host: Retained<CALayer> = unsafe {
                        let host: Allocated<CALayer> = msg_send![class, alloc];
                        let host: Retained<CALayer> = msg_send![host, init];
                        let _: () = msg_send![&*host, setContextId: context_id.get()];
                        host
                    };
                    host.setAnchorPoint(CGPoint::ZERO);
                    host.setFrame(self.root_layer.bounds());
                    host.setAutoresizingMask(
                        CAAutoresizingMask::LayerWidthSizable
                            | CAAutoresizingMask::LayerHeightSizable,
                    );
                    self.root_layer.addSublayer(&host);
                    *layer_host = Some(host);
                }
                None => log::error!("This system has no CALayerHost to show the page with"),
            }
        }
        CATransaction::commit();
    }

    /// The view sends its input to this tab. The tab does not change what the view shows.
    pub fn set_tab(&self, tab: Option<TabId>) {
        if self.state.tab.replace(tab) != tab {
            release_pointer(&self.state);
            self.state.pressed_buttons.set(0);
            self.state.control_click.set(false);
        }
    }

    /// Tracks the rest of the touchpad gesture as a swipe through the history. `on_update` gets the progress of the
    /// swipe. Returns `false` for an earlier gesture, when the fingers are not on the touchpad, or when the user turned
    /// off swiping between pages.
    pub fn track_swipe(
        &self,
        gesture: u64,
        back: bool,
        on_update: impl Fn(SwipeUpdate) + 'static,
    ) -> bool {
        if gesture != self.state.gesture.get() {
            return false;
        }
        let Some(event) = self.state.latest_finger_event.borrow().clone() else {
            return false;
        };
        // SAFETY: This NSEvent class method only reads a system preference.
        let enabled: bool =
            unsafe { msg_send![class!(NSEvent), isSwipeTrackingFromScrollEventsEnabled] };
        if !enabled {
            return false;
        }

        // The swipe navigates when the fingers lift with the indicator all the way in. It does not use AppKit's
        // decision that the swipe succeeded. AppKit accepts a quick flick of any length. AppKit rejects a slow swipe
        // that went far enough. The indicator follows how far the fingers moved in either direction. So it goes back
        // out when the fingers turn.
        let progress = Cell::new(0.);
        let last_amount = Cell::new(0.);
        let lifted = Cell::new(false);
        let handler = block2::RcBlock::new(
            move |amount: f64, phase: usize, is_complete: Bool, _stop: *mut Bool| {
                if lifted.get() {
                    return;
                }
                let moved = amount.abs() - last_amount.get();
                last_amount.set(amount.abs());
                progress.set((progress.get() + moved / GESTURE_AMOUNT_TO_NAVIGATE).clamp(0., 1.));
                let ended = phase & (PHASE_ENDED | PHASE_CANCELLED) != 0 || is_complete.as_bool();
                if ended {
                    lifted.set(true);
                }
                on_update(SwipeUpdate {
                    progress: progress.get(),
                    finished: ended.then(|| progress.get() >= 1.),
                });
            },
        );
        let (minimum, maximum): (f64, f64) = if back { (0., 1.) } else { (-1., 0.) };
        // SAFETY: The event is a scroll event, and the fingers are still on the touchpad. AppKit copies the handler.
        unsafe {
            let _: () = msg_send![
                &*event,
                trackSwipeEventWithOptions: SWIPE_TRACKING_LOCK_DIRECTION | SWIPE_TRACKING_CLAMP_GESTURE_AMOUNT,
                dampenAmountThresholdMin: minimum,
                max: maximum,
                usingHandler: &*handler
            ];
        }
        true
    }

    /// An AppKit menu takes the release of the button that opened it. Once no button is down, the page gets the releases
    /// of the buttons that went down over it, as Ladybird's Mac frontend sends them.
    pub fn release_buttons_taken_by_menu(&self) {
        let pressed = self.state.pressed_buttons.get();
        let Some(tab) = self.state.tab.get().filter(|_| pressed != 0) else {
            return;
        };
        // SAFETY: These NSEvent class methods only read the state of the pointer. The view is live, and its window is
        // null or live.
        let position = unsafe {
            let system_pressed: usize = msg_send![class!(NSEvent), pressedMouseButtons];
            if system_pressed != 0 {
                return;
            }
            let window: *mut AnyObject = msg_send![&*self.view, window];
            if window.is_null() {
                None
            } else {
                let on_screen: CGPoint = msg_send![class!(NSEvent), mouseLocation];
                let in_window: CGPoint = msg_send![window, convertPointFromScreen: on_screen];
                let in_view: CGPoint = msg_send![
                    &*self.view,
                    convertPoint: in_window,
                    fromView: ptr::null::<AnyObject>()
                ];
                let scale: f64 = msg_send![window, backingScaleFactor];
                Some(((in_view.x * scale) as f32, (in_view.y * scale) as f32))
            }
        };
        self.state.pressed_buttons.set(0);
        self.state.control_click.set(false);
        let Some((x, y)) = position else {
            return;
        };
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
            self.state.engine.mouse_event(
                tab,
                &sys::LbMouseEvent {
                    r#type: sys::LB_MOUSE_UP,
                    x,
                    y,
                    button,
                    buttons,
                    click_count: 1,
                    ..Default::default()
                },
            );
        }
    }

    /// `listener` hears where the pointer moved over the view, also where GPUI draws over it, or that it left it, with
    /// `None`. It runs in an AppKit callback, so it must not update the app.
    pub fn set_pointer_listener(&self, listener: impl Fn(Option<Point<Pixels>>) + 'static) {
        *self.state.pointer_listener.borrow_mut() = Some(Box::new(listener));
    }

    /// The page handled the press of the primary button, which it claimed if it cancelled it. A drag of a press that the
    /// page did not claim moves a picture-in-picture window.
    pub fn page_handled_press(&self, page_claimed_press: bool) {
        if let Some(press) = self.state.window_press.get()
            && press.claim == PressClaim::Unknown
        {
            self.state.window_press.set(Some(WindowPress {
                claim: if page_claimed_press {
                    PressClaim::Page
                } else {
                    PressClaim::Window
                },
                ..press
            }));
        }
    }

    /// Hides the cursor and keeps it where it is. The page then gets how far the mouse moves, until
    /// [`Self::release_pointer`]. Returns `false` when the view cannot hold the pointer.
    pub fn hold_pointer(&self) -> bool {
        if self.state.pointer_lock.borrow().is_some() {
            return true;
        }
        // SAFETY: The view is live, and its window is null or live. The monitor's handler runs on the main thread, and
        // returns the event that it got, so that the event goes on to the view.
        let held = unsafe {
            let window: *mut AnyObject = msg_send![&*self.view, window];
            if window.is_null() {
                return false;
            }
            let on_screen = mouse_location();
            let in_window: CGPoint = msg_send![window, convertPointFromScreen: on_screen];
            let in_view: CGPoint = msg_send![
                &*self.view,
                convertPoint: in_window,
                fromView: ptr::null::<AnyObject>()
            ];
            let scale: f64 = msg_send![window, backingScaleFactor];
            let state = Rc::downgrade(&self.state);
            let window_address = window.addr();
            // AppKit sends the moves of a cursor that stays still to the window, and the view's tracking area may not
            // get them. Ladybird's Qt UI reads them the same way.
            let handler =
                block2::RcBlock::new(move |event: NonNull<AnyObject>| -> *mut AnyObject {
                    let event_ref = event.as_ref();
                    let event_window: *mut AnyObject = msg_send![event_ref, window];
                    if event_window.addr() == window_address
                        && let Some(state) = state.upgrade()
                    {
                        send_locked_move(&state, event_ref, scale);
                    }
                    event.as_ptr()
                });
            let monitor: Option<Retained<AnyObject>> = msg_send![
                class!(NSEvent),
                addLocalMonitorForEventsMatchingMask: MASK_MOUSE_MOVED
                    | MASK_LEFT_MOUSE_DRAGGED
                    | MASK_RIGHT_MOUSE_DRAGGED
                    | MASK_OTHER_MOUSE_DRAGGED,
                handler: &*handler
            ];
            let Some(monitor) = monitor else {
                return false;
            };
            let _: () = msg_send![class!(NSCursor), hide];
            objc2_core_graphics::CGAssociateMouseAndMouseCursorPosition(false);
            HeldPointer {
                position: ((in_view.x * scale) as f32, (in_view.y * scale) as f32),
                monitor,
            }
        };
        *self.state.pointer_lock.borrow_mut() = Some(held);
        true
    }

    /// Shows the cursor again where the lock began. AppKit counts the hides of the cursor, so this undoes only a hold.
    pub fn release_pointer(&self) {
        release_pointer(&self.state);
    }

    pub fn set_cursor(&self, cursor: &PageCursor) {
        let cursor = native_cursor(cursor);
        if self.state.hovered.get() && !self.state.covered.get() {
            set_cursor(&cursor);
        }
        *self.state.cursor.borrow_mut() = cursor;
    }
}

impl Drop for PageView {
    fn drop(&mut self) {
        release_pointer(&self.state);
        let key = Retained::as_ptr(&self.view).addr();
        STATES.with_borrow_mut(|states| states.remove(&key));
    }
}

fn release_pointer(state: &State) {
    let Some(held) = state.pointer_lock.borrow_mut().take() else {
        return;
    };
    // SAFETY: The monitor is the one that `hold_pointer` added. The cursor was hidden there.
    unsafe {
        let _: () = msg_send![class!(NSEvent), removeMonitor: &*held.monitor];
        let _: () = msg_send![class!(NSCursor), unhide];
    }
    objc2_core_graphics::CGAssociateMouseAndMouseCursorPosition(true);
}

/// # Safety
///
/// `event` must be a live mouse NSEvent.
unsafe fn send_locked_move(state: &State, event: &AnyObject, scale: f64) {
    let Some(tab) = state.tab.get() else {
        return;
    };
    let Some(position) = state
        .pointer_lock
        .borrow()
        .as_ref()
        .map(|held| held.position)
    else {
        return;
    };
    // SAFETY: The caller makes sure that `event` is a mouse event. Its deltas are in points.
    let (delta_x, delta_y, modifiers) = unsafe {
        let delta_x: f64 = msg_send![event, deltaX];
        let delta_y: f64 = msg_send![event, deltaY];
        (delta_x, delta_y, modifier_bits(event))
    };
    if delta_x == 0. && delta_y == 0. {
        return;
    }
    state.engine.mouse_event(
        tab,
        &sys::LbMouseEvent {
            r#type: sys::LB_MOUSE_MOVE,
            x: position.0,
            y: position.1,
            buttons: state.pressed_buttons.get(),
            modifiers,
            has_locked_movement: true,
            locked_movement_x: (delta_x * scale) as f32,
            locked_movement_y: (delta_y * scale) as f32,
            ..Default::default()
        },
    );
}

fn cg_color(color: Hsla) -> objc2_core_foundation::CFRetained<CGColor> {
    let color = color.to_rgb();
    CGColor::new_srgb(
        color.r.into(),
        color.g.into(),
        color.b.into(),
        color.a.into(),
    )
}

/// CALayerHost shows the layer tree that another process commits into a CoreAnimation context. It is not public API.
/// So this function looks up the class and checks it before use. Ladybird's own frontends do the same.
fn layer_host_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let class = AnyClass::get(c"CALayerHost")?;
        let is_layer = std::iter::successors(class.superclass(), |class| class.superclass())
            .any(|superclass| superclass == class!(CALayer));
        let has_context_id = class.instance_method(sel!(contextId)).is_some()
            && class.instance_method(sel!(setContextId:)).is_some();
        (is_layer && has_context_id).then_some(class)
    })
}

fn page_view_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"LazybirdPageView", class!(NSView))
            .expect("the class is only registered here");
        // SAFETY: Each function matches the signature of its selector.
        unsafe {
            builder.add_method(sel!(isFlipped), yes as extern "C" fn(_, _) -> _);
            builder.add_method(sel!(acceptsFirstResponder), yes as extern "C" fn(_, _) -> _);
            builder.add_method(
                sel!(acceptsFirstMouse:),
                yes_for_event as extern "C" fn(_, _, _) -> _,
            );
            builder.add_method(
                sel!(setFrameSize:),
                set_frame_size as extern "C" fn(_, _, _),
            );
            for selector in [
                sel!(mouseDown:),
                sel!(rightMouseDown:),
                sel!(otherMouseDown:),
            ] {
                builder.add_method(selector, mouse_down as extern "C" fn(_, _, _));
            }
            for selector in [sel!(mouseUp:), sel!(rightMouseUp:), sel!(otherMouseUp:)] {
                builder.add_method(selector, mouse_up as extern "C" fn(_, _, _));
            }
            for selector in [
                sel!(mouseMoved:),
                sel!(mouseDragged:),
                sel!(rightMouseDragged:),
                sel!(otherMouseDragged:),
            ] {
                builder.add_method(selector, mouse_moved as extern "C" fn(_, _, _));
            }
            builder.add_method(sel!(mouseEntered:), mouse_entered as extern "C" fn(_, _, _));
            builder.add_method(sel!(mouseExited:), mouse_exited as extern "C" fn(_, _, _));
            builder.add_method(sel!(scrollWheel:), scroll_wheel as extern "C" fn(_, _, _));
            builder.add_method(sel!(magnifyWithEvent:), magnify as extern "C" fn(_, _, _));
            builder.add_method(sel!(swipeWithEvent:), swipe as extern "C" fn(_, _, _));
            builder.add_method(sel!(keyUp:), key_up as extern "C" fn(_, _, _));
            builder.add_method(
                sel!(quickLookWithEvent:),
                quick_look as extern "C" fn(_, _, _),
            );
            builder.add_method(
                sel!(pressureChangeWithEvent:),
                pressure_change as extern "C" fn(_, _, _),
            );
        }
        builder.register()
    })
}

extern "C" fn yes(_: &AnyObject, _: Sel) -> Bool {
    Bool::YES
}

extern "C" fn yes_for_event(_: &AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
    Bool::YES
}

extern "C" fn set_frame_size(this: &AnyObject, _: Sel, size: CGSize) {
    // SAFETY: `this` is a live view. Its layer and sublayers stay live while the view is live.
    unsafe {
        let _: () = msg_send![super(this, class!(NSView)), setFrameSize: size];
        // Without this, the sublayers slide into place and do not follow the view at once.
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let layer: Option<Retained<CALayer>> = msg_send![this, layer];
        if let Some(sublayers) = layer.and_then(|layer| layer.sublayers()) {
            let frame = CGRect::new(CGPoint::ZERO, size);
            for index in 0..sublayers.count() {
                sublayers.objectAtIndex(index).setFrame(frame);
            }
        }
        CATransaction::commit();
    }
}

struct MouseInput {
    state: Rc<State>,
    tab: TabId,
    x: f32,
    y: f32,
    scale: f64,
    modifiers: u32,
}

/// # Safety
///
/// `this` must be a page view. `event` must be a live NSEvent.
unsafe fn mouse_input(this: &AnyObject, event: &AnyObject) -> Option<MouseInput> {
    let state = state_of(this)?;
    let tab = state.tab.get()?;
    // SAFETY: The caller makes sure that `this` is a view and `event` is an event.
    unsafe {
        let in_window: CGPoint = msg_send![event, locationInWindow];
        let position: CGPoint =
            msg_send![this, convertPoint: in_window, fromView: ptr::null::<AnyObject>()];
        let window: *mut AnyObject = msg_send![this, window];
        let scale: f64 = if window.is_null() {
            1.
        } else {
            msg_send![window, backingScaleFactor]
        };
        Some(MouseInput {
            state,
            tab,
            x: (position.x * scale) as f32,
            y: (position.y * scale) as f32,
            scale,
            modifiers: modifier_bits(event),
        })
    }
}

/// # Safety
///
/// `event` must be a live NSEvent.
unsafe fn modifier_bits(event: &AnyObject) -> u32 {
    // SAFETY: The caller makes sure that `event` is an event.
    let flags: usize = unsafe { msg_send![event, modifierFlags] };
    let mut bits = 0;
    if flags & MODIFIER_SHIFT != 0 {
        bits |= sys::LB_MOD_SHIFT;
    }
    if flags & MODIFIER_CONTROL != 0 {
        bits |= sys::LB_MOD_CTRL;
    }
    if flags & MODIFIER_OPTION != 0 {
        bits |= sys::LB_MOD_ALT;
    }
    if flags & MODIFIER_COMMAND != 0 {
        bits |= sys::LB_MOD_SUPER;
    }
    bits
}

/// # Safety
///
/// `event` must be a live mouse NSEvent.
unsafe fn button_bit(event: &AnyObject) -> Option<u32> {
    // SAFETY: The caller makes sure that `event` is a mouse event.
    let button: isize = unsafe { msg_send![event, buttonNumber] };
    match button {
        0 => Some(sys::LB_BUTTON_PRIMARY),
        1 => Some(sys::LB_BUTTON_SECONDARY),
        2 => Some(sys::LB_BUTTON_MIDDLE),
        3 => Some(sys::LB_BUTTON_BACKWARD),
        4 => Some(sys::LB_BUTTON_FORWARD),
        _ => None,
    }
}

extern "C" fn mouse_down(this: &AnyObject, _: Sel, event: &AnyObject) {
    // SAFETY: AppKit sends a page view its mouse events.
    let (Some(input), Some(mut button)) = (unsafe { mouse_input(this, event) }, unsafe {
        button_bit(event)
    }) else {
        return;
    };
    // A click with Control held is a secondary click on macOS.
    if button == sys::LB_BUTTON_PRIMARY && input.modifiers & sys::LB_MOD_CTRL != 0 {
        button = sys::LB_BUTTON_SECONDARY;
        input.state.control_click.set(true);
    }
    let buttons = input.state.pressed_buttons.get() | button;
    input.state.pressed_buttons.set(buttons);
    if input.state.kind == PageViewKind::PictureInPicture && button == sys::LB_BUTTON_PRIMARY {
        input.state.window_press.set(Some(WindowPress {
            start: mouse_location(),
            claim: PressClaim::Unknown,
        }));
    }
    // SAFETY: As above.
    let click_count: isize = unsafe { msg_send![event, clickCount] };

    input.state.engine.mouse_event(
        input.tab,
        &sys::LbMouseEvent {
            r#type: sys::LB_MOUSE_DOWN,
            x: input.x,
            y: input.y,
            button,
            buttons,
            modifiers: input.modifiers,
            click_count: click_count.max(1) as u32,
            ..Default::default()
        },
    );
}

extern "C" fn mouse_up(this: &AnyObject, _: Sel, event: &AnyObject) {
    // SAFETY: AppKit sends a page view its mouse events.
    let (Some(input), Some(mut button)) = (unsafe { mouse_input(this, event) }, unsafe {
        button_bit(event)
    }) else {
        return;
    };
    if button == sys::LB_BUTTON_PRIMARY && input.state.control_click.replace(false) {
        button = sys::LB_BUTTON_SECONDARY;
    }
    if button == sys::LB_BUTTON_PRIMARY {
        input.state.window_press.set(None);
    }
    // The page gets a button up only for a button that went down over the page. The pointer can be anywhere when the
    // button goes up.
    let pressed = input.state.pressed_buttons.get();
    if pressed & button == 0 {
        return;
    }
    let buttons = pressed & !button;
    input.state.pressed_buttons.set(buttons);
    // SAFETY: As above.
    let click_count: isize = unsafe { msg_send![event, clickCount] };
    input.state.engine.mouse_event(
        input.tab,
        &sys::LbMouseEvent {
            r#type: sys::LB_MOUSE_UP,
            x: input.x,
            y: input.y,
            button,
            buttons,
            modifiers: input.modifiers,
            click_count: click_count.max(1) as u32,
            ..Default::default()
        },
    );
}

/// # Safety
///
/// `this` must be a page view. `event` must be a live mouse NSEvent, or `None` when the pointer left the view.
unsafe fn tell_pointer_listener(state: &State, this: &AnyObject, event: Option<&AnyObject>) {
    if let Some(listener) = &*state.pointer_listener.borrow() {
        // SAFETY: The caller makes sure that `this` is a view and `event` is an event.
        let position = event.map(|event| unsafe {
            let in_window: CGPoint = msg_send![event, locationInWindow];
            let position: CGPoint =
                msg_send![this, convertPoint: in_window, fromView: ptr::null::<AnyObject>()];
            point(px(position.x as f32), px(position.y as f32))
        });
        listener(position);
    }
}

fn mouse_location() -> CGPoint {
    // SAFETY: This NSEvent class method only reads where the pointer is.
    unsafe { msg_send![class!(NSEvent), mouseLocation] }
}

/// Moves a picture-in-picture window with the drag of a press that the page did not claim. The window takes the press
/// over, so the page sees it cancelled. Returns `true` when the window moves.
///
/// # Safety
///
/// `this` must be a page view. `event` must be a live mouse NSEvent.
unsafe fn start_window_drag(this: &AnyObject, event: &AnyObject, input: &MouseInput) -> bool {
    let Some(press) = input.state.window_press.get() else {
        return false;
    };
    if press.claim != PressClaim::Window {
        return false;
    }
    let location = mouse_location();
    if (location.x - press.start.x).hypot(location.y - press.start.y) < WINDOW_DRAG_DISTANCE {
        return false;
    }
    input.state.window_press.set(None);
    input.state.pressed_buttons.set(0);
    input.state.control_click.set(false);
    input.state.engine.mouse_event(
        input.tab,
        &sys::LbMouseEvent {
            r#type: sys::LB_MOUSE_CANCEL,
            x: input.x,
            y: input.y,
            modifiers: input.modifiers,
            ..Default::default()
        },
    );
    // SAFETY: The caller makes sure that `this` is a view and `event` a mouse event. AppKit moves the window from a drag
    // event as from the press.
    unsafe {
        let window: *mut AnyObject = msg_send![this, window];
        if window.is_null() {
            return false;
        }
        let _: () = msg_send![window, performWindowDragWithEvent: event];
    }
    true
}

/// Returns `false` when something that GPUI draws in front of the view takes the mouse event.
///
/// # Safety
///
/// `this` must be a view. `event` must be a live NSEvent.
unsafe fn reaches_view(this: &AnyObject, event: &AnyObject) -> bool {
    // SAFETY: The caller makes sure that `this` is a view and `event` is an event. GPUI's view answers a hit test with
    // the native view below GPUI's content, where nothing that GPUI draws takes the mouse. A press gets the same
    // answer.
    unsafe {
        let window: *mut AnyObject = msg_send![this, window];
        if window.is_null() {
            return false;
        }
        let content_view: *mut AnyObject = msg_send![window, contentView];
        if content_view.is_null() {
            return false;
        }
        // The frame view around the content view has no superview. So its `hitTest:` takes the window's coordinates.
        let frame_view: *mut AnyObject = msg_send![content_view, superview];
        let root_view = if frame_view.is_null() {
            content_view
        } else {
            frame_view
        };
        let position: CGPoint = msg_send![event, locationInWindow];
        let hit: *mut AnyObject = msg_send![root_view, hitTest: position];
        if hit.is_null() {
            return false;
        }
        let reaches: Bool = msg_send![hit, isDescendantOf: this];
        reaches.as_bool()
    }
}

extern "C" fn mouse_moved(this: &AnyObject, _: Sel, event: &AnyObject) {
    // SAFETY: AppKit sends a page view its mouse events.
    let Some(input) = (unsafe { mouse_input(this, event) }) else {
        return;
    };
    // The monitor of the held pointer sends the moves.
    if input.state.pointer_lock.borrow().is_some() {
        return;
    }
    // SAFETY: As above.
    unsafe { tell_pointer_listener(&input.state, this, Some(event)) };
    // SAFETY: As above.
    if unsafe { start_window_drag(this, event, &input) } {
        return;
    }
    // A drag that started on the page continues to send moves wherever the pointer goes. Without a drag, the page gets
    // the pointer only where nothing covers the view. Where something covers the view, that thing sets the cursor.
    // SAFETY: As above.
    let covered = input.state.pressed_buttons.get() == 0 && !unsafe { reaches_view(this, event) };
    if input.state.covered.replace(covered) != covered && covered {
        input.state.engine.mouse_event(
            input.tab,
            &sys::LbMouseEvent {
                r#type: sys::LB_MOUSE_LEAVE,
                x: input.x,
                y: input.y,
                modifiers: input.modifiers,
                ..Default::default()
            },
        );
    }
    if covered {
        return;
    }
    input.state.engine.mouse_event(
        input.tab,
        &sys::LbMouseEvent {
            r#type: sys::LB_MOUSE_MOVE,
            x: input.x,
            y: input.y,
            buttons: input.state.pressed_buttons.get(),
            modifiers: input.modifiers,
            ..Default::default()
        },
    );
    if input.state.hovered.get() {
        set_cursor(&input.state.cursor.borrow());
    }
}

extern "C" fn mouse_entered(this: &AnyObject, _: Sel, event: &AnyObject) {
    if let Some(state) = state_of(this) {
        state.hovered.set(true);
        // SAFETY: AppKit sends a page view its mouse events.
        unsafe { tell_pointer_listener(&state, this, Some(event)) };
        // SAFETY: AppKit sends a page view its mouse events.
        let covered = !unsafe { reaches_view(this, event) };
        state.covered.set(covered);
        if !covered {
            set_cursor(&state.cursor.borrow());
        }
    }
}

extern "C" fn mouse_exited(this: &AnyObject, _: Sel, event: &AnyObject) {
    if let Some(state) = state_of(this) {
        state.hovered.set(false);
        // SAFETY: AppKit sends a page view its mouse events.
        unsafe { tell_pointer_listener(&state, this, None) };
    }
    // SAFETY: AppKit sends a page view its mouse events.
    let Some(input) = (unsafe { mouse_input(this, event) }) else {
        return;
    };
    // A drag that started on the page continues when the pointer leaves the page. So the page gets no leave event.
    if input.state.pressed_buttons.get() != 0 {
        return;
    }
    input.state.engine.mouse_event(
        input.tab,
        &sys::LbMouseEvent {
            r#type: sys::LB_MOUSE_LEAVE,
            x: input.x,
            y: input.y,
            modifiers: input.modifiers,
            ..Default::default()
        },
    );
}

extern "C" fn scroll_wheel(this: &AnyObject, _: Sel, event: &AnyObject) {
    // SAFETY: AppKit sends a page view its mouse events.
    let Some(input) = (unsafe { mouse_input(this, event) }) else {
        return;
    };
    // Ladybird zooms the page for a scroll with Control held.
    if input.state.kind == PageViewKind::PictureInPicture && input.modifiers & sys::LB_MOD_CTRL != 0
    {
        return;
    }
    // SAFETY: As above.
    let (is_precise, delta_x, delta_y, phase, momentum_phase) = unsafe {
        let is_precise: bool = msg_send![event, hasPreciseScrollingDeltas];
        let delta_x: f64 = msg_send![event, scrollingDeltaX];
        let delta_y: f64 = msg_send![event, scrollingDeltaY];
        let phase: usize = msg_send![event, phase];
        let momentum_phase: usize = msg_send![event, momentumPhase];
        (is_precise, delta_x, delta_y, phase, momentum_phase)
    };

    // The phase of a touchpad gesture tells whether the fingers are still on the touchpad. AppKit can track a swipe
    // only while the fingers are on the touchpad.
    let state = &input.state;
    if phase & PHASE_BEGAN != 0 {
        state.gesture.set(state.gesture.get() + 1);
    }
    let fingers_on_touchpad = phase & (PHASE_BEGAN | PHASE_CHANGED) != 0;
    *state.latest_finger_event.borrow_mut() = fingers_on_touchpad.then(|| {
        // SAFETY: The event is live during the call. Retaining it keeps it live after the call.
        unsafe { Retained::retain(ptr::from_ref(event).cast_mut()) }.expect("the event is not null")
    });
    let wheel_phase = if phase & (PHASE_BEGAN | PHASE_CHANGED | PHASE_STATIONARY) != 0 {
        sys::LB_WHEEL_PHASE_ONGOING
    } else if phase & (PHASE_ENDED | PHASE_CANCELLED) != 0 {
        sys::LB_WHEEL_PHASE_ENDED
    } else if momentum_phase & (PHASE_BEGAN | PHASE_CHANGED | PHASE_STATIONARY) != 0 {
        sys::LB_WHEEL_PHASE_MOMENTUM
    } else if momentum_phase & (PHASE_ENDED | PHASE_CANCELLED) != 0 {
        sys::LB_WHEEL_PHASE_ENDED
    } else {
        sys::LB_WHEEL_PHASE_NONE
    };
    // In the may-begin phase, the fingers have not moved yet.
    if phase & PHASE_MAY_BEGIN != 0 {
        return;
    }
    // An AppKit delta moves the content. A page delta moves the viewport. So their signs are opposite. Precise deltas
    // are in points. Other deltas are in lines.
    let to_device = if is_precise {
        -input.scale
    } else {
        -input.scale * PIXELS_PER_WHEEL_LINE
    };
    input.state.engine.mouse_event(
        input.tab,
        &sys::LbMouseEvent {
            r#type: sys::LB_MOUSE_WHEEL,
            x: input.x,
            y: input.y,
            buttons: input.state.pressed_buttons.get(),
            modifiers: input.modifiers,
            wheel_delta_x: (delta_x * to_device) as f32,
            wheel_delta_y: (delta_y * to_device) as f32,
            wheel_is_precise: is_precise,
            wheel_phase,
            gesture: if wheel_phase == sys::LB_WHEEL_PHASE_NONE {
                0
            } else {
                state.gesture.get()
            },
            ..Default::default()
        },
    );
}

extern "C" fn magnify(this: &AnyObject, _: Sel, event: &AnyObject) {
    // SAFETY: AppKit sends a page view its gesture events.
    let Some(input) = (unsafe { mouse_input(this, event) }) else {
        return;
    };
    if input.state.kind == PageViewKind::PictureInPicture {
        return;
    }
    // SAFETY: As above.
    let (magnification, phase) = unsafe {
        let magnification: f64 = msg_send![event, magnification];
        let phase: usize = msg_send![event, phase];
        (magnification, phase)
    };
    let state = &input.state;
    if phase & PHASE_BEGAN != 0 {
        state.pinching.set(false);
    }
    if phase & (PHASE_ENDED | PHASE_CANCELLED) != 0 {
        state.pinching.set(false);
        return;
    }
    if magnification == 0. || !magnification.is_finite() {
        return;
    }
    let continues_gesture = state.pinching.replace(true);
    state.engine.pinch_event(
        input.tab,
        (input.x, input.y),
        magnification,
        input.modifiers,
        continues_gesture,
    );
}

/// Where the trackpad settings swipe between pages with three fingers, AppKit sends one swipe event when the fingers
/// lift instead of the scroll events of a two-finger swipe, as Safari and Chromium get it.
extern "C" fn swipe(this: &AnyObject, _: Sel, event: &AnyObject) {
    let Some(state) = state_of(this) else {
        return;
    };
    let Some(tab) = state.tab.get() else {
        return;
    };
    if state.kind == PageViewKind::PictureInPicture {
        return;
    }
    // SAFETY: AppKit sends a page view its gesture events.
    let delta_x: f64 = unsafe { msg_send![event, deltaX] };
    // AppKit's deltaX is positive for a swipe to the left, which goes back, as in Chromium.
    if delta_x > 0. {
        state.engine.go_back(tab);
    } else if delta_x < 0. {
        state.engine.go_forward(tab);
    }
}

/// AppKit sends this for the Look Up tap of the trackpad and for Control-Command-D, the system's Look Up shortcut,
/// which never arrives as a key press. The word looked up is the one under the pointer.
extern "C" fn quick_look(this: &AnyObject, _: Sel, event: &AnyObject) {
    // SAFETY: AppKit sends the message to a live page view, on the main thread.
    unsafe {
        let window: *mut AnyObject = msg_send![this, window];
        if window.is_null()
            || !look_up_at(this, msg_send![window, mouseLocationOutsideOfEventStream])
        {
            let _: () = msg_send![super(this, class!(NSView)), quickLookWithEvent: event];
        }
    }
}

/// A force click looks up the word under the pointer, when the user chose that in the trackpad's settings.
extern "C" fn pressure_change(this: &AnyObject, _: Sel, event: &AnyObject) {
    let Some(state) = state_of(this) else {
        return;
    };
    // SAFETY: AppKit sends the message to a live page view with a pressure event, on the main thread.
    unsafe {
        let stage: isize = msg_send![event, stage];
        if state.pressure_stage.replace(stage) != 1 || stage != 2 {
            return;
        }
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let key = ns_string(c"com.apple.trackpad.forceClick");
        let force_click_looks_up: isize = msg_send![defaults, integerForKey: &*key];
        if force_click_looks_up == 1 {
            look_up_at(this, msg_send![event, locationInWindow]);
        }
    }
}

/// Returns `false` when the view shows no tab.
///
/// # Safety
///
/// `this` must be a live page view, on the main thread.
unsafe fn look_up_at(this: &AnyObject, in_window: CGPoint) -> bool {
    let Some(state) = state_of(this) else {
        return false;
    };
    let Some(tab) = state.tab.get() else {
        return false;
    };
    // SAFETY: The caller makes sure that `this` is a live view.
    let (position, scale) = unsafe {
        let position: CGPoint =
            msg_send![this, convertPoint: in_window, fromView: ptr::null::<AnyObject>()];
        let window: *mut AnyObject = msg_send![this, window];
        let scale: f64 = if window.is_null() {
            1.
        } else {
            msg_send![window, backingScaleFactor]
        };
        (position, scale)
    };
    state.engine.look_up(
        tab,
        (position.x * scale).round() as i32,
        (position.y * scale).round() as i32,
    );
    true
}

fn ns_string(text: &CStr) -> Retained<AnyObject> {
    // SAFETY: NSString copies the C string. The class method returns an autoreleased string, which this retains.
    unsafe {
        let string: *mut AnyObject =
            msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()];
        Retained::retain(string).expect("an NSString of a C string")
    }
}

extern "C" fn key_up(this: &AnyObject, _: Sel, event: &AnyObject) {
    let Some(state) = state_of(this) else {
        return;
    };
    let Some(tab) = state.tab.get() else {
        return;
    };
    // SAFETY: AppKit sends a page view its key events.
    let (key, modifiers) = unsafe { (key_name(event), modifier_bits(event)) };
    if let Some(key) = key {
        state
            .engine
            .key_event(tab, KeyEventKind::Up, &key, None, modifiers, false);
    }
}

/// Returns the key's name as GPUI names it. The engine gets keys by their GPUI names.
///
/// # Safety
///
/// `event` must be a live key NSEvent.
unsafe fn key_name(event: &AnyObject) -> Option<String> {
    // SAFETY: The caller guarantees that `event` is a key event.
    let key_code: u16 = unsafe { msg_send![event, keyCode] };
    let named = match key_code {
        0x24 | 0x4c => "enter",
        0x30 => "tab",
        0x31 => "space",
        0x33 => "backspace",
        0x35 => "escape",
        0x75 => "delete",
        0x7b => "left",
        0x7c => "right",
        0x7d => "down",
        0x7e => "up",
        0x73 => "home",
        0x77 => "end",
        0x74 => "pageup",
        0x79 => "pagedown",
        0x7a => "f1",
        0x78 => "f2",
        0x63 => "f3",
        0x76 => "f4",
        0x60 => "f5",
        0x61 => "f6",
        0x62 => "f7",
        0x64 => "f8",
        0x65 => "f9",
        0x6d => "f10",
        0x67 => "f11",
        0x6f => "f12",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.into());
    }
    // SAFETY: As above. The string lives as long as the event, and the event outlives this call.
    unsafe {
        let characters: *mut AnyObject = msg_send![event, charactersIgnoringModifiers];
        if characters.is_null() {
            return None;
        }
        let utf8: *const c_char = msg_send![characters, UTF8String];
        if utf8.is_null() {
            return None;
        }
        let key = CStr::from_ptr(utf8).to_string_lossy().to_lowercase();
        (!key.is_empty()).then_some(key)
    }
}

fn set_cursor(cursor: &AnyObject) {
    // SAFETY: `cursor` is an NSCursor.
    unsafe {
        let _: () = msg_send![cursor, set];
    }
}

fn native_cursor(cursor: &PageCursor) -> Retained<AnyObject> {
    match cursor {
        PageCursor::Standard(style) => standard_cursor(*style),
        PageCursor::Hidden => hidden_cursor(),
        PageCursor::Image(image) => image_cursor(image).unwrap_or_else(|| {
            log::debug!(
                "Unable to make a cursor of the page's {}x{} image",
                image.width,
                image.height
            );
            standard_cursor(CursorStyle::Arrow)
        }),
    }
}

fn standard_cursor(style: CursorStyle) -> Retained<AnyObject> {
    // SAFETY: NSCursor's class methods return live, shared cursors.
    unsafe {
        match style {
            CursorStyle::PointingHand => msg_send![class!(NSCursor), pointingHandCursor],
            CursorStyle::IBeam => msg_send![class!(NSCursor), IBeamCursor],
            CursorStyle::IBeamCursorForVerticalLayout => {
                msg_send![class!(NSCursor), IBeamCursorForVerticalLayout]
            }
            CursorStyle::Crosshair => msg_send![class!(NSCursor), crosshairCursor],
            CursorStyle::ResizeLeftRight
            | CursorStyle::ResizeColumn
            | CursorStyle::ResizeLeft
            | CursorStyle::ResizeRight => msg_send![class!(NSCursor), resizeLeftRightCursor],
            CursorStyle::ResizeUpDown
            | CursorStyle::ResizeRow
            | CursorStyle::ResizeUp
            | CursorStyle::ResizeDown => msg_send![class!(NSCursor), resizeUpDownCursor],
            CursorStyle::OpenHand => msg_send![class!(NSCursor), openHandCursor],
            CursorStyle::ClosedHand => msg_send![class!(NSCursor), closedHandCursor],
            CursorStyle::OperationNotAllowed => {
                msg_send![class!(NSCursor), operationNotAllowedCursor]
            }
            CursorStyle::DragCopy => msg_send![class!(NSCursor), dragCopyCursor],
            CursorStyle::DragLink => msg_send![class!(NSCursor), dragLinkCursor],
            CursorStyle::ContextualMenu => msg_send![class!(NSCursor), contextualMenuCursor],
            CursorStyle::Arrow
            | CursorStyle::ResizeUpLeftDownRight
            | CursorStyle::ResizeUpRightDownLeft => msg_send![class!(NSCursor), arrowCursor],
        }
    }
}

/// A cursor of one transparent pixel. Unlike `+[NSCursor hide]`, which counts its calls for the whole app, it hides the
/// pointer only while the view sets it.
fn hidden_cursor() -> Retained<AnyObject> {
    thread_local! {
        static HIDDEN: Option<Retained<AnyObject>> = image_cursor(&CursorImage {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
            hotspot_x: 0,
            hotspot_y: 0,
        });
    }
    HIDDEN.with(|hidden| {
        hidden
            .clone()
            .unwrap_or_else(|| standard_cursor(CursorStyle::Arrow))
    })
}

// NSBitmapFormat
const BITMAP_FORMAT_ALPHA_NONPREMULTIPLIED: usize = 1 << 1;

fn image_cursor(image: &CursorImage) -> Option<Retained<AnyObject>> {
    let width = image.width as isize;
    let height = image.height as isize;
    if width == 0
        || height == 0
        || image.bgra.len() != image.width as usize * image.height as usize * 4
    {
        return None;
    }
    // SAFETY: The image rep allocates `height` rows of `bytesPerRow` bytes, of which this writes `width * 4` each. The
    // cursor keeps the image, which keeps the rep.
    unsafe {
        let color_space = {
            let string: *mut AnyObject = msg_send![class!(NSString), alloc];
            let string: *mut AnyObject =
                msg_send![string, initWithUTF8String: c"NSDeviceRGBColorSpace".as_ptr()];
            Retained::from_raw(string)?
        };
        let rep: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: Option<Retained<AnyObject>> = msg_send![
            rep,
            initWithBitmapDataPlanes: ptr::null_mut::<*mut u8>(),
            pixelsWide: width,
            pixelsHigh: height,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: Bool::YES,
            isPlanar: Bool::NO,
            colorSpaceName: &*color_space,
            bitmapFormat: BITMAP_FORMAT_ALPHA_NONPREMULTIPLIED,
            bytesPerRow: width * 4,
            bitsPerPixel: 32isize
        ];
        let rep = rep?;
        let data: *mut u8 = msg_send![&*rep, bitmapData];
        let bytes_per_row: isize = msg_send![&*rep, bytesPerRow];
        if data.is_null() || bytes_per_row < width * 4 {
            return None;
        }
        for (y, row) in image
            .bgra
            .chunks_exact(image.width as usize * 4)
            .enumerate()
        {
            let out =
                std::slice::from_raw_parts_mut(data.offset(y as isize * bytes_per_row), row.len());
            for (out, [blue, green, red, alpha]) in out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row.as_chunks::<4>().0)
            {
                *out = [*red, *green, *blue, *alpha];
            }
        }

        let size = CGSize::new(width as f64, height as f64);
        let ns_image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let ns_image: Retained<AnyObject> = msg_send![ns_image, initWithSize: size];
        let _: () = msg_send![&*ns_image, addRepresentation: &*rep];
        let hotspot = CGPoint::new(
            f64::from(image.hotspot_x.clamp(0, image.width as i32 - 1)),
            f64::from(image.hotspot_y.clamp(0, image.height as i32 - 1)),
        );
        let cursor: Allocated<AnyObject> = msg_send![class!(NSCursor), alloc];
        msg_send![cursor, initWithImage: &*ns_image, hotSpot: hotspot]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_image_keeps_its_size_hot_spot_and_colors() {
        let mut bgra = vec![0; 8 * 6 * 4];
        bgra[..4].copy_from_slice(&[10, 20, 30, 40]);
        let cursor = image_cursor(&CursorImage {
            width: 8,
            height: 6,
            bgra,
            hotspot_x: 3,
            hotspot_y: 4,
        })
        .expect("a cursor of the image");
        // SAFETY: `cursor` is an NSCursor whose image has one bitmap representation.
        unsafe {
            let image: Retained<AnyObject> = msg_send![&*cursor, image];
            let size: CGSize = msg_send![&*image, size];
            assert_eq!((size.width, size.height), (8., 6.));
            let hotspot: CGPoint = msg_send![&*cursor, hotSpot];
            assert_eq!((hotspot.x, hotspot.y), (3., 4.));
            let representations: Retained<AnyObject> = msg_send![&*image, representations];
            let rep: Retained<AnyObject> = msg_send![&*representations, firstObject];
            let data: *const u8 = msg_send![&*rep, bitmapData];
            assert_eq!(std::slice::from_raw_parts(data, 4), [30, 20, 10, 40]);
        }
    }

    #[test]
    fn an_image_without_all_its_pixels_makes_no_cursor() {
        let image = CursorImage {
            width: 8,
            height: 6,
            bgra: vec![0; 4],
            hotspot_x: 0,
            hotspot_y: 0,
        };
        assert!(image_cursor(&image).is_none());
    }
}
