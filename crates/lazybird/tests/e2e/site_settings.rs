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

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_choice_for_the_site_before_a_navigation_changes_nothing() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let page = pages.url("/page.html");
    let mut browser = Browser::start(std::slice::from_ref(&page));
    browser.request(json!({ "op": "site_settings" }));
    browser.wait_for("the first site's settings", |state| {
        state["site_settings"]["host"] == "localhost"
    });
    browser.request(json!({ "op": "site_settings", "menu": "autoplay" }));

    let other_site = page.replace("localhost", "127.0.0.1");
    browser.eval(&format!("location.href = {other_site:?}"));
    browser.wait_for("the other site's settings", |state| {
        state["site_settings"]["host"] == "127.0.0.1"
    });
    browser.wait_for_eval("location.hostname", json!("127.0.0.1"));
    browser.request(json!({ "op": "menu", "item": "Allow" }));
    // The engine runs the script after the menu's command, so its answer comes after any change of the settings.
    browser.wait_for_eval("document.title", json!("page"));
    let state = browser.state();
    assert_eq!(state["site_settings"]["host"], "127.0.0.1");
    assert_eq!(state["site_settings"]["autoplay"], "Block audio");
    assert_eq!(state["site_settings"]["can_reset"], false);

    // The first site keeps its settings too.
    browser.eval(&format!("location.href = {page:?}"));
    browser.wait_for("the first site's settings again", |state| {
        state["site_settings"]["host"] == "localhost"
            && state["site_settings"]["autoplay"] == "Block audio"
    });
}
