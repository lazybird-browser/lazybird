use std::time::{Duration, Instant};

use serde_json::json;

use crate::support::{Browser, Pages};

const LINK: &str = "<!doctype html><title>link</title><a id=get href=/notes.txt download>Get</a>";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn ladybirds_downloads_page_lists_the_downloads() {
    let pages = Pages::serve(&[("/page.html", LINK), ("/notes.txt", "notes")]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let file = browser.home().join("Downloads/notes.txt");
    std::fs::create_dir_all(file.parent().expect("the downloads folder")).unwrap();
    browser.click_page("#get");
    let started = Instant::now();
    while !file.exists() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the download did not finish"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": "about:downloads" }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for_eval(
        "document.querySelector('.download-name')?.textContent ?? ''",
        json!("notes.txt"),
    );
}
