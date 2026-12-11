mod bookmarks;
mod browser;
mod downloads;
mod engine;
mod hub;
mod location_bar;
mod open_panel;
mod page;
mod page_view;
mod resize_sync;
mod session;
mod tab_groups;
mod theme;
mod ui_state;

use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};

use crate::{
    browser::{
        AlwaysShowBookmarksBar, Browser, CloseDevTools, CloseTab, Copy, Cut, FindInPage, FindNext,
        FindPrevious, FocusLocation, GoBack, GoForward, Minimize, NeverShowBookmarksBar,
        NewPrivateWindow, NewTab, NewWindow, NextTab, OpenDevTools, OpenLadybirdWebsite,
        OpenSettings, Paste, PreviousTab, Redo, Reload, ReopenClosedTab, ResetZoom, SelectAll,
        SelectTheme, ShowBookmarksBarOnHover, ShowBookmarksBarOnNewTabPage, ShowDownloads,
        ShowExtensions, ShowHistory, Stop, TakeScreenshot, ToggleBookmark, ToggleBookmarksBar,
        ToggleSidebar, ToggleSplitView, Undo, ViewSource, ZoomIn, ZoomOut,
    },
    engine::ShowBookmarksBar,
};

actions!(zanybird, [Quit, About]);

fn main() {
    // SAFETY: No other thread has started yet.
    unsafe { engine::add_firefox_editions_to_path() };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    engine::migrate_profile_from_former_names();

    // Each argument is a URL or a search.
    let startup_urls: Vec<String> = std::env::args().skip(1).collect();

    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx: &mut App| {
            show_app_icon();
            init_app(cx);
            browser::Automation::start(cx);
            hub::Hub::init(startup_urls, cx);

            // The app quits when the last browser window closes, even when other windows are open.
            cx.on_window_closed(|cx, _| {
                if cx
                    .windows()
                    .iter()
                    .all(|window| window.downcast::<Browser>().is_none())
                {
                    cx.quit();
                }
            })
            .detach();
            // When the engine stops, its helper processes also stop.
            cx.on_app_quit(|cx| {
                hub::Hub::quit(cx);
                engine::quit();
                async {}
            })
            .detach();

            cx.activate(true);
        });
}

/// macOS shows the icon of an app bundle by itself. Zanybird runs without one, so it gives AppKit its icon at startup.
fn show_app_icon() {
    use objc2::{
        class, msg_send,
        rc::{Allocated, Retained},
        runtime::AnyObject,
    };

    static ICNS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/zanybird.icns"));
    // SAFETY: NSData copies the bytes. AppKit retains the image, and this runs on the main thread, after AppKit
    // started.
    unsafe {
        let data: Retained<AnyObject> = msg_send![
            class!(NSData),
            dataWithBytes: ICNS.as_ptr().cast::<std::ffi::c_void>(),
            length: ICNS.len()
        ];
        let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let image: Option<Retained<AnyObject>> = msg_send![image, initWithData: &*data];
        let Some(image) = image else {
            log::error!("AppKit could not read the app icon");
            return;
        };
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![&*app, setApplicationIconImage: &*image];
    }
}

/// The UI tests also call this function.
fn init_app(cx: &mut App) {
    // GPUI gives precedence to the key bindings that come last. So Zanybird binds its keys after the components do.
    gpui_component::init(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &About, _| {
        log::info!("Zanybird {}, built on Ladybird", env!("CARGO_PKG_VERSION"));
    });
    bind_keys(cx);
    set_menus(cx, &MenuState::default());
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-t", NewTab, None),
        KeyBinding::new("cmd-n", NewWindow, None),
        KeyBinding::new("cmd-shift-p", NewPrivateWindow, None),
        KeyBinding::new("cmd-w", CloseTab, None),
        KeyBinding::new("cmd-l", FocusLocation, None),
        KeyBinding::new("cmd-r", Reload, None),
        KeyBinding::new("cmd-.", Stop, None),
        KeyBinding::new("cmd-[", GoBack, None),
        KeyBinding::new("cmd-]", GoForward, None),
        KeyBinding::new("cmd-=", ZoomIn, None),
        KeyBinding::new("cmd-+", ZoomIn, None),
        KeyBinding::new("cmd--", ZoomOut, None),
        KeyBinding::new("cmd-0", ResetZoom, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("cmd-shift-]", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new("cmd-shift-[", PreviousTab, None),
        KeyBinding::new("cmd-alt-s", ToggleSidebar, None),
        KeyBinding::new("cmd-d", ToggleBookmark, None),
        KeyBinding::new("cmd-shift-b", ToggleBookmarksBar, None),
        KeyBinding::new("cmd-x", Cut, None),
        KeyBinding::new("cmd-c", Copy, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-a", SelectAll, None),
        KeyBinding::new("cmd-z", Undo, None),
        KeyBinding::new("cmd-shift-z", Redo, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-y", ShowHistory, None),
        KeyBinding::new("cmd-k cmd-t", SelectTheme, None),
        KeyBinding::new("cmd-f", FindInPage, None),
        KeyBinding::new("cmd-g", FindNext, None),
        KeyBinding::new("cmd-shift-g", FindPrevious, None),
        KeyBinding::new("cmd-shift-j", ShowDownloads, None),
        KeyBinding::new("cmd-shift-s", TakeScreenshot, None),
        KeyBinding::new("cmd-shift-t", ReopenClosedTab, None),
        KeyBinding::new("cmd-1", browser::SelectTab1, None),
        KeyBinding::new("cmd-2", browser::SelectTab2, None),
        KeyBinding::new("cmd-3", browser::SelectTab3, None),
        KeyBinding::new("cmd-4", browser::SelectTab4, None),
        KeyBinding::new("cmd-5", browser::SelectTab5, None),
        KeyBinding::new("cmd-6", browser::SelectTab6, None),
        KeyBinding::new("cmd-7", browser::SelectTab7, None),
        KeyBinding::new("cmd-8", browser::SelectTab8, None),
        KeyBinding::new("cmd-9", browser::SelectLastTab, None),
        KeyBinding::new("cmd-\\", ToggleSplitView, None),
        KeyBinding::new("cmd-alt-u", ViewSource, None),
        KeyBinding::new("cmd-alt-i", OpenDevTools, None),
    ]);
}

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
    cx.set_menus([
        Menu::new("Zanybird").items([
            MenuItem::action("About Zanybird", About),
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::action("Theme…", SelectTheme),
            MenuItem::action("Extensions", ShowExtensions),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit Zanybird", Quit),
        ]),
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
            MenuItem::action("Split View", ToggleSplitView),
            MenuItem::separator(),
            MenuItem::action("Reload Page", Reload),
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
