use serde_json::json;

use crate::support::{Browser, Pages};

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_private_windows_suggestions_leave_the_profiles_cookies_out() {
    let pages = Pages::serve(&[
        (
            "/page.html",
            "<!doctype html><title>page</title><script>document.cookie = 'account=mine; path=/; max-age=3600'</script>",
        ),
        ("/suggest", "[\"\", []]"),
    ]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    std::fs::create_dir_all(profile.path().join("config")).expect("the config directory");
    let settings = json!({
        "firstRunComplete": true,
        "searchEngine": {
            "custom": [{
                "name": "Local",
                "url": pages.url("/search?q=%s"),
                "suggestionsUrl": pages.url("/suggest?q=%s"),
            }],
            "engine": "Local",
            "suggestions": true,
        },
    });
    std::fs::write(
        profile.path().join("config/Settings.json"),
        settings.to_string(),
    )
    .expect("the profile's settings");
    let mut browser = Browser::start_in_profile(&[pages.url("/page.html")], profile.path());
    browser.wait_for_eval("document.cookie", json!("account=mine"));
    let normal = browser.request(json!({ "op": "state" }))["window"].clone();

    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": "x" }));
    browser.wait_until("the normal window to ask the search engine", || {
        pages.request_for("/suggest?q=x").is_some()
    });
    assert_eq!(
        pages.request_for("/suggest?q=x").unwrap().cookies,
        "account=mine"
    );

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
    browser.request(json!({ "op": "type", "text": "y", "window": private }));
    browser.wait_until("the private window to ask the search engine", || {
        pages.request_for("/suggest?q=y").is_some()
    });
    assert_eq!(pages.request_for("/suggest?q=y").unwrap().cookies, "");
}
