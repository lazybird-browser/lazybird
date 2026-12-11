//! Outside macOS, the page area shows copies of the frames, which GPUI paints with the rest of the window. So a resize
//! needs no synchronization.

use std::rc::Rc;

use crate::engine::{DeviceSize, Pane, WindowId};

pub struct ResizeSync;

impl ResizeSync {
    pub fn new(_: WindowId) -> Rc<Self> {
        Rc::new(Self)
    }

    pub fn will_resize(self: &Rc<Self>, _: Pane, _: DeviceSize) {}
}
