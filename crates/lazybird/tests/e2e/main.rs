//! These tests need the Ladybird build and a session that can show windows: macOS, or on Linux an X11 or Wayland
//! session, such as Xvfb. So they are ignored by default. Run them with:
//!
//! ```sh
//! cargo test -p lazybird --test e2e -- --ignored --test-threads=1
//! ```
//!
//! `reading_the_clipboard_waits_for_the_paste_button` needs text on the clipboard.

mod accessibility;
mod bookmarks;
// The tests crash the pages with a signal.
#[cfg(unix)]
mod crash;
#[cfg(windows)]
mod default_browser;
mod devtools;
mod downloads;
mod extensions;
mod find;
mod history;
mod input;
// Only macOS has a dictionary to look words up in.
#[cfg(target_os = "macos")]
mod look_up;
// Only macOS has the Now Playing controls that the test reads.
#[cfg(target_os = "macos")]
mod media;
mod menus;
mod new_tab_page;
mod notifications;
mod page_address;
mod pointer_lock;
mod prompts;
mod reader_view;
mod screenshot;
mod scripts;
mod site_settings;
mod suggestions;
mod support;
mod sync;
// The test reads the settings of macOS.
#[cfg(target_os = "macos")]
mod system_preferences;
#[cfg(windows)]
mod system_preferences_windows;
mod tabs;
// The test asks macOS which processes keep the display awake.
#[cfg(target_os = "macos")]
mod wake_lock;
mod welcome;
