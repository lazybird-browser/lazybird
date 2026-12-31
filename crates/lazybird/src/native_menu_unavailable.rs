//! Outside macOS, GPUI draws every menu. So no [`NativeMenu`] is ever made, and this module has the macOS module's
//! interface only so the callers need no conditions.

use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{Image, Modifiers, Pixels, Point, SharedString, Window};

#[allow(dead_code, reason = "only macOS shows these items")]
pub enum MenuItem {
    Action {
        title: SharedString,
        enabled: bool,
        checked: bool,
        image: Option<Arc<Image>>,
        index: usize,
    },
    Submenu {
        title: SharedString,
        image: Option<Arc<Image>>,
        items: Vec<MenuItem>,
    },
    Header(SharedString),
    Separator,
}

pub fn held_modifiers() -> Option<Modifiers> {
    None
}

pub enum NativeMenu {}

impl NativeMenu {
    pub fn show(
        _: &Window,
        _: Vec<MenuItem>,
        _: Point<Pixels>,
        _: bool,
    ) -> Option<(Self, oneshot::Receiver<Option<usize>>)> {
        None
    }

    pub fn update(&mut self, _: Vec<MenuItem>) -> bool {
        match *self {}
    }
}
