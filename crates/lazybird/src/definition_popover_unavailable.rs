//! Outside macOS, the system has no definition popover, and the engine finds no text to look up. So nothing calls
//! [`show`], and it exists only so the callers need no conditions.

use gpui::{Pixels, Point, Window};

use crate::engine::DictionaryLookup;

pub fn show(_: &Window, _: &DictionaryLookup, _: Point<Pixels>) {}
