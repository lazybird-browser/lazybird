//! Outside macOS, GPUI's window options are all that a picture-in-picture window has. Its window manager decides whether
//! it floats, and the window keeps its video's shape only when it opens or that shape changes.

use gpui::{Size, Window};

pub fn set_up(_: &Window) {}

/// GPUI cannot change the level of an open window, and Wayland has no request for it.
pub const CAN_STAY_ON_TOP: bool = false;

pub fn set_always_on_top(_: &Window, _: bool) {}

/// The ghost of a dragged tab gets no mouse events anyway: the window that the drag started in holds the pointer until
/// the button goes up, and the ghost closes then.
pub fn ignore_mouse(_: &Window) {}

pub fn set_size_limits(_: &Window, _: Size<f32>, _: Size<f32>, _: Size<f32>) {}
