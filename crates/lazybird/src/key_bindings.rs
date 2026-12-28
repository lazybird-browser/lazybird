use gpui::{App, KeyBinding};

use crate::{
    Quit,
    browser::{
        self, CloseTab, Copy, Cut, FindInPage, FindNext, FindPrevious, FocusLocation, GoBack,
        GoForward, Minimize, NewPrivateWindow, NewTab, NewWindow, NextTab, OpenDevTools,
        OpenSettings, Paste, PreviousTab, Redo, Reload, ReopenClosedTab, ResetZoom, SelectAll,
        SelectTheme, ShowDownloads, ShowHistory, Stop, TakeScreenshot, ToggleBookmark,
        ToggleBookmarksBar, ToggleReaderView, ToggleSidebar, ToggleSplitView, Undo, ViewSource,
        ZoomIn, ZoomOut,
    },
};

pub(super) fn bind_keys(cx: &mut App) {
    // `secondary` is Command on macOS and Control elsewhere.
    let mut bindings: Vec<(&str, Box<dyn gpui::Action>)> = vec![
        ("secondary-q", Box::new(Quit)),
        ("secondary-t", Box::new(NewTab)),
        ("secondary-n", Box::new(NewWindow)),
        ("secondary-shift-p", Box::new(NewPrivateWindow)),
        ("secondary-w", Box::new(CloseTab)),
        ("secondary-l", Box::new(FocusLocation)),
        ("secondary-r", Box::new(Reload)),
        ("secondary-shift-r", Box::new(browser::ReloadWithoutCache)),
        ("secondary-.", Box::new(Stop)),
        ("secondary-[", Box::new(GoBack)),
        ("secondary-]", Box::new(GoForward)),
        ("secondary-=", Box::new(ZoomIn)),
        ("secondary-+", Box::new(ZoomIn)),
        ("secondary--", Box::new(ZoomOut)),
        ("secondary-0", Box::new(ResetZoom)),
        ("ctrl-tab", Box::new(NextTab)),
        ("secondary-shift-]", Box::new(NextTab)),
        ("ctrl-shift-tab", Box::new(PreviousTab)),
        ("secondary-shift-[", Box::new(PreviousTab)),
        ("secondary-alt-s", Box::new(ToggleSidebar)),
        ("secondary-d", Box::new(ToggleBookmark)),
        ("secondary-shift-b", Box::new(ToggleBookmarksBar)),
        ("secondary-alt-r", Box::new(ToggleReaderView)),
        ("secondary-x", Box::new(Cut)),
        ("secondary-c", Box::new(Copy)),
        ("secondary-v", Box::new(Paste)),
        ("secondary-a", Box::new(SelectAll)),
        ("secondary-z", Box::new(Undo)),
        ("secondary-shift-z", Box::new(Redo)),
        ("secondary-m", Box::new(Minimize)),
        ("secondary-,", Box::new(OpenSettings)),
        ("secondary-y", Box::new(ShowHistory)),
        ("secondary-k secondary-t", Box::new(SelectTheme)),
        ("secondary-f", Box::new(FindInPage)),
        ("secondary-g", Box::new(FindNext)),
        ("secondary-shift-g", Box::new(FindPrevious)),
        ("secondary-shift-j", Box::new(ShowDownloads)),
        ("secondary-shift-s", Box::new(TakeScreenshot)),
        ("secondary-shift-t", Box::new(ReopenClosedTab)),
        ("secondary-1", Box::new(browser::SelectTab1)),
        ("secondary-2", Box::new(browser::SelectTab2)),
        ("secondary-3", Box::new(browser::SelectTab3)),
        ("secondary-4", Box::new(browser::SelectTab4)),
        ("secondary-5", Box::new(browser::SelectTab5)),
        ("secondary-6", Box::new(browser::SelectTab6)),
        ("secondary-7", Box::new(browser::SelectTab7)),
        ("secondary-8", Box::new(browser::SelectTab8)),
        ("secondary-9", Box::new(browser::SelectLastTab)),
        ("secondary-\\", Box::new(ToggleSplitView)),
        ("secondary-alt-u", Box::new(ViewSource)),
        ("secondary-alt-i", Box::new(OpenDevTools)),
    ];
    if cx.platform_info().os != gpui::OperatingSystem::Mac {
        bindings.extend([
            ("alt-left", Box::new(GoBack) as Box<dyn gpui::Action>),
            ("alt-right", Box::new(GoForward)),
            ("ctrl-shift-i", Box::new(OpenDevTools)),
            ("f5", Box::new(Reload)),
            ("ctrl-f5", Box::new(browser::ReloadWithoutCache)),
            ("f11", Box::new(browser::ToggleFullScreen)),
        ]);
    } else {
        bindings.push(("ctrl-cmd-f", Box::new(browser::ToggleFullScreen)));
    }
    let bindings: Vec<KeyBinding> = bindings
        .into_iter()
        .map(|(keys, action)| {
            KeyBinding::load(keys, action, None, false, None, cx)
                .unwrap_or_else(|error| panic!("{keys} is no keystroke: {error:?}"))
        })
        .collect();
    cx.bind_keys(bindings);
}
