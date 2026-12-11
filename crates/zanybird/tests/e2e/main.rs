//! End-to-end tests, which run the browser with the Ladybird engine and drive it through its automation channel, as
//! DEVELOPMENT.md describes. They need the Ladybird build and a macOS session that can show windows, so they are ignored
//! unless asked for:
//!
//! ```sh
//! cargo test -p zanybird --test e2e -- --ignored --test-threads=1
//! ```
//!
//! Each test starts its own browser, with a profile of its own, on pages that a server in the test serves.

mod bookmarks;
mod input;
mod prompts;
mod screenshot;
mod site_settings;
mod support;
mod tabs;
