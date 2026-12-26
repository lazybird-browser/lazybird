//! The system's definition popover, as Look Up shows it in other apps.
//!
//! The popover shows from the window's content view, not from a page view. So it shows over a page that the window
//! paints itself, as with copied frames, as over one that a native view shows.

use gpui::{Pixels, Point, Window};
use objc2::{
    msg_send,
    runtime::{AnyObject, Bool},
};
use objc2_core_foundation::CGRect;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::engine::{self, DictionaryLookup};

/// Shows the definition of the text with the start of its baseline at `position`, in window coordinates. AppKit draws
/// the text over the page's text.
pub fn show(window: &Window, lookup: &DictionaryLookup, position: Point<Pixels>) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    let x = f64::from(position.x.as_f32());
    let y = f64::from(position.y.as_f32());
    // SAFETY: The pointer is the window's live NSView. Windows exist only on the main thread, so this code runs there.
    unsafe {
        let is_flipped: Bool = msg_send![view, isFlipped];
        let bounds: CGRect = msg_send![view, bounds];
        let y = if is_flipped.as_bool() {
            y
        } else {
            bounds.size.height - y
        };
        engine::show_definition(view.cast(), lookup, x, y);
    }
}
