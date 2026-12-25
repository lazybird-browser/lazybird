use serde_json::{Value, json};

use crate::support::{Browser, Pages};

/// "bird" is in the text five times: once on its own in lower case, and once across two elements.
const BIRDS: &str = r#"<!doctype html><title>birds</title>
<p>A bird and a Bird.</p>
<p>Two birds, a b<b>ird</b>like thing.</p>
<div>bi</div><div>rd</div>
<p style="display:none">bird</p>
<p>A blackbird.</p>"#;

fn find(browser: &mut Browser, text: &str) {
    browser.action("lazybird::FindInPage");
    browser.wait_for("the find bar", |state| !state["find"].is_null());
    browser.request(json!({ "op": "type", "text": text }));
}

fn press(browser: &mut Browser, option: &str) {
    browser.request(json!({ "op": "find_option", "option": option }));
}

fn wait_for_result(browser: &mut Browser, result: &str) -> Value {
    browser.wait_for(&format!("{result:?} in the find bar"), |state| {
        state["find"]["result"] == result
    })["find"]
        .clone()
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_engine_finds_text_and_moves_between_the_matches() {
    let pages = Pages::serve(&[("/birds.html", BIRDS)]);
    let mut browser = Browser::start(&[pages.url("/birds.html")]);
    find(&mut browser, "bird");
    wait_for_result(&mut browser, "1 of 5");
    browser.request(json!({ "op": "key", "keys": "enter" }));
    wait_for_result(&mut browser, "2 of 5");
    browser.request(json!({ "op": "key", "keys": "shift-enter shift-enter" }));
    wait_for_result(&mut browser, "5 of 5");
    browser.request(json!({ "op": "key", "keys": "enter" }));
    // The engine searches again from the match that the user is at.
    wait_for_result(&mut browser, "1 of 5");
    press(&mut browser, "case");
    wait_for_result(&mut browser, "1 of 4");
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn whole_words_and_regular_expressions_find_their_matches() {
    let pages = Pages::serve(&[("/birds.html", BIRDS)]);
    let mut browser = Browser::start(&[pages.url("/birds.html")]);
    find(&mut browser, "bird");
    press(&mut browser, "word");
    let found = wait_for_result(&mut browser, "1 of 2");
    assert_eq!(found["markers"], json!(2));
    press(&mut browser, "case");
    wait_for_result(&mut browser, "1 of 1");
    press(&mut browser, "case");
    press(&mut browser, "word");

    press(&mut browser, "regex");
    browser.request(json!({ "op": "key", "keys": "secondary-a" }));
    browser.request(json!({ "op": "type", "text": "b[a-z]+d(s|like)" }));
    wait_for_result(&mut browser, "1 of 2");
    browser.request(json!({ "op": "key", "keys": "enter" }));
    wait_for_result(&mut browser, "2 of 2");
    browser.request(json!({ "op": "key", "keys": "enter" }));
    wait_for_result(&mut browser, "1 of 2");

    browser.request(json!({ "op": "type", "text": "(" }));
    wait_for_result(&mut browser, "Invalid");
}
