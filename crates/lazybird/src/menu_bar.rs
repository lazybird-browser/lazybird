use gpui::{App, Menu, MenuItem, SystemMenuType};

use crate::{
    About, CheckForUpdates, Quit,
    browser::{
        AlwaysShowBookmarksBar, BrowseThemes, CloseDevTools, CloseTab, Copy, CopySystemInfo, Cut,
        FindInPage, FindNext, FindPrevious, FocusLocation, GoBack, GoForward, Minimize,
        NeverShowBookmarksBar, NewPrivateWindow, NewTab, NewWindow, NextTab, OpenDevTools,
        OpenLadybirdWebsite, OpenSettings, Paste, PreviousTab, Redo, Reload, ReloadWithoutCache,
        ReopenClosedTab, ReportIssue, ResetZoom, SelectAll, SelectTheme, ShowBookmarks,
        ShowBookmarksBarOnHover, ShowBookmarksBarOnNewTabPage, ShowDownloads, ShowExtensions,
        ShowHistory, ShowSync, Stop, TakeScreenshot, ToggleBookmark, ToggleBookmarksBar,
        ToggleReaderView, ToggleSidebar, ToggleSplitView, ToggleTabView, Undo, ViewSource, ZoomIn,
        ZoomOut,
    },
    engine::ShowBookmarksBar,
    updates,
};

#[derive(Default)]
pub struct MenuState {
    pub show_bookmarks_bar: ShowBookmarksBar,
    pub devtools_running: bool,
}

pub fn set_menus(cx: &mut App, state: &MenuState) {
    let bookmarks_bar_item =
        |name: &'static str, action: Box<dyn gpui::Action>, show| MenuItem::Action {
            name: name.into(),
            action,
            os_action: None,
            checked: state.show_bookmarks_bar == show,
            disabled: false,
        };
    let mut app_items = vec![MenuItem::action("About Lazybird", About)];
    if updates::Updates::can_check(cx) {
        app_items.push(MenuItem::action("Check for Updates…", CheckForUpdates));
    }
    app_items.push(MenuItem::action("Copy System Info", CopySystemInfo));
    app_items.push(MenuItem::action("Report an Issue", ReportIssue));
    cx.set_menus([
        Menu::new("Lazybird").items(app_items.into_iter().chain([
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::action("Theme…", SelectTheme),
            MenuItem::action("Browse Zed Themes…", BrowseThemes),
            MenuItem::action("Extensions", ShowExtensions),
            MenuItem::action("Lazybird Sync", ShowSync),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit Lazybird", Quit),
        ])),
        Menu::new("File").items([
            MenuItem::action("New Tab", NewTab),
            MenuItem::action("New Window", NewWindow),
            MenuItem::action("New Private Window", NewPrivateWindow),
            MenuItem::action("Open Location…", FocusLocation),
            MenuItem::separator(),
            MenuItem::action("Take Screenshot", TakeScreenshot),
            MenuItem::separator(),
            MenuItem::action("Close Tab", CloseTab),
            MenuItem::action("Reopen Closed Tab", ReopenClosedTab),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::separator(),
            MenuItem::action("Cut", Cut),
            MenuItem::action("Copy", Copy),
            MenuItem::action("Paste", Paste),
            MenuItem::action("Select All", SelectAll),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Find").items([
                MenuItem::action("Find in Page", FindInPage),
                MenuItem::action("Find Next", FindNext),
                MenuItem::action("Find Previous", FindPrevious),
            ])),
        ]),
        Menu::new("View").items([
            MenuItem::action("Toggle Sidebar", ToggleSidebar),
            MenuItem::action("Tab View", ToggleTabView),
            MenuItem::action("Split View", ToggleSplitView),
            MenuItem::action("Reader View", ToggleReaderView),
            MenuItem::separator(),
            MenuItem::action("Reload Page", Reload),
            MenuItem::action("Reload Without Cache", ReloadWithoutCache),
            MenuItem::action("Stop Loading", Stop),
            MenuItem::separator(),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            MenuItem::action("Actual Size", ResetZoom),
        ]),
        Menu::new("Bookmarks").items([
            MenuItem::action("Bookmark This Page", ToggleBookmark),
            MenuItem::separator(),
            MenuItem::action("Toggle Bookmarks Bar", ToggleBookmarksBar),
            MenuItem::submenu(Menu::new("Show Bookmarks Bar").items([
                bookmarks_bar_item(
                    "Always",
                    Box::new(AlwaysShowBookmarksBar),
                    ShowBookmarksBar::Always,
                ),
                bookmarks_bar_item(
                    "On the New Tab Page",
                    Box::new(ShowBookmarksBarOnNewTabPage),
                    ShowBookmarksBar::OnNewTabPage,
                ),
                bookmarks_bar_item(
                    "When Hovering the Toolbar",
                    Box::new(ShowBookmarksBarOnHover),
                    ShowBookmarksBar::OnHover,
                ),
                bookmarks_bar_item(
                    "Never",
                    Box::new(NeverShowBookmarksBar),
                    ShowBookmarksBar::Never,
                ),
            ])),
            MenuItem::separator(),
            MenuItem::action("Manage Bookmarks", ShowBookmarks),
        ]),
        Menu::new("History").items([
            MenuItem::action("Back", GoBack),
            MenuItem::action("Forward", GoForward),
            MenuItem::separator(),
            MenuItem::action("Show All History", ShowHistory),
        ]),
        Menu::new("Develop").items([
            MenuItem::action("View Page Source", ViewSource),
            MenuItem::action("Developer Tools", OpenDevTools),
            MenuItem::Action {
                name: "Stop Developer Tools".into(),
                action: Box::new(CloseDevTools),
                os_action: None,
                checked: false,
                disabled: !state.devtools_running,
            },
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::separator(),
            MenuItem::action("Downloads", ShowDownloads),
            MenuItem::separator(),
            MenuItem::action("Show Next Tab", NextTab),
            MenuItem::action("Show Previous Tab", PreviousTab),
        ]),
        Menu::new("Help").items([MenuItem::action("Ladybird Website", OpenLadybirdWebsite)]),
    ]);
}
