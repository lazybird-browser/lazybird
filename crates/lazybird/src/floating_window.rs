//! On macOS, what the picture-in-picture window and the ghost of a dragged tab need of AppKit that GPUI's window
//! options lack.

use gpui::{Size, Window};
use objc2::{msg_send, runtime::AnyObject};
use objc2_core_foundation::CGSize;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

// NSWindowStyleMask
const STYLE_RESIZABLE: usize = 1 << 3;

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

/// GPUI's pop-up window is a panel, which AppKit hides while Lazybird is in the background, and which the user cannot
/// resize. The window also shows no window buttons: Ladybird draws the window's controls over its page.
pub fn set_up(window: &Window) {
    let Some(native_window) = native_window(window) else {
        return;
    };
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
