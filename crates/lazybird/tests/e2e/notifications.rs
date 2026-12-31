use serde_json::{Value, json};

use crate::support::{Browser, Pages};

const NOTIFY: &str = r#"<!doctype html><title>notify</title>
<button id=ask onclick="Notification.requestPermission().then(p => document.title = p)">Ask</button>
<button id=notify onclick="
  const n = new Notification('Hello');
  n.onshow = () => document.title = 'shown';
  n.onerror = () => document.title = 'error';
  n.onclick = () => document.title = 'clicked';
  window.notification = n;">Notify</button>"#;

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

fn notify(browser: &mut Browser) {
    browser.click_page("#ask");
    browser.wait_for("the permission prompt", |state| {
        state["permission"] == "Notifications"
    });
    browser.answer("permission", json!({ "accept": true }));
    browser.wait_for_eval("document.title", json!("granted"));
    browser.click_page("#notify");
    browser.wait_for_eval("document.title", json!("shown"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_click_on_a_notification_shows_its_tab() {
    let pages = Pages::serve(&[("/notify.html", NOTIFY)]);
    let mut browser = Browser::start(&[pages.url("/notify.html")]);
    notify(&mut browser);
    let notifying_tab = browser.active_tab()["id"].clone();

    browser.action("lazybird::NewTab");
    browser.wait_for("the new tab", |state| state["active_tab"] != notifying_tab);

    browser.request(json!({ "op": "click_notification", "title": "Hello" }));
    browser.wait_for("the notifying tab", |state| {
        state["active_tab"] == notifying_tab
    });
    browser.wait_for_eval("document.title", json!("clicked"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_click_on_a_notification_whose_page_is_gone_opens_its_site() {
    let pages = Pages::serve(&[("/notify.html", NOTIFY), ("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/notify.html")]);
    notify(&mut browser);

    browser.eval("location = '/page.html'");
    browser.wait_for_eval("document.title", json!("page"));

    browser.request(json!({ "op": "click_notification", "title": "Hello" }));
    let site = Value::String(pages.url("/"));
    browser.wait_for("the site in a new active tab", |state| {
        let tabs = state["tabs"].as_array();
        let active = tabs.and_then(|tabs| tabs.iter().find(|tab| tab["id"] == state["active_tab"]));
        tabs.map(Vec::len) == Some(2) && active.is_some_and(|tab| tab["url"] == site)
    });
}

#[cfg(windows)]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_notification_shows_in_windows_until_its_page_closes_it() {
    let pages = Pages::serve(&[("/notify.html", NOTIFY)]);
    let mut browser = Browser::start_with_system_notifications(&[pages.url("/notify.html")]);
    notify(&mut browser);
    browser
        .eval("notification.onclose = () => document.title = 'closed'; notification.close(); 'ok'");
    browser.wait_for_eval("document.title", json!("closed"));
}
