use serde_json::json;

use crate::support::{Browser, Pages};

/// The titles in the list of about:history, or `empty` when the page says that there is no history.
const TITLES: &str = "document.querySelector('#history-empty').classList.contains('hidden') ? [...document.querySelectorAll('.entry-title')].map(title => title.textContent).join() : 'empty'";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_private_window_shows_and_changes_no_history() {
    let pages = Pages::serve(&[("/page.html", "<!doctype html><title>visited</title>")]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let normal =
        browser.wait_for("the page", |state| state["tabs"][0]["title"] == "visited")["window"]
            .clone();
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": "about:history" }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for_eval(TITLES, json!("visited"));

    browser.action("lazybird::NewPrivateWindow");
    let state = browser.wait_for("the private window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let private = state["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|window| **window != normal)
        .expect("the private window")
        .clone();
    browser.request(json!({ "op": "key", "keys": "secondary-l", "window": private }));
    browser.request(json!({ "op": "type", "text": "about:history", "window": private }));
    browser.request(json!({ "op": "key", "keys": "enter", "window": private }));
    let state = browser.wait_for_in(&private, "the private history page", |state| {
        state["tabs"][0]["url"] == "about:history" && state["tabs"][0]["loading"] == false
    });
    assert_eq!(state["private"], true);
    let private_tab = state["active_tab"].clone();
    browser.wait_for_eval_in(&private_tab, TITLES, json!("empty"));

    let url = pages.url("/page.html");
    browser.request(json!({
        "op": "eval",
        "tab": private_tab,
        "script": format!("ladybird.sendMessage('removeHistoryEntry', {{ url: '{url}' }}); ladybird.sendMessage('forgetHistorySite', {{ url: '{url}' }}); document.querySelector('#history-search').value = 'visited'; document.querySelector('#history-search').dispatchEvent(new Event('input')); 'sent'"),
    }));
    // The answer to a later message shows that the engine took the earlier ones.
    browser.wait_for_eval_in(
        &private_tab,
        "document.querySelector('#history-empty').textContent.includes('match this search') ? 'answered' : document.querySelector('#history-empty').textContent",
        json!("answered"),
    );
    let normal_tab =
        browser.request(json!({ "op": "state", "window": normal }))["active_tab"].clone();
    browser.request(json!({
        "op": "eval",
        "tab": normal_tab,
        "script": "window.isBeforeReload = true; location.reload()",
    }));
    browser.wait_for_eval_in(
        &normal_tab,
        &format!("window.isBeforeReload ? 'before the reload' : {TITLES}"),
        json!("visited"),
    );
}

/// Pages with a red, a green and a blue icon.
#[cfg(target_os = "macos")]
const PAGES_WITH_ICONS: &[(&str, &str)] = &[
    (
        "/visited.html",
        "<!doctype html><title>visited</title><link rel=icon href='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEklEQVR4nGP4z8CAFWEXHbQSACj/P8Fu7N9hAAAAAElFTkSuQmCC'>",
    ),
    (
        "/bookmarked.html",
        "<!doctype html><title>bookmarked</title><link rel=icon href='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEElEQVR4nGNg+M+AHQ0tCQDpMD/B9YBzjgAAAABJRU5ErkJggg=='>",
    ),
    (
        "/forgotten.html",
        "<!doctype html><title>forgotten</title><link rel=icon href='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEElEQVR4nGNgYPiPAw0pCQCpcD/BFMrqcwAAAABJRU5ErkJggg=='>",
    ),
];

/// Runs a query in the History database of a profile whose browser has quit.
#[cfg(target_os = "macos")]
fn query_history(profile: &std::path::Path, query: &str) -> String {
    let output = std::process::Command::new("/usr/bin/sqlite3")
        .arg(profile.join("data/History.db"))
        .arg(query)
        .output()
        .expect("sqlite3 runs");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

// macOS comes with the sqlite3 that reads the profile.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_next_start_removes_the_icons_that_nothing_uses() {
    const TITLES_WITH_ICONS: &str = "[...document.querySelectorAll('.history-entry')].filter(entry => entry.querySelector('.entry-favicon img')).map(entry => entry.querySelector('.entry-title').textContent).sort().join()";
    let profile = tempfile::tempdir().unwrap();
    let pages = Pages::serve(PAGES_WITH_ICONS);
    let start = |address: &str| Browser::start_in_profile(&[address.to_owned()], profile.path());

    let mut browser = start(&pages.url("/bookmarked.html"));
    browser.request(json!({ "op": "key", "keys": "secondary-d" }));
    for address in [
        &pages.url("/visited.html"),
        &pages.url("/forgotten.html"),
        "about:history",
    ] {
        browser.request(json!({ "op": "key", "keys": "secondary-l" }));
        browser.request(json!({ "op": "type", "text": address }));
        browser.request(json!({ "op": "key", "keys": "enter" }));
        browser.wait_for("the page", |state| {
            state["tabs"][0]["url"] == address && state["tabs"][0]["loading"] == false
        });
    }
    browser.wait_for_eval(TITLES_WITH_ICONS, json!("bookmarked,forgotten,visited"));
    browser.quit();
    let icons = PAGES_WITH_ICONS.iter().map(|(path, _)| {
        let icon = query_history(
            profile.path(),
            &format!("SELECT favicon_hash FROM History WHERE url LIKE '%{path}';"),
        );
        assert!(!icon.is_empty(), "{path} has an icon");
        icon
    });
    let icons: Vec<String> = icons.collect();
    let stored = || {
        icons
            .iter()
            .map(|icon| {
                query_history(
                    profile.path(),
                    &format!("SELECT count(*) FROM Favicons WHERE hash = '{icon}';"),
                )
            })
            .collect::<Vec<_>>()
    };

    let mut browser = start("about:history");
    browser.wait_for_eval(TITLES_WITH_ICONS, json!("bookmarked,forgotten,visited"));
    for path in ["/bookmarked.html", "/forgotten.html"] {
        browser.eval(&format!(
            "ladybird.sendMessage('removeHistoryEntry', {{ url: '{}' }}); 'sent'",
            pages.url(path)
        ));
    }
    browser.eval("location.reload()");
    browser.wait_for_eval(TITLES_WITH_ICONS, json!("visited"));
    browser.quit();
    assert_eq!(stored(), ["1", "1", "1"]);

    start("about:blank").quit();
    assert_eq!(
        stored(),
        ["1", "1", "0"],
        "the history keeps the first icon, and the bookmarks keep the second"
    );
}
