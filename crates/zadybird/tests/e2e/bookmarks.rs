//! The bookmarks bar, which follows Ladybird's settings.

use serde_json::json;

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

/// Has the settings page say when the bookmarks bar shows, as choosing in its menu does.
fn choose_in_settings(browser: &mut Browser, show: &str) {
    browser.eval(&format!(
        "(() => {{ const select = document.querySelector('#show-bookmarks-bar'); select.value = '{show}'; select.dispatchEvent(new Event('change')); return select.value; }})()"
    ));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_settings_page_shows_and_hides_the_bookmarks_bar() {
    let mut browser = Browser::start(&["about:settings".to_owned()]);
    // NB: A new profile starts with the bar hidden, as Ladybird's does.
    browser.wait_for("the bar to be hidden", |state| {
        state["bookmarks_bar"] == false
    });
    choose_in_settings(&mut browser, "always");
    browser.wait_for("the bar to show", |state| state["bookmarks_bar"] == true);
    choose_in_settings(&mut browser, "never");
    browser.wait_for("the bar to hide", |state| state["bookmarks_bar"] == false);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_bookmarks_bar_key_shows_and_hides_the_bar_through_the_settings() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.wait_for("the bar to be hidden", |state| {
        state["bookmarks_bar"] == false
    });
    browser.request(json!({ "op": "key", "keys": "cmd-shift-b" }));
    browser.wait_for("the bar to show", |state| state["bookmarks_bar"] == true);
    browser.request(json!({ "op": "key", "keys": "cmd-shift-b" }));
    browser.wait_for("the bar to hide", |state| state["bookmarks_bar"] == false);
}
