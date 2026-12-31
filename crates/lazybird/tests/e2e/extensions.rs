use serde_json::{Value, json};

use crate::support::{Browser, Frames, Pages, extension_directory};

/// The badge of the extension's button names the page of the tab.
const BADGE_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Badge Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "badge-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Badge Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const name = url => new URL(url).pathname.replace(/\W|html/g, '');
const badge = tab => tab.url && browser.browserAction.setBadgeText({ tabId: tab.id, text: name(tab.url) });
browser.tabs.query({}).then(tabs => tabs.forEach(badge));
browser.tabs.onUpdated.addListener((id, change, tab) => badge(tab));"#,
    ),
];

const ONE: &str = "<!doctype html><title>one</title>";
const TWO: &str = "<!doctype html><title>two</title>";

fn badge(state: &Value) -> &Value {
    &state["extensions"][0]["badge"]
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn each_window_shows_the_buttons_for_its_own_tab() {
    let extension = extension_directory(BADGE_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let first =
        browser.wait_for("the badge of the first page", |state| badge(state) == "one")["window"]
            .clone();

    browser.action("lazybird::NewWindow");
    let state = browser.wait_for("the new window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let second = state["windows"][1].clone();
    let two = pages.url("/two.html");
    browser.request(json!({ "op": "key", "keys": "secondary-l", "window": second }));
    browser.request(
        json!({ "op": "type", "text": two.trim_start_matches("http://"), "window": second }),
    );
    browser.request(json!({ "op": "key", "keys": "enter", "window": second }));
    browser.wait_for_in(&second, "the badge of the second page", |state| {
        badge(state) == "two"
    });

    let state = browser.request(json!({ "op": "state", "window": first }));
    assert_eq!(
        badge(&state),
        "one",
        "the first window shows its own tab: {:#}",
        state["extensions"]
    );
}

const ALERT_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Alert Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "alert-test@lazybird.org" } },
  "browser_action": { "default_title": "Alert Test", "default_popup": "popup.html" }
}"#,
    ),
    (
        "popup.html",
        r#"<!doctype html><body style="width: 200px; height: 100px">Popup<script src="popup.js"></script></body>"#,
    ),
    (
        "popup.js",
        "setTimeout(() => alert('Hello from the popup'), 100);",
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_dialog_of_an_extensions_popup_names_the_extension() {
    let extension = extension_directory(ALERT_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "alert-test@lazybird.org"
    });
    browser.request(json!({ "op": "extension_button", "extension": "alert-test@lazybird.org" }));
    let state = browser.wait_for("the popup's alert", |state| {
        state["popup_dialog"].is_object()
    });
    assert_eq!(
        state["popup_dialog"]["title"], "Alert Test says",
        "{:#}",
        state["popup_dialog"]
    );
}

const PAGE_ACTION_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Page Action Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "page-action-test@lazybird.org" } },
  "page_action": {
    "default_title": "Page Action Test",
    "default_popup": "popup.html",
    "show_matches": ["<all_urls>"]
  }
}"#,
    ),
    ALERT_EXTENSION[1],
    ALERT_EXTENSION[2],
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_with_only_a_page_action_has_a_button() {
    let extension = extension_directory(PAGE_ACTION_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["title"] == "Page Action Test"
    });
    browser
        .request(json!({ "op": "extension_button", "extension": "page-action-test@lazybird.org", "page_action": true }));
    browser.wait_for("the popup's alert", |state| {
        state["popup_dialog"].is_object()
    });
}

/// Each button tells of its own clicks in its title.
const TWO_BUTTONS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Two Buttons Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "two-buttons-test@lazybird.org" } },
  "browser_action": { "default_title": "browser action" },
  "page_action": { "default_title": "page action", "show_matches": ["<all_urls>"] },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.browserAction.onClicked.addListener(() => browser.browserAction.setTitle({ title: "browser action clicked" }));
browser.pageAction.onClicked.addListener(tab => browser.pageAction.setTitle({ tabId: tab.id, title: "page action clicked" }));"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_with_both_actions_has_two_buttons() {
    let extension = extension_directory(TWO_BUTTONS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let titles = |state: &Value| {
        [0, 1].map(|index| {
            state["extensions"][index]["title"]
                .as_str()
                .map(str::to_owned)
        })
    };
    let expect = |first: &str, second: &str| [Some(first.to_owned()), Some(second.to_owned())];
    browser.wait_for("the two buttons", |state| {
        titles(state) == expect("browser action", "page action")
    });
    let id = "two-buttons-test@lazybird.org";
    browser.request(json!({ "op": "extension_button", "extension": id, "page_action": true }));
    browser.wait_for("the click on the page action", |state| {
        titles(state) == expect("browser action", "page action clicked")
    });
    browser.request(json!({ "op": "extension_button", "extension": id }));
    browser.wait_for("the click on the browser action", |state| {
        titles(state) == expect("browser action clicked", "page action clicked")
    });
}

/// The title of the button says how it was clicked. The first click gives the button a popup.
const CLICK_DETAILS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Click Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "click-test@lazybird.org" } },
  "browser_action": { "default_title": "ready" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.browserAction.onClicked.addListener(async (tab, { button, modifiers }) => {
  await browser.browserAction.setPopup({ popup: "popup.html" });
  await browser.browserAction.setTitle({ title: `${button} ${modifiers.join()}` });
});"#,
    ),
    ("popup.html", "<!doctype html><title>popup</title>popup"),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_hears_how_its_button_was_clicked() {
    let extension = extension_directory(CLICK_DETAILS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let id = "click-test@lazybird.org";
    browser.wait_for("the button", |state| {
        state["extensions"][0]["title"] == "ready"
    });
    browser.request(
        json!({ "op": "extension_button", "extension": id, "modifiers": ["shift", "alt"] }),
    );
    browser.wait_for("the click with keys held", |state| {
        state["extensions"][0]["title"] == "0 Shift,Alt"
    });
    // The button has a popup by now, which a middle click does not open.
    browser.request(json!({ "op": "extension_button", "extension": id, "middle": true }));
    browser.wait_for("the middle click", |state| {
        state["extensions"][0]["title"] == "1"
    });
}

/// The badge says how many windows the extension sees, and then how many tabs each has.
const WINDOWS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Windows Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "windows-test@lazybird.org" } },
  "browser_action": { "default_title": "Windows Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"setInterval(() => browser.windows.getAll({ populate: true }).then(windows => browser.browserAction.setBadgeText({
  text: windows.length + ":" + windows.map(window => window.tabs.length).join(""),
})), 100);"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn extensions_see_the_tabs_in_their_windows() {
    let extension = extension_directory(WINDOWS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("one window with its tab", |state| badge(state) == "1:1");
    // A tab that the browser has not loaded yet, such as a restored tab that never showed, has no page for extensions.
    browser.action("lazybird::NewTab");
    browser.wait_for("one window with two tabs", |state| badge(state) == "1:2");

    browser.action("lazybird::NewWindow");
    let state = browser.wait_for("the new window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let second = state["windows"][1].clone();
    browser.wait_for_in(&second, "the second window with its tab", |state| {
        badge(state) == "2:21"
    });
}

/// A click on the button opens a tab before the clicked tab, moves the clicked tab to the front, opens a window with
/// the tab's page, moves the tab to the end of that window, and then says on the badge how many tabs each window has. A
/// second click closes the new window.
const ARRANGING_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Arranging Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "arranging-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Arranging Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"let opened;
let step = "";
const say = text => browser.browserAction.setBadgeText({ text });
const expect = (what, actual, expected) => {
  if (actual !== expected) throw new Error(what + " is " + actual);
};
browser.browserAction.onClicked.addListener(async tab => {
  try {
    if (opened) {
      step = "r";
      await browser.windows.remove(opened.id);
      const windows = await browser.windows.getAll();
      say("closed:" + windows.length);
      return;
    }
    step = "c";
    const created = await browser.tabs.create({ url: tab.url.replace("one", "two"), index: 0 });
    expect("the new tab's index", created.index, 0);
    step = "m";
    const [moved] = await browser.tabs.move(tab.id, { index: 0 });
    expect("the moved tab's index", moved.index, 0);
    step = "w";
    opened = await browser.windows.create({ url: tab.url });
    step = "M";
    await browser.tabs.move(tab.id, { windowId: opened.id, index: -1 });
    const windows = await browser.windows.getAll({ populate: true });
    say("done:" + windows.map(window => window.tabs.length).join(""));
  } catch (error) {
    // The badge shows a few letters only.
    say(step + "!" + String(error).replace(/^\w*Error: /, ""));
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn extensions_move_tabs_and_open_and_close_windows() {
    let extension = extension_directory(ARRANGING_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let state = browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "arranging-test@lazybird.org"
            && state["tabs"][0]["title"] == "one"
    });
    let first = state["window"].clone();
    let one = state["tabs"][0]["id"].clone();

    browser
        .request(json!({ "op": "extension_button", "extension": "arranging-test@lazybird.org" }));
    let state = browser.wait_for_in(&first, "the extension to finish", |state| {
        badge(state).as_str().is_some_and(|text| !text.is_empty())
    });
    assert_eq!(badge(&state), "done:12", "{:#}", state["extensions"]);
    let windows = state["windows"].as_array().expect("the windows").clone();
    assert_eq!(windows.len(), 2);
    let first_state = browser.wait_for_in(&first, "the new tab's page", |state| {
        state["tabs"][0]["title"] == "two"
    });
    assert_eq!(
        first_state["tabs"].as_array().map(Vec::len),
        Some(1),
        "the clicked tab left the window"
    );
    let second = windows[1].clone();
    let second_state = browser.wait_for_in(&second, "both tabs in the new window", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(2)
    });
    assert_eq!(second_state["tabs"][1]["id"], one, "the moved tab is last");

    browser.request(json!({ "op": "extension_button", "extension": "arranging-test@lazybird.org", "window": first }));
    let state = browser.wait_for_in(&first, "the new window to close", |state| {
        badge(state) == "closed:1"
    });
    assert_eq!(state["windows"], json!([first]));
}
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn extensions_see_no_page_in_an_unloaded_tab() {
    let extension = extension_directory(WINDOWS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("one window with its tab", |state| badge(state) == "1:1");
    browser.action("lazybird::NewTab");
    browser.wait_for("one window with two tabs", |state| badge(state) == "1:2");
    browser.action("lazybird::PreviousTab");
    browser.wait_for("the first tab to show", |state| {
        state["active_tab"] == state["tabs"][0]["id"]
    });
    browser.request(json!({ "op": "tab_menu" }));
    browser.request(json!({ "op": "menu", "item": "Unload Tab" }));
    browser.wait_for("the engine to discard the tab", |state| {
        state["tabs"][0]["unloaded"] == true
    });
    browser.wait_for("one window with the tab that has a page", |state| {
        badge(state) == "1:1"
    });
}

/// A click on the button opens a tab behind the clicked one, closes it again, and then says on the badge how many tabs
/// are left. The badge starts with the number of tabs that the extension saw as it started.
const CLOSING_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Closing Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "closing-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Closing Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const say = text => browser.browserAction.setBadgeText({ text });
browser.tabs.query({ currentWindow: true }).then(tabs => say("start:" + tabs.length));
browser.browserAction.onClicked.addListener(async tab => {
  try {
    const created = await browser.tabs.create({ url: tab.url.replace("one", "two"), active: false });
    say("open:" + (await browser.tabs.query({})).length);
    await browser.tabs.remove(created.id);
    say("closed:" + (await browser.tabs.query({})).length);
  } catch (error) {
    say("!" + error);
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_closes_a_tab() {
    let extension = extension_directory(CLOSING_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for(
        "the extension to see the tab of the first window",
        |state| badge(state) == "start:1" && state["tabs"][0]["title"] == "one",
    );
    browser.request(json!({ "op": "extension_button", "extension": "closing-test@lazybird.org" }));
    let state = browser.wait_for("the extension to close its tab", |state| {
        badge(state)
            .as_str()
            .is_some_and(|text| text.starts_with("closed") || text.starts_with('!'))
    });
    assert_eq!(badge(&state), "closed:1");
    browser.wait_for("the tab to leave the window", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(1)
    });
}

/// A click on the button opens two tabs behind the clicked one, and makes the last tab of the window its successor.
const SUCCESSOR_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Successor Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "successor-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Successor Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const say = text => browser.browserAction.setBadgeText({ text });
browser.browserAction.onClicked.addListener(async tab => {
  try {
    const url = tab.url.replace("one", "two");
    await browser.tabs.create({ url, active: false });
    await browser.tabs.create({ url, active: false });
    const tabs = await browser.tabs.query({});
    const last = tabs.reduce((a, b) => (a.index > b.index ? a : b));
    await browser.tabs.update(tab.id, { successorTabId: last.id });
    say("chosen:" + tabs.length);
  } catch (error) {
    say("!" + error);
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_tab_that_an_extension_chose_shows_when_the_active_tab_closes() {
    let extension = extension_directory(SUCCESSOR_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "successor-test@lazybird.org"
            && state["tabs"][0]["title"] == "one"
    });
    browser
        .request(json!({ "op": "extension_button", "extension": "successor-test@lazybird.org" }));
    let state = browser.wait_for("the extension to choose the last tab", |state| {
        badge(state).as_str().is_some_and(|text| !text.is_empty())
    });
    assert_eq!(badge(&state), "chosen:3");
    let last = state["tabs"][2]["id"].clone();
    assert_ne!(state["active_tab"], last);
    browser.action("lazybird::CloseTab");
    let state = browser.wait_for("the tab to close", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(2)
    });
    assert_eq!(state["active_tab"], last);
}

/// A click on the button puts text before the title of the window, and then the badge says whether
/// extensions see that title.
const TITLE_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Title Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "title-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Title Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.browserAction.onClicked.addListener(async tab => {
  let text;
  try {
    await browser.windows.update(tab.windowId, { titlePreface: "[Work] " });
    const { title } = await browser.windows.get(tab.windowId);
    text = title === "[Work] one" ? "same" : "!" + title;
  } catch (error) {
    text = "!" + error;
  }
  browser.browserAction.setBadgeText({ text });
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_puts_text_before_the_title_of_the_window() {
    let extension = extension_directory(TITLE_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "title-test@lazybird.org"
            && state["tabs"][0]["title"] == "one"
    });
    browser.request(json!({ "op": "extension_button", "extension": "title-test@lazybird.org" }));
    let state = browser.wait_for("the title of the window", |state| {
        badge(state).as_str().is_some_and(|text| !text.is_empty())
    });
    assert_eq!(badge(&state), "same");
}

/// A click on the button opens a window whose pages may close themselves, which they do. Then the badge says how many
/// windows are left.
const CLOSABLE_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Closable Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "closable-test@lazybird.org" } },
  "permissions": ["tabs", "<all_urls>"],
  "browser_action": { "default_title": "Closable Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const say = text => browser.browserAction.setBadgeText({ text });
let expected = 0;
browser.browserAction.onClicked.addListener(async tab => {
  try {
    const url = tab.url.replace("one", "close");
    const opened = await browser.windows.create({ url: [url, url], allowScriptsToClose: true });
    expected = opened.id;
  } catch (error) {
    say("!" + error);
  }
});
browser.windows.onRemoved.addListener(async id => {
  if (id === expected) say("left:" + (await browser.windows.getAll()).length);
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_page_closes_the_window_that_an_extension_lets_it_close() {
    let extension = extension_directory(CLOSABLE_EXTENSION);
    // The page has two entries of history, as window.close() always closes a tab that has only one.
    let closing = r#"<!doctype html><title>closing</title><script>
history.pushState(null, "", "?next");
setTimeout(() => window.close(), 100);
</script>"#;
    let pages = Pages::serve(&[("/one.html", ONE), ("/close.html", closing)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "closable-test@lazybird.org"
            && state["tabs"][0]["title"] == "one"
    });
    browser.request(json!({ "op": "extension_button", "extension": "closable-test@lazybird.org" }));
    let state = browser.wait_for("the pages to close their window", |state| {
        badge(state).as_str().is_some_and(|text| !text.is_empty())
    });
    assert_eq!(badge(&state), "left:1");
}

/// The badge always says whether the user was idle in the last 15 seconds, the shortest time that the API takes.
#[cfg(target_os = "macos")]
const IDLE_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Idle Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "idle-test@lazybird.org" } },
  "permissions": ["idle"],
  "browser_action": { "default_title": "Idle Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"setInterval(async () => {
  let text;
  try {
    text = await browser.idle.queryState(15);
  } catch (error) {
    text = "!" + error;
  }
  browser.browserAction.setBadgeText({ text });
}, 200);"#,
    ),
];

/// While someone uses the computer, this only checks that the extension sees them as active.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_hears_that_the_user_is_idle() {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    // SAFETY: The function takes plain numbers: the state of the login session, and any input event.
    let idle_seconds = || unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };

    let extension = extension_directory(IDLE_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    // The input can come at any time. So the state must agree with what the system says at that moment.
    browser.wait_for("the state of the user", |state| {
        let text = badge(state);
        let idle = idle_seconds();
        (text == "idle" && idle >= 15.) || (text == "active" && idle < 5.)
    });
}

/// The first click on the button opens three tabs behind the clicked one, and makes the second of them its successor and
/// the third the successor of the second. The next click closes the second, which leaves the third to the clicked tab.
const SUCCESSION_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Succession Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "succession-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Succession Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const say = text => browser.browserAction.setBadgeText({ text });
let second;
browser.browserAction.onClicked.addListener(async tab => {
  try {
    if (second) {
      await browser.tabs.remove(second);
      return say("closed");
    }
    const url = tab.url.replace("one", "two");
    // The tabs of a site unload together, so the last one is of another site.
    const other = url.replace("localhost", "127.0.0.1");
    for (const [i, page] of [url, url, other].entries())
      await browser.tabs.create({ url: page, active: false, index: i + 1 });
    const tabs = await browser.tabs.query({});
    const at = index => tabs.find(tab => tab.index === index).id;
    second = at(2);
    await browser.tabs.update(tab.id, { successorTabId: second });
    await browser.tabs.update(second, { successorTabId: at(3) });
    say("chosen");
  } catch (error) {
    say("!" + error);
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_unloaded_tab_that_an_extension_chose_shows_when_the_active_tab_closes() {
    let extension = extension_directory(SUCCESSION_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "succession-test@lazybird.org"
            && state["tabs"][0]["title"] == "one"
    });
    let click = json!({ "op": "extension_button", "extension": "succession-test@lazybird.org" });
    browser.request(click.clone());
    let state = browser.wait_for("the extension to choose the tabs", |state| {
        badge(state) == "chosen" && state["tabs"][3]["title"] == "two"
    });
    let last = state["tabs"][3]["id"].clone();

    browser.action("lazybird::PreviousTab");
    browser.wait_for("the last tab to show", |state| state["active_tab"] == last);
    browser.request(json!({ "op": "tab_menu" }));
    browser.request(json!({ "op": "menu", "item": "Unload Tab" }));
    browser.wait_for("the last tab to unload", |state| {
        state["tabs"][3]["unloaded"] == true
    });
    while browser.state()["active_tab"] != state["active_tab"] {
        browser.action("lazybird::PreviousTab");
    }

    browser.request(click);
    browser.wait_for("the extension to close the second tab", |state| {
        badge(state) == "closed" && state["tabs"].as_array().map(Vec::len) == Some(3)
    });
    browser.action("lazybird::CloseTab");
    let state = browser.wait_for("the first tab to close", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(2)
    });
    assert_eq!(state["active_tab"], last);
}

/// A click on the button unloads the other tabs, and then the badge says how many tabs the extension sees unloaded.
const DISCARDING_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Discarding Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "discarding-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Discarding Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const count = async () => browser.browserAction.setBadgeText({
  text: "off:" + (await browser.tabs.query({ discarded: true })).length,
});
browser.tabs.onUpdated.addListener((id, change) => "discarded" in change && count());
browser.browserAction.onClicked.addListener(async () => {
  try {
    const tabs = await browser.tabs.query({ active: false });
    await browser.tabs.discard(tabs.map(tab => tab.id));
    count();
  } catch (error) {
    browser.browserAction.setBadgeText({ text: "!" + error });
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_tab_that_an_extension_unloads_loads_again_when_it_shows() {
    let extension = extension_directory(DISCARDING_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(
        &[pages.url("/one.html"), pages.url("/two.html")],
        extension.path(),
    );
    // Only the last page loads at the start, and a tab that never loaded has nothing to unload.
    browser.wait_for("the last page", |state| {
        state["extensions"][0]["id"] == "discarding-test@lazybird.org"
            && state["tabs"][1]["title"] == "two"
    });
    browser.action("lazybird::NextTab");
    browser.wait_for("the first page", |state| state["tabs"][0]["title"] == "one");
    browser
        .request(json!({ "op": "extension_button", "extension": "discarding-test@lazybird.org" }));
    browser.wait_for("the other tab to unload", |state| badge(state) == "off:1");
    browser.action("lazybird::NextTab");
    browser.wait_for("the tab to load again", |state| badge(state) == "off:0");
    browser.wait_for_eval("document.title", json!("two"));
}

const DARK_POPUP_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Dark Popup",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "dark-popup@lazybird.org" } },
  "browser_action": { "default_title": "Dark Popup", "default_popup": "popup.html" }
}"#,
    ),
    (
        "popup.html",
        r#"<!doctype html><html style="background: rgb(32, 32, 32)"><body style="width: 200px; height: 100px">Dark</body></html>"#,
    ),
];

/// The popup shows the color of its page where the page has no frame, so it shows no white as it opens and closes.
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_engine_reports_the_color_of_a_popups_page() {
    let extension = extension_directory(DARK_POPUP_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "dark-popup@lazybird.org"
    });
    browser.request(json!({ "op": "extension_button", "extension": "dark-popup@lazybird.org" }));
    browser.wait_for("the popup's color", |state| {
        state["popup_background"] == "#202020"
    });
}

const NEW_TAB_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "New Tab Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "new-tab-test@lazybird.org" } },
  "browser_action": { "default_title": "New Tab Test" },
  "chrome_url_overrides": { "newtab": "tab.html" }
}"#,
    ),
    (
        "tab.html",
        "<!doctype html><title>Extension New Tab</title>",
    ),
];

fn active_tab(state: &Value) -> &Value {
    state["tabs"]
        .as_array()
        .and_then(|tabs| tabs.iter().find(|tab| tab["id"] == state["active_tab"]))
        .unwrap_or(&Value::Null)
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_new_tab_opens_the_new_tab_page_of_an_extension() {
    let extension = extension_directory(NEW_TAB_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "new-tab-test@lazybird.org"
    });

    browser.action("lazybird::NewTab");
    let state = browser.wait_for("the extension's new tab page", |state| {
        active_tab(state)["title"] == "Extension New Tab"
    });
    assert_eq!(
        state["location_bar"]["text"], "",
        "the location bar leaves out the page's address: {:#}",
        state["location_bar"]
    );

    browser.action("lazybird::NewPrivateWindow");
    let state = browser.wait_for("the private window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let private = state["windows"][1].clone();
    let state = browser.wait_for_in(&private, "the private window's new tab page", |state| {
        let tab = active_tab(state);
        tab["loading"] == false && tab["title"].as_str().is_some_and(|title| !title.is_empty())
    });
    let tab = active_tab(&state);
    assert_eq!(tab["url"], "about:newtab", "{tab:#}");
    assert_ne!(tab["title"], "Extension New Tab", "{tab:#}");
}

/// A click on the extension's button makes the first tab current, as an extension that lists tabs does.
const ACTIVATE_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Activate Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "activate-test@lazybird.org" } },
  "permissions": ["tabs"],
  "browser_action": { "default_title": "Activate Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.browserAction.onClicked.addListener(async () => {
  const [first] = await browser.tabs.query({ index: 0, currentWindow: true });
  await browser.tabs.update(first.id, { active: true });
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_makes_a_tab_current() {
    let extension = extension_directory(ACTIVATE_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let state = browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "activate-test@lazybird.org"
    });
    let first = state["active_tab"].clone();
    // Extensions see only the tabs that show a page. So the second tab opens as a user opens one.
    browser.action("lazybird::NewTab");
    let two = pages.url("/two.html");
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": two.trim_start_matches("http://") }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for("the second tab's page", |state| {
        state["active_tab"] != first
            && state["tabs"]
                .as_array()
                .is_some_and(|tabs| tabs.iter().any(|tab| tab["title"] == "two"))
    });

    browser.request(json!({ "op": "extension_button", "extension": "activate-test@lazybird.org" }));
    browser.wait_for("the first tab to show", |state| {
        state["active_tab"] == first
    });
}

/// The button toggles the sidebar. The sidebar's title says whether the engine counts the sidebar as open, which it
/// does only once the window shows the sidebar.
const SIDEBAR_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Sidebar Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "sidebar-test@lazybird.org" } },
  "browser_action": { "default_title": "Sidebar Test" },
  "sidebar_action": { "default_title": "Sidebar Test", "default_panel": "panel.html" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        "browser.browserAction.onClicked.addListener(() => browser.sidebarAction.toggle());",
    ),
    (
        "panel.html",
        r#"<!doctype html><title>panel</title><body>Panel<script src="panel.js"></script></body>"#,
    ),
    (
        "panel.js",
        r#"setInterval(() => browser.sidebarAction.isOpen({}).then(open => {
  document.title = open ? 'open' : 'closed';
}), 100);"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extensions_sidebar_opens_beside_the_page() {
    let extension = extension_directory(SIDEBAR_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    // The sidebar has a page host of its own only where the pages show in remote layers.
    let mut browser = Browser::start_with_extension_and_frames(
        &[pages.url("/one.html")],
        extension.path(),
        Frames::Remote,
    );
    browser.wait_for("the extension's sidebar", |state| {
        state["extension_sidebars"][0] == "sidebar-test@lazybird.org"
    });

    browser.request(json!({ "op": "extension_button", "extension": "sidebar-test@lazybird.org" }));
    let state = browser.wait_for("the sidebar to show", |state| {
        state["extension_sidebar"]["extension"] == "sidebar-test@lazybird.org"
            && state["extension_sidebar"]["size"].is_array()
    });
    assert_eq!(state["extension_sidebar"]["name"], "Sidebar Test");
    let sidebar = state["extension_sidebar"]["tab"].clone();
    browser.wait_for_eval_in(&sidebar, "document.title", json!("open"));
    browser.wait_for_eval_in(&sidebar, "String(innerWidth)", json!(320));

    browser.request(json!({ "op": "extension_button", "extension": "sidebar-test@lazybird.org" }));
    browser.wait_for("the sidebar to close", |state| {
        state["extension_sidebar"].is_null()
    });
}

/// The badge names the commands that got a key.
const SHORTCUTS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Shortcuts Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "shortcuts-test@lazybird.org" } },
  "browser_action": { "default_title": "Shortcuts Test" },
  "commands": {
    "free": { "suggested_key": { "default": "Ctrl+Shift+Y" }, "description": "Free" },
    "taken": { "suggested_key": { "default": "Ctrl+T" }, "description": "Taken" }
  },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.commands.getAll().then(commands => browser.browserAction.setBadgeText({
  text: commands.filter(command => command.shortcut).map(command => command.name).sort().join() || 'none',
}));"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_does_not_get_a_shortcut_of_the_browser() {
    let extension = extension_directory(SHORTCUTS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let state = browser.wait_for("the shortcuts of the extension", |state| {
        badge(state).as_str().is_some_and(|badge| !badge.is_empty())
    });
    assert_eq!(badge(&state), "free");
}

/// A click on the button asks for a permission, and soon the extension stops, which leaves nobody to answer.
const WITHDRAWN_PROMPT_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Prompt Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "prompt-test@lazybird.org" } },
  "browser_action": { "default_title": "Prompt Test" },
  "optional_permissions": ["bookmarks", "history"],
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.browserAction.onClicked.addListener(() => {
  browser.permissions.request({ permissions: ["history"] });
  setTimeout(() => browser.runtime.reload(), 1000);
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_permission_prompt_goes_with_the_extension_that_asked() {
    let extension = extension_directory(WITHDRAWN_PROMPT_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "prompt-test@lazybird.org"
    });
    browser.request(json!({ "op": "extension_button", "extension": "prompt-test@lazybird.org" }));
    browser.wait_for("the prompt", |state| {
        state["extension_prompt"]
            .as_str()
            .is_some_and(|title| title.contains("Prompt Test"))
    });
    browser.wait_for("the prompt to close", |state| {
        state["extension_prompt"].is_null()
    });
}

/// Each word on the badge is a step that worked, and an error shows in its place.
const PLACES_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Places Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "places-test@lazybird.org" } },
  "browser_action": { "default_title": "Places Test" },
  "permissions": ["bookmarks", "history"],
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const say = text => browser.browserAction.setTitle({ title: text });
const events = [];
browser.bookmarks.onCreated.addListener((id, item) => events.push("created " + item.title));
browser.history.onVisitRemoved.addListener(removed => events.push("removed " + removed.urls.length));
browser.browserAction.onClicked.addListener(async () => {
  try {
    const visited = await browser.history.search({ text: "one" });
    await browser.history.addUrl({ url: "https://added.example/" });
    const added = await browser.history.search({ text: "added.example" });
    await browser.history.deleteUrl({ url: "https://added.example/" });
    const left = await browser.history.search({ text: "added.example" });
    const folder = await browser.bookmarks.create({ title: "Folder" });
    await browser.bookmarks.create({ parentId: folder.id, title: "Inside", url: "https://inside.example/" });
    const found = await browser.bookmarks.search("Inside");
    say([visited.length, added.length, left.length, found.length, ...events].join());
  } catch (error) {
    say("failed: " + error);
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn extensions_read_and_change_the_history_and_the_bookmarks() {
    let extension = extension_directory(PLACES_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "places-test@lazybird.org"
    });
    browser.request(json!({ "op": "extension_button", "extension": "places-test@lazybird.org" }));
    let state = browser.wait_for("the extension to finish", |state| {
        state["extensions"][0]["title"]
            .as_str()
            .is_some_and(|title| title != "Places Test")
    });
    assert_eq!(
        state["extensions"][0]["title"],
        "1,1,0,1,removed 1,created Folder,created Inside"
    );

    // The browser has the bookmarks too, not only the extension.
    browser.action("lazybird::ShowBookmarks");
    browser.wait_for_eval(
        "[...document.querySelectorAll('.row .title')].map(title => title.textContent).join()",
        json!("Folder"),
    );
}

/// A click stores a value on the tab. When another tab closes, the extension reopens it, and its title gives the page
/// and the value that came back with the tab.
const SESSIONS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Sessions Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "sessions-test@lazybird.org" } },
  "browser_action": { "default_title": "Sessions Test" },
  "permissions": ["sessions", "tabs"],
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const say = text => browser.browserAction.setTitle({ title: text });
let reopening = false;
browser.browserAction.onClicked.addListener(async tab => {
  await browser.sessions.setTabValue(tab.id, "note", "kept");
  say("stored");
});
browser.sessions.onChanged.addListener(async () => {
  if (reopening) return;
  reopening = true;
  try {
    const [closed] = await browser.sessions.getRecentlyClosed();
    const { tab } = await browser.sessions.restore(closed.tab.sessionId);
    const value = await browser.sessions.getTabValue(tab.id, "note");
    say([new URL(closed.tab.url).pathname, value].join());
  } catch (error) {
    say("failed: " + error);
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_reopens_a_closed_tab_with_what_it_stored_there() {
    let extension = extension_directory(SESSIONS_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(
        &[pages.url("/one.html"), pages.url("/two.html")],
        extension.path(),
    );
    browser.wait_for("the extension's button", |state| {
        state["extensions"][0]["id"] == "sessions-test@lazybird.org"
    });
    let before = browser.state();
    let path = if before["active_tab"] == before["tabs"][0]["id"] {
        "/one.html"
    } else {
        "/two.html"
    };
    browser.request(json!({ "op": "extension_button", "extension": "sessions-test@lazybird.org" }));
    browser.wait_for("the stored value", |state| {
        state["extensions"][0]["title"] == "stored"
    });
    browser.action("lazybird::CloseTab");
    let state = browser.wait_for("the extension to reopen the tab", |state| {
        state["extensions"][0]["title"]
            .as_str()
            .is_some_and(|title| title.contains(',') || title.starts_with("failed"))
    });
    assert_eq!(
        state["extensions"][0]["title"],
        json!(format!("{path},kept"))
    );
    assert_eq!(state["tabs"].as_array().map(Vec::len), Some(2));
}

/// A click on the button opens a window, closes it, reopens it and closes it again, and then forgets it. Then it opens a
/// tab, which the user closes, and forgets that. The title says what the extension saw.
const FORGETTING_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Forgetting Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "forgetting-test@lazybird.org" } },
  "browser_action": { "default_title": "ready" },
  "permissions": ["sessions", "tabs"],
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const loaded = async (id, title) => {
  while ((await browser.tabs.get(id)).title !== title) await new Promise(done => setTimeout(done, 50));
};
const closed = async count => {
  for (;;) {
    const sessions = await browser.sessions.getRecentlyClosed();
    if (sessions.length === count) return sessions[0];
    await new Promise(done => setTimeout(done, 50));
  }
};
browser.browserAction.onClicked.addListener(async tab => {
  const seen = [];
  const say = (...words) => {
    seen.push(...words);
    browser.browserAction.setTitle({ title: seen.join(" ") });
  };
  try {
    const url = tab.url.replace("one", "two");
    let window = await browser.windows.create({ url });
    await loaded(window.tabs[0].id, "two");
    await browser.sessions.setWindowValue(window.id, "note", "kept");
    await browser.windows.remove(window.id);
    let session = await closed(1);
    say(session.window.tabs.map(tab => tab.title).join());
    ({ window } = await browser.sessions.restore(session.window.sessionId));
    say((await browser.tabs.query({ windowId: window.id })).length);
    say(await browser.sessions.getWindowValue(window.id, "note"));
    await closed(0);
    await browser.windows.remove(window.id);
    session = await closed(1);
    await browser.sessions.forgetClosedWindow(session.window.sessionId);
    await closed(0);

    const second = await browser.tabs.create({ url, windowId: tab.windowId });
    await loaded(second.id, "two");
    say("waiting");
    session = await closed(1);
    say(session.tab.title, session.tab.windowId === tab.windowId);
    await browser.sessions.forgetClosedTab(tab.windowId, session.tab.sessionId);
    await closed(0);
    say("forgotten");
  } catch (error) {
    say("failed: " + error);
  }
});"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_reopens_and_forgets_closed_windows_and_tabs() {
    let extension = extension_directory(FORGETTING_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE), ("/two.html", TWO)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    browser.wait_for("the page and the button", |state| {
        state["tabs"][0]["title"] == "one" && state["extensions"][0]["title"] == "ready"
    });
    browser
        .request(json!({ "op": "extension_button", "extension": "forgetting-test@lazybird.org" }));
    let title_has = |state: &Value, words: &[&str]| {
        state["extensions"][0]["title"]
            .as_str()
            .is_some_and(|title| words.iter().any(|word| title.contains(word)))
    };
    browser.wait_for("the tab to close", |state| {
        title_has(state, &["waiting", "failed"])
    });
    browser.action("lazybird::CloseTab");
    let state = browser.wait_for("the extension to finish", |state| {
        title_has(state, &["forgotten", "failed"])
    });
    assert_eq!(
        state["extensions"][0]["title"],
        "two 1 kept waiting two true forgotten"
    );
}

/// The first click on the button colors every window, and the second one takes the colors back.
const THEME_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Theme Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "theme-test@lazybird.org" } },
  "permissions": ["theme"],
  "browser_action": { "default_title": "Theme Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"let colored = false;
browser.browserAction.onClicked.addListener(async () => {
  colored = !colored;
  if (colored) await browser.theme.update({ colors: { frame: "navy", toolbar: [128, 0, 0] } });
  else await browser.theme.reset();
});
browser.browserAction.setBadgeText({ text: "ready" });"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_colors_the_windows_until_it_resets_them() {
    let extension = extension_directory(THEME_EXTENSION);
    let pages = Pages::serve(&[("/one.html", ONE)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/one.html")], extension.path());
    let own =
        browser.wait_for("the extension", |state| badge(state) == "ready")["bar_colors"].clone();
    let click = json!({ "op": "extension_button", "extension": "theme-test@lazybird.org" });
    let colored = json!({ "toolbar": "#800000", "tabs": "#000080" });

    browser.request(click.clone());
    browser.wait_for("the extension's colors", |state| {
        state["bar_colors"] == colored
    });
    browser.request(click);
    browser.wait_for("the window's own colors", |state| {
        state["bar_colors"] == own
    });
}
