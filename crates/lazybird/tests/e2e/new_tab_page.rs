use serde_json::{Value, json};

use crate::support::{Browser, Pages};

const PLAIN_PAGE: &str = "<!doctype html><title>plain</title>";
const PAGE_WITH_ICON: &str = "<!doctype html><title>icon</title><link rel=icon href='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEElEQVR4nGNg+M+AHQ0tCQDpMD/B9YBzjgAAAABJRU5ErkJggg=='>";

fn set_address(browser: &mut Browser, address: &str) {
    browser.request(json!({ "op": "edit_top_site", "index": 0 }));
    browser.wait_for("the fields of the site", |state| {
        state["bookmark_editor"] == true
    });
    browser.request(json!({ "op": "key", "keys": "tab" }));
    browser.request(json!({ "op": "type", "text": address }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_edited_site_gets_the_favicon_of_the_page_that_its_url_redirects_to() {
    let pages = Pages::serve(&[("/plain.html", PLAIN_PAGE), ("/icon.html", PAGE_WITH_ICON)]);
    let mut browser = Browser::start(&[pages.url("/plain.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "plain");
    browser.request(json!({ "op": "key", "keys": "secondary-t" }));
    let site = |title: &str, url: &str, has_favicon: bool| -> Value {
        json!([{ "title": title, "url": url, "has_favicon": has_favicon }])
    };
    let plain = site("plain", &pages.url("/plain.html"), false);
    browser.wait_for("the visited site", |state| state["top_sites"] == plain);

    // The engine adds the scheme that the user left out.
    let moved = pages.url("/moved/icon.html");
    set_address(&mut browser, moved.trim_start_matches("http://"));
    let edited = site("plain", &moved, false);
    browser.wait_for("the edited site", |state| {
        state["bookmark_editor"] == false && state["top_sites"] == edited
    });

    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": moved }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    let visited = site("plain", &moved, true);
    browser.wait_for("the favicon of the site", |state| {
        state["top_sites"] == visited
    });

    // The history has the favicon of a page that the user visited before the edit.
    browser.request(json!({ "op": "key", "keys": "secondary-t" }));
    let icon = pages.url("/icon.html");
    set_address(&mut browser, &icon);
    let known = site("plain", &icon, true);
    browser.wait_for("the known favicon", |state| state["top_sites"] == known);
}
