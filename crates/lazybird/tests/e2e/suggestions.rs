use serde_json::json;

use crate::support::{Browser, Pages, extension_directory};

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

/// The extension suggests what the user typed, twice. It opens a page that names what it got.
const KEYWORD_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Keyword Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "keyword-test@lazybird.org" } },
  "omnibox": { "keyword": "notes" },
  "browser_action": { "default_title": "Keyword Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const badge = text => browser.browserAction.setBadgeText({ text });
browser.omnibox.setDefaultSuggestion({ description: "Search your notes" });
browser.omnibox.onInputStarted.addListener(() => badge("on"));
browser.omnibox.onInputCancelled.addListener(() => badge("off"));
browser.omnibox.onDeleteSuggestion.addListener(text => badge(text));
browser.omnibox.onInputChanged.addListener((text, suggest) => suggest([
  { content: `${text}-one`, description: "One", deletable: true },
  { content: `${text}-two`, description: "Two" },
]));
browser.omnibox.onInputEntered.addListener((text, disposition) => {
  const url = `page.html?${text}+${disposition}`;
  disposition === "currentTab" ? browser.tabs.update({ url }) : browser.tabs.create({ url });
});
badge("ready");"#,
    ),
    (
        "page.html",
        r#"<!doctype html><title>notes</title><script src="page.js"></script>"#,
    ),
    ("page.js", "document.title = location.search;"),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_gets_the_text_after_its_keyword() {
    let extension = extension_directory(KEYWORD_EXTENSION);
    let pages = Pages::serve(&[("/page.html", "<!doctype html><title>page</title>")]);
    let mut browser = Browser::start_with_extension(&[pages.url("/page.html")], extension.path());
    let wait_for_badge = |browser: &mut Browser, badge: &str| {
        browser.wait_for(&format!("the badge {badge}"), |state| {
            state["extensions"][0]["badge"] == badge
        })
    };
    let type_text = |browser: &mut Browser, text: &str| {
        browser.request(json!({ "op": "key", "keys": "secondary-l" }));
        browser.request(json!({ "op": "type", "text": text }));
    };
    let titles = |state: &serde_json::Value| -> Vec<String> {
        let rows = state["location_bar"]["suggestions"].as_array().unwrap();
        rows.iter()
            .map(|row| row["title"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let has_suggestions = |state: &serde_json::Value| {
        state["location_bar"]["suggestions"][1]["text"] == "notes mi-one"
            && titles(state).len() == 3
    };
    wait_for_badge(&mut browser, "ready");
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "page");

    type_text(&mut browser, "notes mi");
    let state = browser.wait_for("the suggestions", has_suggestions);
    assert_eq!(titles(&state), ["Search your notes", "One", "Two"]);
    wait_for_badge(&mut browser, "on");
    browser.request(json!({ "op": "key", "keys": "down shift-delete" }));
    wait_for_badge(&mut browser, "One");
    browser.wait_for("the suggestion to go", |state| {
        titles(state) == ["Search your notes", "Two"]
    });
    browser.request(json!({ "op": "key", "keys": "escape escape" }));
    wait_for_badge(&mut browser, "off");

    type_text(&mut browser, "notes milk");
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for("the typed text to reach the extension", |state| {
        state["tabs"][0]["title"] == "?milk+currentTab"
    });

    type_text(&mut browser, "notes mi");
    browser.wait_for("the suggestions", has_suggestions);
    browser.request(json!({ "op": "key", "keys": "down secondary-enter" }));
    browser.wait_for("the suggestion to reach the extension", |state| {
        state["tabs"][1]["title"] == "?mi-one+newForegroundTab"
    });

    browser.action("lazybird::NewTab");
    browser.wait_for("the new tab", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(3)
    });
    type_text(&mut browser, "notes new");
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for("the text from a new tab page", |state| {
        state["tabs"][2]["title"] == "?new+currentTab"
    });
}
