//! The settings of the page's site, which the panel reads from Ladybird's settings and changes there.

use serde_json::json;

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_panel_shows_the_sites_settings_and_changes_autoplay() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.request(json!({ "op": "site_settings" }));
    browser.wait_for("the site's settings", |state| {
        state["site_settings"]["host"] == "localhost"
            && state["site_settings"]["autoplay"] == "Block audio"
            && state["site_settings"]["can_reset"] == false
    });

    browser.request(json!({ "op": "site_settings", "menu": "autoplay" }));
    browser.request(json!({ "op": "menu", "item": "Allow" }));
    browser.wait_for("the site's own autoplay policy", |state| {
        state["site_settings"]["autoplay"] == "Allow" && state["site_settings"]["can_reset"] == true
    });
}
