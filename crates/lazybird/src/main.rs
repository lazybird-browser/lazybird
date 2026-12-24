mod bookmarks;
mod browser;
mod downloads;
mod engine;
mod favicon;
mod hub;
mod page;
mod page_accessibility;
mod picture_in_picture;
mod platform_text;
mod profile;
mod session;
mod system_info;
mod tab_groups;
mod theme;
mod ui_state;
mod updates;
mod zed_themes;

// The native page view, its synchronized resizes, the open panel, the About panel, the menus at the pointer, the
// definition popover, the picture-in-picture window's settings and Sparkle's updates use AppKit. Elsewhere, pages show
// copies of their frames, and modules with the same interface stand in.
std::cfg_select! {
    target_os = "macos" => {
        mod about_panel;
        mod definition_popover;
        mod floating_window;
        mod native_menu;
        mod open_panel;
        mod page_view;
        mod resize_sync;
        mod sparkle;
    }
    _ => {
        #[path = "about_panel_unavailable.rs"]
        mod about_panel;
        #[path = "definition_popover_unavailable.rs"]
        mod definition_popover;
        #[path = "floating_window_unavailable.rs"]
        mod floating_window;
        #[path = "native_menu_unavailable.rs"]
        mod native_menu;
        #[path = "open_panel_gpui.rs"]
        mod open_panel;
        #[path = "page_view_unavailable.rs"]
        mod page_view;
        #[path = "resize_sync_unavailable.rs"]
        mod resize_sync;
        #[path = "sparkle_unavailable.rs"]
        mod sparkle;
    }
}

use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};

use crate::{
    browser::{
        AlwaysShowBookmarksBar, BrowseThemes, Browser, CloseDevTools, CloseTab, Copy,
        CopySystemInfo, Cut, FindInPage, FindNext, FindPrevious, FocusLocation, GoBack, GoForward,
        Minimize, NeverShowBookmarksBar, NewPrivateWindow, NewTab, NewWindow, NextTab,
        OpenDevTools, OpenLadybirdWebsite, OpenSettings, Paste, PreviousTab, Redo, Reload,
        ReopenClosedTab, ReportIssue, ResetZoom, SelectAll, SelectTheme, ShowBookmarksBarOnHover,
        ShowBookmarksBarOnNewTabPage, ShowDownloads, ShowExtensions, ShowHistory, Stop,
        TakeScreenshot, ToggleBookmark, ToggleBookmarksBar, ToggleReaderView, ToggleSidebar,
        ToggleSplitView, Undo, ViewSource, ZoomIn, ZoomOut,
    },
    engine::ShowBookmarksBar,
};

actions!(lazybird, [Quit, About, CheckForUpdates]);

/// The bundle identifier on macOS. On Linux, desktops find the desktop file of the same name by the windows' app ID.
pub const APP_ID: &str = "com.lazybirdbrowser.Lazybird";

fn main() {
    // SAFETY: No other thread has started yet.
    #[cfg(target_os = "macos")]
    unsafe {
        engine::add_firefox_editions_to_path()
    };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    // Each argument is a URL or a search.
    let startup_urls: Vec<String> = std::env::args().skip(1).collect();

    // macOS hands the app the URLs that it opens as the default browser, or with `open`, through its delegate: those
    // that the app launched to open come before the app runs.
    let (opened_urls, mut urls_to_open) = futures::channel::mpsc::unbounded::<Vec<String>>();
    let application = gpui_platform::application().with_assets(gpui_kit_assets::AllAssets);
    application.on_open_urls(move |urls| {
        opened_urls.unbounded_send(urls).ok();
    });
    application.run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        if !runs_in_app_bundle() {
            show_app_icon();
        }
        // Before the menus, which have Check for Updates only when the build has updates.
        updates::Updates::init(cx);
        init_app(cx);
        browser::Automation::start(cx);
        hub::Hub::init(startup_urls, cx);
        cx.spawn(async move |cx| {
            use futures::StreamExt as _;
            while let Some(urls) = urls_to_open.next().await {
                cx.update(|cx| hub::Hub::open_urls(urls, cx));
            }
        })
        .detach();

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

/// An app bundle's icon comes from its asset catalog, in the dark and tinted styles too, which the icon given at startup
/// would replace.
#[cfg(target_os = "macos")]
fn runs_in_app_bundle() -> bool {
    std::env::current_exe().is_ok_and(|executable| {
        executable.ancestors().nth(2).is_some_and(|contents| {
            contents.ends_with("Contents") && contents.join("Info.plist").exists()
        })
    })
}

/// macOS shows the icon of an app bundle by itself. Run from the build, Lazybird has no bundle, so it gives AppKit its
/// icon at startup.
#[cfg(target_os = "macos")]
fn show_app_icon() {
    use objc2::{
        class, msg_send,
        rc::{Allocated, Retained},
        runtime::AnyObject,
    };

    static ICNS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/lazybird.icns"));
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
    // GPUI gives precedence to the key bindings that come last. So Lazybird binds its keys after the components do.
    gpui_component::init(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    // A menu's action runs while GPUI handles AppKit's callback, and the panel taking focus calls back into GPUI.
    cx.on_action(|_: &About, cx| {
        cx.spawn(async |_| {
            about_panel::show(env!("CARGO_PKG_VERSION"), &engine::ladybird_commit())
        })
        .detach();
    });
    cx.on_action(|_: &CheckForUpdates, cx| updates::Updates::check(cx));
    bind_keys(cx);
    set_menus(cx, &MenuState::default());
}

fn bind_keys(cx: &mut App) {
    // `secondary` is Command on macOS and Control elsewhere.
    let mut bindings: Vec<(&str, Box<dyn gpui::Action>)> = vec![
        ("secondary-q", Box::new(Quit)),
        ("secondary-t", Box::new(NewTab)),
        ("secondary-n", Box::new(NewWindow)),
        ("secondary-shift-p", Box::new(NewPrivateWindow)),
        ("secondary-w", Box::new(CloseTab)),
        ("secondary-l", Box::new(FocusLocation)),
        ("secondary-r", Box::new(Reload)),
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
        ]);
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
            MenuItem::action("Split View", ToggleSplitView),
            MenuItem::action("Reader View", ToggleReaderView),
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
