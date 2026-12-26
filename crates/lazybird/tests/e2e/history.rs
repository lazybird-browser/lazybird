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
