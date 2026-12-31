use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct WindowRequest {
    pub id: u64,
    pub kind: WindowRequestKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WindowRequestKind {
    /// The moves, in order.
    MoveTabs(Vec<TabMove>),
    ActivateTab(TabId),
    SetTabPinned {
        tab: TabId,
        pinned: bool,
    },
    /// Opens a window with the tab moved to it, or else with the pages, or else with a new tab page.
    OpenWindow {
        tab: Option<TabId>,
        urls: Vec<String>,
        change: WindowChange,
        private: bool,
        /// `window.close()` closes the pages that the window opens. It does not apply to the moved tab.
        allow_scripts_to_close: bool,
    },
    ChangeWindow {
        window: WindowId,
        change: WindowChange,
        draw_attention: bool,
    },
    /// Closes the window as the user does.
    RemoveWindow(WindowId),
}

/// A move of a tab to the window, which may be the tab's own window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabMove {
    pub tab: TabId,
    pub window: WindowId,
    /// Where the tab ends up in the window's tabs.
    pub index: usize,
}

/// What a request changes of a window. What it leaves `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowChange {
    pub focused: Option<bool>,
    pub state: Option<RequestedWindowState>,
    /// In points of the screen, as [`WindowReport::bounds`] has them.
    pub left: Option<i32>,
    pub top: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// The text before the page's title in the window's title.
    pub title_preface: Option<String>,
}

impl WindowChange {
    pub fn has_bounds(&self) -> bool {
        self.left.is_some() || self.top.is_some() || self.width.is_some() || self.height.is_some()
    }
}

/// Unlike [`WindowState`], a request can minimize a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestedWindowState {
    Normal,
    Minimized,
    Maximized,
    Fullscreen,
}

pub type ClosedSessionId = u64;

/// What an extension says that the closed session is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosedSessionKind {
    /// The open window that the tab closed in, or `None` when that window is gone.
    Tab {
        window: Option<WindowId>,
    },
    Window,
}
