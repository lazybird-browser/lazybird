use std::path::Path;

use serde_json::Value;

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

/// What the engine saved in the profile's settings.
fn saved_settings(profile: &Path) -> Value {
    std::fs::read_to_string(profile.join("config/Settings.json"))
        .ok()
        .and_then(|contents| serde_json::from_str(&contents).ok())
        .unwrap_or_default()
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_new_user_starts_with_kagi_and_easylist() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let mut browser = Browser::start_as_new_user(&[pages.url("/page.html")], profile.path());
    browser.wait_for("the welcome screen", |state| state["welcome"] == true);
    browser.wait_until("the engine to save the defaults", || {
        let settings = saved_settings(profile.path());
        settings["searchEngine"]["engine"] == "Kagi"
            && settings["searchEngine"]["suggestions"] == true
            && settings["contentBlockers"]["enabled"] == true
            && settings["contentBlockers"]["builtInLists"]["easyList"] == true
            && settings["firstRunComplete"] == false
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_profile_from_before_the_welcome_screen_skips_it() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    // Lazybird saved this file before it had the welcome screen.
    std::fs::write(profile.path().join("lazybird-ui.json"), "{}").expect("the interface's state");
    let mut browser = Browser::start_as_new_user(&[pages.url("/page.html")], profile.path());
    browser.wait_until("the engine to save the finished first run", || {
        saved_settings(profile.path())["firstRunComplete"] == true
    });
    assert_eq!(browser.state()["welcome"], false);
}
