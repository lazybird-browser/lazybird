//! Outside macOS, no native view shows the pages. The page area shows copies of the frames instead ([`crate::page`]).
//! So no [`PageView`] is ever made, and it has the macOS view's interface only so the callers need no conditions.

use std::num::NonZeroU32;

use anyhow::{Result, bail};
use gpui::{App, FocusHandle, Hsla, NativeView, Window};

use crate::engine::{Engine, PageCursor, TabId};

pub const AVAILABLE: bool = false;

pub struct SwipeUpdate {
    pub progress: f64,
    pub finished: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageViewKind {
    #[allow(
        dead_code,
        reason = "only the macOS page view makes a browser window's view"
    )]
    BrowserWindow,
    PictureInPicture,
}

pub enum PageView {}

impl PageView {
    pub fn new(_: Engine, _: &mut Window, _: &mut App) -> Result<Self> {
        bail!("pages have a native view only on macOS")
    }

    pub fn new_of_kind(_: Engine, _: PageViewKind, _: &mut Window, _: &mut App) -> Result<Self> {
        bail!("pages have a native view only on macOS")
    }

    pub fn page_handled_press(&self, _: bool) {
        match *self {}
    }

    pub fn set_pointer_listener(&self, _: impl Fn(Option<gpui::Point<gpui::Pixels>>) + 'static) {
        match *self {}
    }

    pub fn native_view(&self) -> NativeView {
        match *self {}
    }

    pub fn focus_handle(&self, _: &App) -> FocusHandle {
        match *self {}
    }

    pub fn set_remote_layer(&self, _: Option<NonZeroU32>) {
        match *self {}
    }

    pub fn set_tab(&self, _: Option<TabId>) {
        match *self {}
    }

    pub fn track_swipe(&self, _: u64, _: bool, _: impl Fn(SwipeUpdate) + 'static) -> bool {
        match *self {}
    }

    pub fn release_buttons_taken_by_menu(&self) {
        match *self {}
    }

    pub fn hold_pointer(&self) -> bool {
        match *self {}
    }

    pub fn release_pointer(&self) {
        match *self {}
    }

    pub fn set_cursor(&self, _: &PageCursor) {
        match *self {}
    }

    pub fn set_background(&self, _: Hsla, _: &mut App) {
        match *self {}
    }
}
