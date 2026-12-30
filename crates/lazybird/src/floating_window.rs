//! On macOS, what the picture-in-picture window, the ghost of a dragged tab and a browser window that stays on top need
//! of AppKit that GPUI's window options lack.

use std::sync::Once;

use gpui::{Size, Window};
use objc2::{
    ffi::{class_replaceMethod, method_getTypeEncoding},
    msg_send,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel,
};
use objc2_core_foundation::CGSize;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

// NSWindowStyleMask
const STYLE_RESIZABLE: usize = 1 << 3;

// NSWindowLevel
const LEVEL_NORMAL: isize = 0;
const LEVEL_FLOATING: isize = 3;

// NSWindowButton
const WINDOW_BUTTONS: [isize; 3] = [0, 1, 2];

fn native_window(window: &Window) -> Option<*mut AnyObject> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: The pointer is the window's live NSView, and windows exist only on the main thread.
    let native_window: *mut AnyObject =
        unsafe { msg_send![handle.ns_view.as_ptr().cast::<AnyObject>(), window] };
    (!native_window.is_null()).then_some(native_window)
}

extern "C" fn no(_: &AnyObject, _: Sel) -> Bool {
    Bool::NO
}

/// GPUI's panel can take the keyboard focus, for example from a click. It would then keep the focus when the user comes
/// back to Lazybird with a click on its Dock icon, where the browser window should get it.
///
/// This changes GPUI's class, which only Lazybird's floating windows use. Giving one panel a class of its own crashes
/// when the panel closes: AppKit observes the panel, for which the system already replaced the panel's class.
fn keep_panels_from_taking_focus() {
    static CHANGED: Once = Once::new();
    CHANGED.call_once(|| {
        let Some(panel_class) = AnyClass::get(c"GPUIPanel") else {
            log::error!("GPUI's panel class is missing, so floating windows can take the focus");
            return;
        };
        let no: extern "C" fn(&AnyObject, Sel) -> Bool = no;
        for selector in [sel!(canBecomeKeyWindow), sel!(canBecomeMainWindow)] {
            let Some(method) = panel_class.instance_method(selector) else {
                continue;
            };
            // SAFETY: `no` matches the signature of both selectors, whose types come from the method it replaces.
            unsafe {
                class_replaceMethod(
                    std::ptr::from_ref(panel_class).cast_mut(),
                    selector,
                    std::mem::transmute::<extern "C" fn(&AnyObject, Sel) -> Bool, Imp>(no),
                    method_getTypeEncoding(method),
                );
            }
        }
    });
}

/// GPUI's pop-up window is a panel, which AppKit hides while Lazybird is in the background, and which the user cannot
/// resize. The window also shows no window buttons: Ladybird draws the window's controls over its page.
pub fn set_up(window: &Window) {
    let Some(native_window) = native_window(window) else {
        return;
    };
    keep_panels_from_taking_focus();
    // SAFETY: `native_window` is the window's live NSWindow, on the main thread.
    unsafe {
        let _: () = msg_send![native_window, setHidesOnDeactivate: false];
        let style_mask: usize = msg_send![native_window, styleMask];
        let _: () = msg_send![native_window, setStyleMask: style_mask | STYLE_RESIZABLE];
        for button in WINDOW_BUTTONS {
            let button: *mut AnyObject = msg_send![native_window, standardWindowButton: button];
            if !button.is_null() {
                let _: () = msg_send![button, setHidden: true];
            }
        }
    }
}

pub const CAN_STAY_ON_TOP: bool = true;

/// The window stays above the normal windows of every application.
pub fn set_always_on_top(window: &Window, always_on_top: bool) {
    let Some(native_window) = native_window(window) else {
        return;
    };
    let level = if always_on_top {
        LEVEL_FLOATING
    } else {
        LEVEL_NORMAL
    };
    // SAFETY: `native_window` is the window's live NSWindow, on the main thread.
    unsafe {
        let _: () = msg_send![native_window, setLevel: level];
    }
}

/// The mouse acts on what is under the window, as if the window were not there.
pub fn ignore_mouse(window: &Window) {
    let Some(native_window) = native_window(window) else {
        return;
    };
    // SAFETY: `native_window` is the window's live NSWindow, on the main thread.
    unsafe {
        let _: () = msg_send![native_window, setIgnoresMouseEvents: true];
    }
}

/// The user resizes the window only to sizes of the aspect ratio of `aspect_ratio`, between `minimum` and `maximum`, in
/// points.
pub fn set_size_limits(
    window: &Window,
    aspect_ratio: Size<f32>,
    minimum: Size<f32>,
    maximum: Size<f32>,
) {
    let Some(native_window) = native_window(window) else {
        return;
    };
    let size = |size: Size<f32>| CGSize::new(size.width.into(), size.height.into());
    // SAFETY: `native_window` is the window's live NSWindow, on the main thread.
    unsafe {
        let _: () = msg_send![native_window, setContentMinSize: size(minimum)];
        let _: () = msg_send![native_window, setContentMaxSize: size(maximum)];
        let _: () = msg_send![native_window, setContentAspectRatio: size(aspect_ratio)];
    }
}
