//! On Windows, what the picture-in-picture window and a browser window that stays on top need that GPUI's window options
//! lack.

use gpui::{Size, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::GetLastError,
    UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    },
};

/// The window is a normal one, so it floats only once it stays on top.
pub fn set_up(window: &Window) {
    set_always_on_top(window, true);
}

pub const CAN_STAY_ON_TOP: bool = true;

/// The window stays above the normal windows of every application.
pub fn set_always_on_top(window: &Window, always_on_top: bool) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let above = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    // SAFETY: The handle is the window's live HWND, on the thread that the window belongs to.
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if SetWindowPos(handle.hwnd.get() as _, above, 0, 0, 0, 0, flags) == 0 {
            log::error!(
                "Unable to change the window's level: error {}",
                GetLastError()
            );
        }
    }
}

/// The ghost of a dragged tab gets no mouse events anyway: the window that the drag started in holds the pointer until
/// the button goes up, and the ghost closes then.
pub fn ignore_mouse(_: &Window) {}

/// GPUI already keeps the window's minimum size. Nothing keeps the shape of the video while the user resizes the window.
pub fn set_size_limits(_: &Window, _: Size<f32>, _: Size<f32>, _: Size<f32>) {}
