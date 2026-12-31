use serde_json::json;

use crate::support::{Browser, Pages, extension_directory};

const TEXT: &str = r#"<!doctype html><title>text</title>
<p style="font-size: 32px"><span id=words>some words to link to</span></p>
<script>
function selectWords() {
  const range = document.createRange();
  range.selectNodeContents(document.getElementById('words'));
  getSelection().removeAllRanges();
  getSelection().addRange(range);
  return 'selected';
}
</script>"#;

/// Two seconds of silence, made in the page, so that the element has a length and a speed.
const AUDIO: &str = r#"<!doctype html><title>audio</title>
<audio id=audio controls style="width: 300px; height: 60px"></audio>
<script>
const samples = 16000;
const wav = new DataView(new ArrayBuffer(44 + samples));
const text = (offset, string) => [...string].forEach((c, i) => wav.setUint8(offset + i, c.charCodeAt(0)));
text(0, 'RIFF'); wav.setUint32(4, 36 + samples, true); text(8, 'WAVEfmt ');
wav.setUint32(16, 16, true); wav.setUint16(20, 1, true); wav.setUint16(22, 1, true);
wav.setUint32(24, 8000, true); wav.setUint32(28, 8000, true); wav.setUint16(32, 1, true); wav.setUint16(34, 8, true);
text(36, 'data'); wav.setUint32(40, samples, true);
for (let i = 0; i < samples; i++) wav.setUint8(44 + i, 128);
const audio = document.getElementById('audio');
audio.onloadedmetadata = () => document.title = 'loaded';
audio.src = URL.createObjectURL(new Blob([wav], { type: 'audio/wav' }));
</script>"#;

/// AppKit finds the language before it checks the spelling, and a single word is too short to tell. So the field holds
/// a sentence.
#[cfg(target_os = "macos")]
const MISSPELLED: &str = r#"<!doctype html><title>misspelled</title>
<textarea id=field rows=1 style="font-size: 32px; width: 600px">speling is wrong</textarea>"#;

fn menu_has(state: &serde_json::Value, item: &str) -> bool {
    state["menu"]
        .as_array()
        .is_some_and(|items| items.contains(&json!(item)))
}

#[cfg(target_os = "macos")]
fn clipboard_text() -> String {
    let output = std::process::Command::new("pbpaste")
        .output()
        .expect("pbpaste runs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session, and replaces the clipboard"]
fn selected_text_copies_as_a_link_to_its_highlight() {
    let pages = Pages::serve(&[("/text.html", TEXT)]);
    let mut browser = Browser::start(&[pages.url("/text.html")]);
    browser.wait_for_eval("selectWords()", json!("selected"));
    // The engine links to the selection only when the click is on the selected text.
    let words = browser.page_rect("#words").center();
    browser.mouse("click", words, json!({ "button": "right" }));
    browser.wait_for("the menu", |state| {
        menu_has(state, "Copy Link to Highlight")
    });
    browser.request(json!({ "op": "menu", "item": "Copy Link to Highlight" }));

    let started = std::time::Instant::now();
    loop {
        let text = clipboard_text();
        if text.contains("#:~:text=") {
            assert!(text.starts_with(&pages.url("/text.html")), "{text}");
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "the clipboard holds {text:?}, not a link to the highlight"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn selected_white_space_can_be_copied() {
    let page = TEXT.replace(
        "<span id=words>some words to link to",
        "<span id=words style='white-space: pre'>          ",
    );
    let pages = Pages::serve(&[("/text.html", &page)]);
    let mut browser = Browser::start(&[pages.url("/text.html")]);
    browser.wait_for_eval("selectWords()", json!("selected"));
    let space = browser.page_rect("#words").center();
    browser.mouse("click", space, json!({ "button": "right" }));
    let state = browser.wait_for("the menu", |state| state["menu"].is_array());
    assert!(menu_has(&state, "Copy"), "{:#}", state["menu"]);
    assert!(!menu_has(&state, "Reload"), "{:#}", state["menu"]);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_menu_of_a_link_has_items_for_its_selected_text() {
    let page = TEXT.replace(
        "some words to link to",
        "<a href='#there'>some words to link to</a>",
    );
    let pages = Pages::serve(&[("/text.html", &page)]);
    let mut browser = Browser::start(&[pages.url("/text.html")]);
    let words = browser.page_rect("#words").center();
    browser.wait_for_eval("selectWords()", json!("selected"));
    browser.mouse("click", words, json!({ "button": "right" }));
    let state = browser.wait_for("the menu", |state| state["menu"].is_array());
    assert!(menu_has(&state, "Copy Link"), "{:#}", state["menu"]);
    assert!(menu_has(&state, "Copy"), "{:#}", state["menu"]);
}

/// Ladybird keeps the characters of a short string inside the string itself, not in memory that stays in place when
/// the menu moves.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_menu_names_a_short_word_to_look_up() {
    let page = TEXT.replace("some words to link to", "heron");
    let pages = Pages::serve(&[("/text.html", &page)]);
    let mut browser = Browser::start(&[pages.url("/text.html")]);
    browser.wait_for_eval("selectWords()", json!("selected"));
    let word = browser.page_rect("#words").center();
    browser.mouse("click", word, json!({ "button": "right" }));
    let state = browser.wait_for("the menu", |state| state["menu"].is_array());
    assert!(menu_has(&state, "Look Up “heron”"), "{:#}", state["menu"]);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_guess_of_the_system_spell_checker_replaces_a_misspelled_word() {
    let pages = Pages::serve(&[("/misspelled.html", MISSPELLED)]);
    let mut browser = Browser::start(&[pages.url("/misspelled.html")]);
    let field = browser.page_rect("#field");
    let word = (field.x + 40., field.y + field.height / 2.);
    // The engine skips the word that holds the caret, as the user can still be typing it. So the click that focuses
    // the field puts the caret after the word.
    let after_word = (field.x + field.width - 20., word.1);
    browser.mouse("click", after_word, json!({}));
    // The engine marks the word only once the spell checker answers, which can be after the first right click.
    let guess = "spelling";
    let started = std::time::Instant::now();
    loop {
        browser.mouse("click", word, json!({ "button": "right" }));
        let state = browser.wait_for("the menu", |state| state["menu"].is_array());
        if menu_has(&state, guess) {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "the menu has no {guess}: {:#}",
            state["menu"]
        );
        browser.request(json!({ "op": "key", "keys": "escape" }));
    }
    browser.request(json!({ "op": "menu", "item": guess }));
    browser.wait_for_eval(
        "document.getElementById('field').value",
        json!("spelling is wrong"),
    );
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_media_menu_changes_the_speed() {
    let pages = Pages::serve(&[("/audio.html", AUDIO)]);
    let mut browser = Browser::start(&[pages.url("/audio.html")]);
    browser.wait_for("the audio", |state| state["tabs"][0]["title"] == "loaded");
    let audio = browser.page_rect("#audio").center();
    browser.mouse("click", audio, json!({ "button": "right" }));
    browser.wait_for("the media menu", |state| menu_has(state, "Speed > 1.5×"));
    browser.request(json!({ "op": "menu", "item": "Speed > 1.5×" }));
    browser.wait_for_eval(
        "'rate ' + document.getElementById('audio').playbackRate",
        json!("rate 1.5"),
    );
}

const LINKS: &str = r#"<!doctype html><title>links</title>
<p style="font-size: 32px"><a id=page href=/second.html>Second page</a> <a id=file href=/notes.txt>Notes</a></p>"#;

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_links_menu_opens_it_in_a_background_tab() {
    let pages = Pages::serve(&[
        ("/links.html", LINKS),
        ("/second.html", "<!doctype html><title>second</title>"),
    ]);
    let mut browser = Browser::start(&[pages.url("/links.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "links");
    let link = browser.page_rect("#page").center();
    browser.mouse("click", link, json!({ "button": "right" }));
    browser.wait_for("the link's menu", |state| {
        menu_has(state, "Open Link in New Tab")
    });
    browser.request(json!({ "op": "menu", "item": "Open Link in New Tab" }));
    let state = browser.wait_for("the link's page in a new tab", |state| {
        state["tabs"][1]["title"] == "second"
    });
    assert_eq!(
        state["active_tab"], state["tabs"][0]["id"],
        "the page with the link stays active: {state:#}"
    );
    browser.quit();
}

fn open_link_in_window(item: &str, private: bool) {
    let pages = Pages::serve(&[
        ("/links.html", LINKS),
        ("/second.html", "<!doctype html><title>second</title>"),
    ]);
    let mut browser = Browser::start(&[pages.url("/links.html")]);
    let state = browser.wait_for("the page", |state| state["tabs"][0]["title"] == "links");
    let first = state["windows"][0].clone();
    let link = browser.page_rect("#page").center();
    browser.mouse("click", link, json!({ "button": "right" }));
    browser.wait_for("the link's menu", |state| menu_has(state, item));
    browser.request(json!({ "op": "menu", "item": item }));
    let state = browser.wait_for_in(&first, "a second window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let second = state["windows"]
        .as_array()
        .expect("the windows")
        .iter()
        .find(|window| **window != first)
        .expect("the new window")
        .clone();
    let state = browser.wait_for_in(&second, "the link's page in the new window", |state| {
        state["tabs"][0]["title"] == "second"
    });
    assert_eq!(state["private"], private, "{state:#}");
    assert_eq!(state["tabs"].as_array().map(Vec::len), Some(1), "{state:#}");
    let state = browser.request(json!({ "op": "state", "window": first }));
    assert_eq!(
        state["tabs"].as_array().map(Vec::len),
        Some(1),
        "the page with the link keeps its window to itself: {state:#}"
    );
    browser.quit();
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_links_menu_opens_it_in_a_new_window() {
    open_link_in_window("Open Link in New Window", false);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_links_menu_opens_it_in_a_private_window() {
    open_link_in_window("Open Link in Private Window", true);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_links_menu_downloads_the_linked_file() {
    let pages = Pages::serve(&[("/links.html", LINKS), ("/notes.txt", "notes")]);
    let mut browser = Browser::start(&[pages.url("/links.html")]);
    std::fs::create_dir_all(browser.home().join("Downloads")).unwrap();
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "links");
    let link = browser.page_rect("#file").center();
    browser.mouse("click", link, json!({ "button": "right" }));
    browser.wait_for("the link's menu", |state| {
        menu_has(state, "Download Linked File")
    });
    browser.request(json!({ "op": "menu", "item": "Download Linked File" }));
    browser.wait_for("the download to finish", |state| {
        state["downloads"].as_array().is_some_and(|downloads| {
            downloads.iter().any(|download| {
                download["status"] == "Completed"
                    && download["path"]
                        .as_str()
                        .is_some_and(|path| path.ends_with("notes.txt"))
            })
        })
    });
    browser.quit();
}

const MENU_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Menu Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "menu-test@lazybird.org" } },
  "permissions": ["menus", "<all_urls>"],
  "background": { "scripts": ["background.js"] },
  "content_scripts": [{ "matches": ["<all_urls>"], "js": ["content.js"] }]
}"#,
    ),
    (
        "background.js",
        r#"browser.menus.create({ id: "first", title: "First Item", contexts: ["all"] });
browser.menus.create({ id: "second", title: "Second Item", contexts: ["all"] });
browser.menus.onClicked.addListener((info, tab) => browser.tabs.sendMessage(tab.id, "clicked " + info.menuItemId));"#,
    ),
    (
        "content.js",
        r#"browser.runtime.onMessage.addListener(message => { document.title = message; });"#,
    ),
];

/// Opens the menu again until it has one of the items. The extension adds its items once its background page runs, which can be after the page loads.
fn open_menu_with(browser: &mut Browser, position: (f64, f64), any_of: &[&str]) {
    let started = std::time::Instant::now();
    loop {
        browser.mouse("click", position, json!({ "button": "right" }));
        let state = browser.wait_for("the menu", |state| state["menu"].is_array());
        if any_of.iter().any(|item| menu_has(&state, item)) {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "the menu has none of {any_of:?}: {:#}",
            state["menu"]
        );
        browser.request(json!({ "op": "key", "keys": "escape" }));
    }
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_items_of_an_extension_reach_it() {
    let extension = extension_directory(MENU_EXTENSION);
    let pages = Pages::serve(&[("/text.html", TEXT)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/text.html")], extension.path());
    let words = browser.page_rect("#words").center();
    let item = "Menu Test > Second Item";
    open_menu_with(&mut browser, words, &[item]);
    browser.request(json!({ "op": "menu", "item": item }));
    browser.wait_for("the extension to get the click", |state| {
        state["tabs"][0]["title"] == "clicked second"
    });
}

/// The item gets its last title only after the menu shows. The title of the page says when the menu closed. The badge of
/// the extension's button says how far the extension got, which a failure of the test shows.
const REFRESHING_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Refresh Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "refresh-test@lazybird.org" } },
  "permissions": ["menus", "<all_urls>"],
  "browser_action": { "default_title": "Refresh Test" },
  "background": { "scripts": ["background.js"] },
  "content_scripts": [{ "matches": ["<all_urls>"], "js": ["content.js"] }]
}"#,
    ),
    (
        "background.js",
        r#"browser.menus.create({ id: "item", title: "First Title", contexts: ["all"] });
let shownTab;
const report = text => browser.browserAction.setBadgeText({ text });
browser.menus.onShown.addListener(async (info, tab) => {
  try {
    report("shown");
    shownTab = tab.id;
    await browser.menus.update("item", { title: "Title While Open" });
    report("updated");
    await browser.menus.refresh();
    report("refreshed");
  } catch (error) {
    report(String(error));
  }
});
browser.menus.onHidden.addListener(() => browser.tabs.sendMessage(shownTab, "hidden"));"#,
    ),
    (
        "content.js",
        r#"browser.runtime.onMessage.addListener(message => { document.title = message; });"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_changes_the_open_menu_and_hears_that_it_closed() {
    let extension = extension_directory(REFRESHING_EXTENSION);
    let pages = Pages::serve(&[("/text.html", TEXT)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/text.html")], extension.path());
    let words = browser.page_rect("#words").center();
    // The extension changes the title only once a menu shows, so the first menu that has the item opened with the first
    // title. The change can come before the test sees that title.
    open_menu_with(&mut browser, words, &["First Title", "Title While Open"]);
    let state = browser.wait_for("the new title in the open menu", |state| {
        menu_has(state, "Title While Open")
    });
    assert!(!menu_has(&state, "First Title"), "{:#}", state["menu"]);
    assert_eq!(state["tabs"][0]["title"], "text", "the menu is still open");
    browser.request(json!({ "op": "menu", "item": "Title While Open" }));
    browser.wait_for("the extension to hear that the menu closed", |state| {
        state["tabs"][0]["title"] == "hidden"
    });
}

/// The badge of the extension's button names the item that was clicked, or says that the click named a bookmark.
const BROWSER_MENUS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Places Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "places-test@lazybird.org" } },
  "permissions": ["menus", "bookmarks", "<all_urls>"],
  "browser_action": { "default_title": "Places Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.menus.create({ id: "tab", title: "Item of a Tab", contexts: ["tab"] });
browser.menus.create({ id: "button", title: "Item of the Button", contexts: ["browser_action"] });
browser.menus.create({ id: "both", title: "Item for Both", contexts: ["browser_action", "tools_menu"] });
browser.menus.create({ id: "tools", title: "Tool Group", contexts: ["tools_menu"] });
browser.menus.create({ id: "tool", parentId: "tools", title: "First Tool", contexts: ["tools_menu"] });
browser.menus.create({ id: "other", title: "Old Name", contexts: ["tools_menu"] });
browser.menus.onShown.addListener(async () => {
  await browser.menus.update("other", { title: "Second Tool" });
  browser.menus.refresh();
});
browser.menus.create({ id: "bookmark", title: "Item of a Bookmark", contexts: ["bookmark"] });
browser.menus.onClicked.addListener(info =>
  browser.browserAction.setBadgeText({ text: info.bookmarkId ? "named" : info.menuItemId }));
browser.browserAction.setBadgeText({ text: "ready" });"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_adds_items_to_the_menus_of_a_tab_a_button_and_a_bookmark() {
    let extension = extension_directory(BROWSER_MENUS_EXTENSION);
    let pages = Pages::serve(&[("/text.html", TEXT)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/text.html")], extension.path());
    let wait_for_badge = |browser: &mut Browser, badge: &str| {
        browser.wait_for(&format!("the badge {badge}"), |state| {
            state["extensions"][0]["badge"] == badge
        });
    };
    let choose = |browser: &mut Browser, item: &str| {
        let state = browser.wait_for(&format!("the item {item}"), |state| menu_has(state, item));
        let items = state["menu"].as_array().expect("the menu").iter();
        let of_extension = items.filter(|label| label.as_str().unwrap().starts_with("Item of"));
        assert_eq!(of_extension.count(), 1, "{:#}", state["menu"]);
        browser.request(json!({ "op": "menu", "item": item }));
    };
    wait_for_badge(&mut browser, "ready");

    browser.request(json!({ "op": "tab_menu" }));
    choose(&mut browser, "Item of a Tab");
    wait_for_badge(&mut browser, "tab");

    browser.request(json!({
        "op": "extension_button", "extension": "places-test@lazybird.org", "menu": true
    }));
    choose(&mut browser, "Item of the Button");
    wait_for_badge(&mut browser, "button");

    // Ladybird makes the items of the button and those of the Tools menu in separate menus.
    for (item, badge) in [
        ("Second Tool", "other"),
        ("Tool Group > First Tool", "tool"),
        ("Item for Both", "both"),
    ] {
        browser.request(json!({
            "op": "extension_button", "extension": "places-test@lazybird.org", "menu": true
        }));
        let state = browser.wait_for("the tools of the extension", |state| {
            menu_has(state, "Second Tool")
        });
        let labels: Vec<_> = state["menu"].as_array().expect("the menu").iter().collect();
        assert_eq!(
            labels[labels.len() - 4..],
            [
                "Item of the Button",
                "Item for Both",
                "Tool Group > First Tool",
                "Second Tool"
            ],
            "{:#}",
            state["menu"]
        );
        browser.request(json!({ "op": "menu", "item": item }));
        wait_for_badge(&mut browser, badge);
    }

    browser.request(json!({ "op": "key", "keys": "secondary-d" }));
    browser.action("lazybird::ShowBookmarks");
    browser.wait_for_eval(
        "document.querySelector('.row .title')?.textContent ?? ''",
        json!("text"),
    );
    let row = browser.page_rect(".row .title").center();
    browser.mouse("click", row, json!({ "button": "right" }));
    choose(&mut browser, "Item of a Bookmark");
    wait_for_badge(&mut browser, "named");
}

/// The extension has no button. Its tool opens a page.
const TOOLS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Tools Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "tools-test@lazybird.org" } },
  "permissions": ["menus", "tabs", "<all_urls>"],
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.menus.create({ id: "page", title: "Item of a Page", contexts: ["all"] });
browser.tabs.onUpdated.addListener((id, change, tab) => {
  if (tab.title !== "second") return;
  browser.menus.create({ id: "tool", title: "Only Tool", contexts: ["tools_menu"] },
    () => browser.tabs.executeScript(id, { code: "document.title = 'has tool'" }));
});
browser.menus.onClicked.addListener(info => browser.tabs.create({ url: `page.html?${info.menuItemId}` }));"#,
    ),
    ("page.html", r#"<!doctype html><title>tool page</title>"#),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_without_a_button_shows_its_tools_in_the_panel() {
    let extension = extension_directory(TOOLS_EXTENSION);
    let other = extension_directory(BROWSER_MENUS_EXTENSION);
    let pages = Pages::serve(&[("/text.html", TEXT)]);
    let mut browser = Browser::start_with_extensions(
        &[pages.url("/text.html")],
        [extension.path(), other.path()],
    );
    let has_row = |state: &serde_json::Value| {
        let mut rows = state["extensions"].as_array().expect("the rows").iter();
        rows.any(|row| row["id"] == "tools-test@lazybird.org")
    };
    let state = browser.wait_for("the page and the other extension", |state| {
        state["tabs"][0]["title"] == "text" && state["extensions"][0]["badge"] == "ready"
    });
    assert!(!has_row(&state), "it has no tool yet");
    // The engine does not tell of the new item by itself.
    browser.eval("document.title = 'second'");
    browser.wait_for("the tool to exist", |state| {
        state["tabs"][0]["title"] == "has tool"
    });
    browser.request(json!({ "op": "extensions_panel" }));
    browser.wait_for("the row of the extension", has_row);
    browser.request(json!({
        "op": "extension_button", "extension": "tools-test@lazybird.org", "menu": true
    }));
    let state = browser.wait_for("the tool", |state| menu_has(state, "Only Tool"));
    assert!(
        !menu_has(&state, "Item for Both") && !menu_has(&state, "Old Name"),
        "{:#}",
        state["menu"]
    );
    assert!(!menu_has(&state, "Item of a Page"), "{:#}", state["menu"]);
    browser.request(json!({ "op": "menu", "item": "Only Tool" }));
    browser.wait_for("the page of the tool", |state| {
        state["tabs"][1]["title"] == "tool page"
    });
}

/// The extension opens its own page, whose menu has only the item of the extension.
const OVERRIDING_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Override Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "override-test@lazybird.org" } },
  "permissions": ["menus", "menus.overrideContext"],
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"browser.menus.create({ id: "own", title: "Own Item", contexts: ["all"], viewTypes: ["tab"], documentUrlPatterns: ["moz-extension://*/*"] },
  () => browser.tabs.create({ url: "page.html" }));"#,
    ),
    (
        "page.html",
        r#"<!doctype html><title>own page</title><p id=words style="font-size: 32px">words</p><script src="page.js"></script>"#,
    ),
    (
        "page.js",
        r#"document.addEventListener("contextmenu", () => browser.menus.overrideContext({ showDefaults: false }));
document.title = "own page ready";"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_extension_replaces_the_menu_of_its_own_page() {
    let extension = extension_directory(OVERRIDING_EXTENSION);
    let pages = Pages::serve(&[("/text.html", TEXT)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/text.html")], extension.path());
    browser.wait_for("the extension's page", |state| {
        state["tabs"].as_array().is_some_and(|tabs| {
            tabs.iter()
                .any(|tab| tab["title"] == "own page ready" && tab["id"] == state["active_tab"])
        })
    });
    let words = browser.page_rect("#words").center();
    browser.mouse("click", words, json!({ "button": "right" }));
    let state = browser.wait_for("the menu", |state| state["menu"].is_array());
    assert_eq!(state["menu"], json!(["Own Item"]));
}

const ICONS_EXTENSION: &[(&str, &str)] = &[
    (
        "manifest.json",
        r#"{
  "manifest_version": 2,
  "name": "Icons Test",
  "version": "1.0",
  "browser_specific_settings": { "gecko": { "id": "icons-test@lazybird.org" } },
  "permissions": ["menus", "<all_urls>"],
  "browser_action": { "default_title": "Icons Test" },
  "background": { "scripts": ["background.js"] }
}"#,
    ),
    (
        "background.js",
        r#"const icons = { 16: "icon.svg" };
const items = [
  { id: "group", title: "Group", contexts: ["page", "browser_action"], icons },
  { id: "child", parentId: "group", title: "Child", contexts: ["page", "browser_action"], icons },
  { id: "plain", parentId: "group", title: "Plain", contexts: ["page", "browser_action"] },
  { id: "tool", title: "Tool", contexts: ["tools_menu"], icons: { 16: "tool.svg" } },
];
for (const item of items) browser.menus.create(item);
browser.browserAction.setBadgeText({ text: "ready" });"#,
    ),
    (
        "icon.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16" fill="red"/></svg>"#,
    ),
    (
        "tool.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="blue"/></svg>"#,
    ),
];

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_items_of_extensions_show_their_icons() {
    let extension = extension_directory(ICONS_EXTENSION);
    let pages = Pages::serve(&[("/text.html", TEXT)]);
    let mut browser = Browser::start_with_extension(&[pages.url("/text.html")], extension.path());
    browser.wait_for("the extension and the page", |state| {
        state["extensions"][0]["badge"] == "ready" && state["tabs"][0]["title"] == "text"
    });
    // The extension's icons were not used before, so they come after the menu opened.
    let words = browser.page_rect("#words");
    let beside_the_words = (words.center().0, words.center().1 + 200.);
    browser.mouse("click", beside_the_words, json!({ "button": "right" }));
    browser.wait_for("the icons in the page's menu", |state| {
        state["menu_images"] == json!(["Group", "Group > Child"])
    });
    browser.request(json!({ "op": "menu", "item": "Group > Plain" }));
    browser.wait_for("the menu to close", |state| state["menu"].is_null());

    browser.request(json!({
        "op": "extension_button", "extension": "icons-test@lazybird.org", "menu": true
    }));
    browser.wait_for("the icons in the button's menu", |state| {
        state["menu_images"] == json!(["Group", "Group > Child", "Tool"])
    });
}
