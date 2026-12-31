// A release build opens no console window. Its log still goes to a file that its output is redirected to.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bookmarks;
mod browser;
mod downloads;
mod engine;
mod extension_colors;
mod favicon;
mod frame_times;
mod hub;
mod key_bindings;
mod menu_bar;
mod open_panel;
mod page;
mod page_accessibility;
mod picture_in_picture;
mod platform_text;
mod profile;
mod session;
mod sync;
mod system_info;
mod tab_groups;
mod theme;
mod ui_state;
mod updates;
mod zed_themes;

// The native page view, its synchronized resizes, the About panel, the menus at the pointer, the definition popover, the
// picture-in-picture window's settings and Sparkle's updates use AppKit. Elsewhere, pages show copies of their frames,
// and modules with the same interface stand in. Windows has its own settings of the picture-in-picture window.
std::cfg_select! {
    target_os = "macos" => {
        mod about_panel;
        mod definition_popover;
        mod floating_window;
        mod native_menu;
        mod page_view;
        mod resize_sync;
        mod sparkle;
    }
    _ => {
        #[path = "about_panel_unavailable.rs"]
        mod about_panel;
        #[path = "definition_popover_unavailable.rs"]
        mod definition_popover;
        #[cfg_attr(windows, path = "floating_window_windows.rs")]
        #[cfg_attr(not(windows), path = "floating_window_unavailable.rs")]
        mod floating_window;
        #[path = "native_menu_unavailable.rs"]
        mod native_menu;
        #[path = "page_view_unavailable.rs"]
        mod page_view;
        #[path = "resize_sync_unavailable.rs"]
        mod resize_sync;
        #[path = "sparkle_unavailable.rs"]
        mod sparkle;
    }
}

use gpui::{App, actions};

use crate::browser::Browser;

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

    // Each argument is a URL, a file or a search. The system opens links with a "--" before the link.
    let mut arguments = std::env::args().skip(1).peekable();
    arguments.next_if(|argument| argument == "--");
    let startup_urls: Vec<String> = arguments.collect();

    #[cfg(windows)]
    {
        allow_running_browser_to_come_to_front();
        tell_installer_that_browser_runs();
    }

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
        #[cfg(target_os = "macos")]
        browser::listen_for_media_keys(cx);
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
        // This waits for the engine here, not in the future: GPUI gives the futures only 200 ms.
        cx.on_app_quit(|cx| {
            hub::Hub::quit(cx);
            engine::quit();
            updates::Updates::install_on_quit(cx);
            async {}
        })
        .detach();

        cx.activate(true);
    });
}

/// Windows lets a process take the foreground only with the permission of the one that the user started last. That is this
/// process when the user opens a link in another app, and the browser that already runs then shows the link.
#[cfg(windows)]
fn allow_running_browser_to_come_to_front() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    // SAFETY: The function takes no pointers. It fails, without harm, when this process has no such permission itself.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// `script/windows/installer.iss` asks the user to close the browser while this mutex exists. Windows removes it when the
/// process ends.
#[cfg(windows)]
fn tell_installer_that_browser_runs() {
    use windows_sys::{Win32::System::Threading::CreateMutexW, w};

    // SAFETY: The name is a NUL-terminated string, and the attributes may be null.
    let mutex = unsafe {
        CreateMutexW(
            std::ptr::null(),
            0,
            w!("com.lazybirdbrowser.Lazybird.Running"),
        )
    };
    if mutex.is_null() {
        log::warn!(
            "Unable to make the installer's mutex: {}",
            std::io::Error::last_os_error()
        );
    }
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
    cx.on_action(|_: &Quit, cx| hub::Hub::ask_to_quit(|cx| cx.quit(), cx));
    // A menu's action runs while GPUI handles AppKit's callback, and the panel taking focus calls back into GPUI.
    cx.on_action(|_: &About, cx| {
        cx.spawn(async |_| {
            about_panel::show(env!("CARGO_PKG_VERSION"), &engine::ladybird_commit())
        })
        .detach();
    });
    cx.on_action(|_: &CheckForUpdates, cx| updates::Updates::check(cx));
    key_bindings::bind_keys(cx);
    menu_bar::set_menus(cx, &menu_bar::MenuState::default());
}
