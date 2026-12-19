//! Outside macOS, GPUI's window options are all that a picture-in-picture window has. Its window manager decides whether
//! it floats, and the window keeps its video's shape only when it opens or that shape changes.

use gpui::{Size, Window};

pub fn set_up(_: &Window) {}

pub fn set_size_limits(_: &Window, _: Size<f32>, _: Size<f32>, _: Size<f32>) {}
