use serde_json::{Value, json};

use crate::support::{Browser, Pages};

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

/// Opens the URL in the active tab, and returns what the engine reports of it.
fn open(browser: &mut Browser, url: &str) -> Value {
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": url }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    let state = browser.wait_for(url, |state| state["tabs"][0]["url"] == json!(url));
    state["tabs"][0]["address"].clone()
}

/// The hosts under `.invalid` do not exist. The tab still has the URL that it could not load.
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_engine_reports_how_an_address_shows_and_whether_it_is_secure() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let local = pages.url("/page.html");
    let port = local
        .trim_start_matches("http://localhost:")
        .trim_end_matches("/page.html")
        .to_owned();
    let ip = format!("http://127.0.0.1:{port}/page.html");
    // The URL, its display text, its host, and whether it is insecure.
    let cases = [
        (
            local.clone(),
            format!("localhost:{port}/page.html"),
            format!("localhost:{port}"),
            false,
        ),
        (
            ip,
            format!("127.0.0.1:{port}/page.html"),
            format!("127.0.0.1:{port}"),
            false,
        ),
        case("http://[::1]:1/", "[::1]:1", "[::1]:1", false),
        case(
            "http://127.site.invalid/",
            "127.site.invalid",
            "127.site.invalid",
            true,
        ),
        case(
            "http://www.site.invalid:8080/",
            "site.invalid:8080",
            "www.site.invalid:8080",
            true,
        ),
        case(
            "https://www.site.invalid/news/?q=1",
            "site.invalid/news/?q=1",
            "www.site.invalid",
            false,
        ),
        // Without its scheme, this address would be laid out from right to left.
        case(
            "https://xn--mgbh0fb.invalid/",
            "https://مثال.invalid/",
            "xn--mgbh0fb.invalid",
            false,
        ),
        case("about:blank", "about:blank", "", false),
    ];
    let mut browser = Browser::start(&[]);
    for (url, display_text, host, is_insecure) in cases {
        let address = open(&mut browser, &url);
        assert_eq!(address["display_text"], json!(display_text), "{url}");
        assert_eq!(address["host"], json!(host), "{url}");
        assert_eq!(address["is_insecure"], json!(is_insecure), "{url}");
    }
}

fn case(
    url: &str,
    display_text: &str,
    host: &str,
    is_insecure: bool,
) -> (String, String, String, bool) {
    (url.into(), display_text.into(), host.into(), is_insecure)
}

/// The name before the `@` can look like the host of another site.
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_dialog_names_the_host_of_its_page_without_the_user_name() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let host = pages.url("").trim_start_matches("http://").to_owned();
    let url = format!("http://bank.com@{host}/page.html");
    let mut browser = Browser::start(std::slice::from_ref(&url));
    let tab = browser.active_tab();
    assert_eq!(tab["url"], json!(url), "the engine keeps the user name");

    browser.eval("setTimeout(() => alert('Hello'))");
    let state = browser.wait_for("the dialog", |state| !state["dialog"].is_null());
    assert_eq!(state["dialog"]["title"], json!(format!("{host} says")));
}
