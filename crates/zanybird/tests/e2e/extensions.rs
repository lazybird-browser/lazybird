use serde_json::{Value, json};

use crate::support::{Browser, Pages, extension_directory};

/// The badge of the extension's button names the page of the tab.
const BADGE_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Badge Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "badge-test@zanybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Badge Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const name = url => new URL(url).pathname.replace(/\W|html/g, '');
const badge = tab => tab.url && browser.browserAction.setBadgeText({ tabId: tab.id, text: name(tab.url) });
// Extensions see a tab only a moment after it opens, without the window reports that Ladybird's own UI sends.
setInterval(() => browser.tabs.query({}).then(tabs => tabs.forEach(badge)), 200);"#,
    ),
];

const ONE: &str = "<!doctype html><title>one</title>";
const TWO: &str = "<!doctype html><title>two</title>";

fn badge(state: &Value) -> &Value {
    &state["extensions"][0]["badge"]
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn each_window_shows_the_buttons_for_its_own_tab() {
    let extension = extension_directory(BADGE_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let first =
        browser.wait_for("the badge of the first page", |state| badge(state) == "one")["window"]
            .clone();

    browser.action("zanybird::NewWindow");
    let state = browser.wait_for("the new window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let second = state["windows"][1].clone();
    let two = pages.url("/two.html");
    browser.request(json!({ "op": "key", "keys": "secondary-l", "window": second }));
    browser.request(
        json!({ "op": "type", "text": two.trim_start_matches("http://"), "window": second }),
    );
    browser.request(json!({ "op": "key", "keys": "enter", "window": second }));
    browser.wait_for_in(&second, "the badge of the second page", |state| {
        badge(state) == "two"
    });

    let state = browser.request(json!({ "op": "state", "window": first }));
    assert_eq!(
        badge(&state),
        "one",
        "the first window shows its own tab: {:#}",
        state["extensions"]
    );
}

const ALERT_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Alert Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "alert-test@zanybird.org" } },
  "browser_action": { "default_title": "Alert Test", "default_popup": "popup.html" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    // Ladybird opens a popup only for a tab that extensions see, which they do a moment after the tab opens.
    (
        "background.js",
        r#"const ready = () => browser.tabs.query({}).then(tabs => tabs.length
  ? browser.browserAction.setBadgeText({ text: "ready" })
  : setTimeout(ready, 100));
ready();"#,
    ),
    (
        "popup.html",
        r#"<!doctype html><body style="width: 200px; height: 100px">Popup<script src="popup.js"></script></body>"#,
    ),
    (
        "popup.js",
        "setTimeout(() => alert('Hello from the popup'), 100);",
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_dialog_of_an_extensions_popup_names_the_extension() {
    let extension = extension_directory(ALERT_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension to see the tab", |state| {
        badge(state) == "ready"
    });
    browser.request(json!({ "op": "extension_button", "extension": "alert-test@zanybird.org" }));
    let state = browser.wait_for("the popup's alert", |state| {
        state["popup_dialog"].is_object()
    });
    assert_eq!(
        state["popup_dialog"]["title"], "Alert Test says",
        "{:#}",
        state["popup_dialog"]
    );
}
