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
browser.tabs.query({}).then(tabs => tabs.forEach(badge));
browser.tabs.onUpdated.addListener((id, change, tab) => badge(tab));"#,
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
  "browser_action": { "default_title": "Alert Test", "default_popup": "popup.html" }
}"#,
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
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "alert-test@zanybird.org"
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

/// The badge says how many windows the extension sees, and then how many tabs each has.
const WINDOWS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Windows Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "windows-test@zanybird.org" } },
  "browser_action": { "default_title": "Windows Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"setInterval(() => browser.windows.getAll({ populate: true }).then(windows => browser.browserAction.setBadgeText({
  text: windows.length + ":" + windows.map(window => window.tabs.length).join(""),
})), 100);"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn extensions_see_the_tabs_in_their_windows() {
    let extension = extension_directory(WINDOWS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("one window with its tab", |state| badge(state) == "1:1");
    // A tab that the browser has not loaded yet, such as a restored tab that never showed, has no page for extensions.
    browser.action("zanybird::NewTab");
    browser.wait_for("one window with two tabs", |state| badge(state) == "1:2");

    browser.action("zanybird::NewWindow");
    let state = browser.wait_for("the new window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let second = state["windows"][1].clone();
    browser.wait_for_in(&second, "the second window with its tab", |state| {
        badge(state) == "2:21"
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn extensions_see_no_page_in_an_unloaded_tab() {
    let extension = extension_directory(WINDOWS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("one window with its tab", |state| badge(state) == "1:1");
    browser.action("zanybird::NewTab");
    browser.wait_for("one window with two tabs", |state| badge(state) == "1:2");
    browser.action("zanybird::PreviousTab");
    browser.wait_for("the first tab to show", |state| {
        state["active_tab"] == state["tabs"][0]["id"]
    });
    browser.request(json!({ "op": "tab_menu" }));
    browser.request(json!({ "op": "menu", "item": "Unload Tab" }));
    browser.wait_for("the engine to discard the tab", |state| {
        state["tabs"][0]["unloaded"] == true
    });
    browser.wait_for("one window with the tab that has a page", |state| {
        badge(state) == "1:1"
    });
}
