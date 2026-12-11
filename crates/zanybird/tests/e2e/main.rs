//! These tests need the Ladybird build and a macOS session that can show windows. So they are ignored by default. Run
//! them with:
//!
//! ```sh
//! cargo test -p zanybird --test e2e -- --ignored --test-threads=1
//! ```

mod bookmarks;
mod downloads;
mod input;
mod prompts;
mod screenshot;
mod site_settings;
mod support;
mod tabs;
