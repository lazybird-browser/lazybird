use serde_json::json;

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

/// A change to `value` from a script sends no `change` event. So the script sends one, as a choice by the user does.
fn choose_in_settings(browser: &mut Browser, show: &str) {
    browser.eval(&format!(
        "(() => {{ const select = document.querySelector('#show-bookmarks-bar'); select.value = '{show}'; select.dispatchEvent(new Event('change')); return select.value; }})()"
    ));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_settings_page_shows_and_hides_the_bookmarks_bar() {
    let mut browser = Browser::start(&["about:settings".to_owned()]);
    // A new profile starts with the bar hidden. This is the default of Ladybird.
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
    browser.request(json!({ "op": "key", "keys": "secondary-shift-b" }));
    browser.wait_for("the bar to show", |state| state["bookmarks_bar"] == true);
    browser.request(json!({ "op": "key", "keys": "secondary-shift-b" }));
    browser.wait_for("the bar to hide", |state| state["bookmarks_bar"] == false);
}

/// The icon is a PNG of 8 pixels.
const PAGE_WITH_ICON: &str = "<!doctype html><title>page</title><link rel=icon href='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAEklEQVR4nGP4z8DwHx9mGBkKAMLXf4EvceABAAAAAElFTkSuQmCC'>";

/// The titles in the list of about:bookmarks.
const TITLES: &str =
    "[...document.querySelectorAll('.row .title')].map(title => title.textContent).join()";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn ladybirds_bookmarks_page_shows_and_changes_the_bookmarks() {
    let pages = Pages::serve(&[("/page.html", PAGE_WITH_ICON)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.request(json!({ "op": "key", "keys": "secondary-d" }));
    browser.action("lazybird::ShowBookmarks");
    // Only this one: Ladybird would give a new profile links to its own website.
    browser.wait_for_eval(TITLES, json!("page"));
    browser.wait_for_eval(
        "String(document.querySelector('.row .favicon img')?.naturalWidth)",
        json!(8),
    );

    // The page hears of a change that the browser makes while it is open.
    browser.eval("document.querySelector('#new-folder-button').click()");
    browser.wait_for("the name field of the new folder", |state| {
        state["bookmark_editor"] == true
    });
    browser.request(json!({ "op": "type", "text": "Folder" }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for_eval(TITLES, json!("page,Folder"));

    let open_menu = |browser: &mut Browser, row: usize| {
        browser.eval(&format!(
            "document.querySelectorAll('.row')[{row}].dispatchEvent(new MouseEvent('contextmenu', {{ bubbles: true, cancelable: true, clientX: 300, clientY: 200 }}))"
        ));
        browser.wait_for("the menu of the row", |state| !state["menu"].is_null());
    };
    open_menu(&mut browser, 0);
    browser.request(json!({ "op": "menu", "item": "Move To > Folder" }));
    browser.wait_for_eval(TITLES, json!("Folder"));

    // The browser hears of a change that the page makes.
    browser.eval("document.querySelector('.row .title').dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ctrlKey: true }))");
    browser.eval(
        "document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Delete', bubbles: true }))",
    );
    browser.wait_for_eval(TITLES, json!(""));
}

#[cfg(unix)]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_bookmark_that_cannot_be_saved_gives_a_notice() {
    use std::os::unix::fs::PermissionsExt as _;
    let profile = tempfile::tempdir().unwrap();
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start_in_profile(&[pages.url("/page.html")], profile.path());
    let config = profile.path().join("config");
    let set_mode = |mode| {
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(0o500);
    browser.request(json!({ "op": "key", "keys": "secondary-d" }));
    browser.wait_for("the notice", |state| {
        state["notice"] == "Lazybird can't save the bookmark"
    });
    set_mode(0o700);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_location_bar_suggests_imported_bookmarks_also_after_a_restart() {
    let profile = tempfile::tempdir().unwrap();
    let start = || Browser::start_in_profile(&["about:bookmarks".to_owned()], profile.path());
    let mut browser = start();
    browser.eval(
        r#"
        (() => {
            const file = new File([`<!DOCTYPE NETSCAPE-Bookmark-file-1>
                <DL><p><DT><A HREF="https://example.com/">Zebra handbook</A></DL><p>`], "bookmarks.html");
            const files = new DataTransfer();
            files.items.add(file);
            const input = document.querySelector("input[type=file]");
            input.files = files.files;
            input.dispatchEvent(new Event("change"));
        })()
        "#,
    );
    browser.wait_for_eval(TITLES, json!("Imported Bookmarks"));
    // The browser never visited the page. So only the bookmark can bring it up.
    let type_the_title = |browser: &mut Browser| {
        browser.request(json!({ "op": "key", "keys": "secondary-l" }));
        browser.request(json!({ "op": "type", "text": "zebra" }));
        browser.wait_for("the bookmark's suggestion", |state| {
            state["location_bar"]["suggestions"]
                .as_array()
                .is_some_and(|suggestions| {
                    suggestions
                        .iter()
                        .any(|suggestion| suggestion["text"] == "https://example.com/")
                })
        });
    };
    type_the_title(&mut browser);
    browser.quit();
    let mut browser = start();
    browser.wait_for_eval(TITLES, json!("Imported Bookmarks"));
    type_the_title(&mut browser);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_folders_menu_stays_open_under_the_systems_menu_of_its_bookmark() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "page");
    browser.request(json!({ "op": "key", "keys": "secondary-d" }));
    browser.action("lazybird::ShowBookmarks");
    browser.wait_for_eval(TITLES, json!("page"));
    browser.eval("document.querySelector('#new-folder-button').click()");
    browser.wait_for("the name field of the new folder", |state| {
        state["bookmark_editor"] == true
    });
    browser.request(json!({ "op": "type", "text": "Folder" }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for_eval(TITLES, json!("page,Folder"));
    browser.eval("document.querySelectorAll('.row')[0].dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 300, clientY: 200 }))");
    browser.wait_for("the menu of the row", |state| !state["menu"].is_null());
    browser.request(json!({ "op": "menu", "item": "Move To > Folder" }));
    browser.wait_for_eval(TITLES, json!("Folder"));

    let without_bar = browser.state()["page"]["y"].as_f64().unwrap();
    browser.request(json!({ "op": "key", "keys": "secondary-shift-b" }));
    let state = browser.wait_for("the bar to show", |state| {
        state["bookmarks_bar"] == true && state["page"]["y"].as_f64() > Some(without_bar + 29.)
    });
    let (x, y) = (
        state["page"]["x"].as_f64().unwrap() + 30.,
        state["page"]["y"].as_f64().unwrap(),
    );
    let has = |state: &serde_json::Value, item: &str| {
        state["menu"]
            .as_array()
            .is_some_and(|items| items.contains(&json!(item)))
    };
    browser.mouse("click", (x, y - 15.), json!({}));
    browser.wait_for("the folder's menu", |state| has(state, "Open All in Tabs"));

    // The first row of the menu, which opens below the bar.
    let row = (x + 20., y + 18.);
    browser.mouse("click", row, json!({ "button": "right" }));
    browser.wait_for("the bookmark's menu", |state| has(state, "Copy Link"));
    browser.mouse("click", (x + 500., y + 400.), json!({}));
    browser.wait_for("the folder's menu again", |state| {
        has(state, "Open All in Tabs")
    });

    browser.mouse("click", row, json!({ "button": "right" }));
    browser.wait_for("the bookmark's menu", |state| has(state, "Delete"));
    browser.request(json!({ "op": "menu", "item": "Delete" }));
    browser.wait_for("both menus to close", |state| state["menu"].is_null());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_page_dragged_to_the_bar_becomes_a_bookmark_where_it_is_dropped() {
    let pages = Pages::serve(&[
        ("/first.html", "<!doctype html><title>first</title>"),
        ("/second.html", "<!doctype html><title>second</title>"),
    ]);
    let mut browser = Browser::start(&[pages.url("/first.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "first");
    let without_bar = browser.state()["page"]["y"].as_f64().unwrap();
    browser.request(json!({ "op": "key", "keys": "secondary-d" }));
    browser.request(json!({ "op": "key", "keys": "secondary-shift-b" }));
    let state = browser.wait_for("the bar to show", |state| {
        state["page"]["y"].as_f64() > Some(without_bar + 29.)
    });
    let bar = (
        state["page"]["x"].as_f64().unwrap() + 10.,
        state["page"]["y"].as_f64().unwrap() - 15.,
    );
    browser.eval(&format!("location.href = '{}'", pages.url("/second.html")));
    browser.wait_for("the other page", |state| {
        state["tabs"][0]["title"] == "second"
    });

    // The button at the start of the address, after the buttons of the toolbar.
    let button = (220., 21.5);
    browser.mouse("move", button, json!({}));
    browser.mouse("down", button, json!({}));
    browser.mouse("drag", (button.0 + 10., button.1), json!({}));
    browser.mouse("drag", bar, json!({}));
    browser.mouse("up", bar, json!({}));
    browser.action("lazybird::ShowBookmarks");
    browser.wait_for_eval(TITLES, json!("second,first"));
}
