use serde_json::json;

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_script_that_fails_does_not_take_the_answers_of_the_next() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.wait_for_eval("document.title", json!("page"));

    assert_eq!(browser.eval("throw new Error('thrown')"), json!(null));
    assert_eq!(browser.eval("not a script"), json!(null));
    assert_eq!(
        browser.eval("'after the failures'"),
        json!("after the failures")
    );
    assert_eq!(browser.eval("document.title"), json!("page"));
}
