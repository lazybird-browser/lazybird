use serde_json::json;

use crate::support::{Browser, Pages, profile_that_restores_sessions};

const AUDIO: &str = r#"<!doctype html><title>audio</title>
<button id=play onclick="
  const c = new AudioContext(); const o = c.createOscillator(); const g = c.createGain();
  o.frequency.value = 19000; g.gain.value = 0.01; o.connect(g).connect(c.destination); o.start();
  document.title = 'playing';">Play</button>"#;

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

const SECOND: &str = "<!doctype html><title>second</title><p>Second</p>";

const FORM: &str = "<!doctype html><title>form</title><input id=field>";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_tab_playing_sound_can_be_muted_from_its_menu() {
    let pages = Pages::serve(&[("/audio.html", AUDIO)]);
    let mut browser = Browser::start(&[pages.url("/audio.html")]);
    browser.click_page("#play");
    browser.wait_for("the tab to play sound", |state| {
        state["tabs"][0]["playing_audio"] == true
    });

    browser.request(json!({ "op": "tab_menu" }));
    browser.request(json!({ "op": "menu", "item": "Mute Tab" }));
    browser.wait_for("the engine to mute the tab", |state| {
        state["tabs"][0]["engine_muted"] == true
    });

    browser.request(json!({ "op": "tab_menu" }));
    browser.request(json!({ "op": "menu", "item": "Unmute Tab" }));
    browser.wait_for("the engine to unmute the tab", |state| {
        state["tabs"][0]["engine_muted"] == false
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_tab_that_holds_what_the_user_typed_cannot_be_unloaded_from_its_menu() {
    let pages = Pages::serve(&[("/form.html", FORM)]);
    let mut browser = Browser::start(&[pages.url("/form.html")]);
    let field = browser.page_rect("#field").center();
    browser.mouse("click", field, json!({}));
    browser.wait_for_eval("document.activeElement.id", json!("field"));
    browser.request(json!({ "op": "type", "text": "kept" }));
    browser.wait_for_eval("document.querySelector('#field').value", json!("kept"));
    browser.action("lazybird::NewTab");
    browser.wait_for("the new tab", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(2)
            && state["active_tab"] == state["tabs"][1]["id"]
    });
    browser.action("lazybird::PreviousTab");
    browser.wait_for("the form to show", |state| {
        state["active_tab"] == state["tabs"][0]["id"]
    });

    browser.request(json!({ "op": "tab_menu" }));
    let error = browser
        .try_request(json!({ "op": "menu", "item": "Unload Tab" }))
        .expect_err("the engine keeps the tab");
    assert!(error.contains("can't be picked"), "{error}");
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_unloaded_tab_comes_back_with_its_history_and_session_storage() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let mut browser = Browser::start(&[pages.url("/first.html")]);
    let second = pages.url("/second.html");
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": second.trim_start_matches("http://") }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for("the second page", |state| {
        state["tabs"][0]["title"] == "second" && state["tabs"][0]["can_go_back"] == true
    });
    browser.eval("sessionStorage.setItem('kept', 'yes')");

    // The new tab page is of another site than the pages. So its process does not keep the pages' process.
    browser.action("lazybird::NewTab");
    browser.wait_for("the new tab", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(2)
            && state["active_tab"] == state["tabs"][1]["id"]
    });
    browser.action("lazybird::PreviousTab");
    browser.wait_for("the first tab to show", |state| {
        state["active_tab"] == state["tabs"][0]["id"]
    });

    browser.request(json!({ "op": "tab_menu" }));
    browser.request(json!({ "op": "menu", "item": "Unload Tab" }));
    browser.wait_for("the engine to discard the tab", |state| {
        state["tabs"][0]["unloaded"] == true && state["active_tab"] == state["tabs"][1]["id"]
    });

    browser.action("lazybird::PreviousTab");
    browser.wait_for("the tab to come back where it was", |state| {
        let tab = &state["tabs"][0];
        tab["unloaded"] == false
            && tab["loading"] == false
            && tab["url"] == json!(second)
            && tab["title"] == "second"
            && tab["can_go_back"] == true
    });
    browser.wait_for_eval("sessionStorage.getItem('kept')", json!("yes"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_history_menus_go_to_the_page_chosen() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let first = pages.url("/first.html");
    let second = pages.url("/second.html");
    let mut browser = Browser::start(std::slice::from_ref(&first));
    browser.eval(&format!("location.href = '{second}'; 'ok'"));
    browser.wait_for("the second page", |state| {
        state["tabs"][0]["title"] == "second" && state["tabs"][0]["can_go_back"] == true
    });

    browser.request(json!({ "op": "history_menu", "back": true }));
    browser.wait_for("the pages behind", |state| {
        state["menu"] == json!(["page", "Show Full History"])
    });
    browser.request(json!({ "op": "menu", "item": "page" }));
    browser.wait_for("the first page", |state| {
        state["tabs"][0]["url"] == json!(first)
    });

    browser.request(json!({ "op": "history_menu", "back": false }));
    browser.wait_for("the pages ahead", |state| {
        state["menu"] == json!(["second", "Show Full History"])
    });
    browser.request(json!({ "op": "menu", "item": "second" }));
    browser.wait_for("the second page again", |state| {
        state["tabs"][0]["url"] == json!(second)
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_reopened_tab_comes_back_with_its_history() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let mut browser = Browser::start(&[pages.url("/first.html")]);
    let second = pages.url("/second.html");
    browser.eval(&format!("location.href = '{second}'; 'ok'"));
    browser.wait_for("the second page", |state| {
        state["tabs"][0]["title"] == "second" && state["tabs"][0]["can_go_back"] == true
    });
    // The window stays open with the new tab.
    browser.action("lazybird::NewTab");
    browser.action("lazybird::PreviousTab");
    browser.wait_for("the first tab to show", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(2)
            && state["active_tab"] == state["tabs"][0]["id"]
    });

    browser.action("lazybird::CloseTab");
    browser.wait_for("the tab to close", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(1)
    });
    browser.action("lazybird::ReopenClosedTab");
    browser.wait_for("the tab to come back with its history", |state| {
        let tab = &state["tabs"][0];
        state["tabs"].as_array().map(Vec::len) == Some(2)
            && tab["loading"] == false
            && tab["url"] == json!(second)
            && tab["can_go_back"] == true
    });
    browser.action("lazybird::GoBack");
    browser.wait_for("the first page", |state| {
        state["tabs"][0]["title"] == "page"
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn view_source_opens_the_source_in_a_new_tab() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.action("lazybird::ViewSource");
    let state = browser.wait_for("the source's tab", |state| {
        state["tabs"].as_array().map(Vec::len) == Some(2)
            && state["tabs"][1]["title"]
                .as_str()
                .is_some_and(|title| title.starts_with("View Source"))
    });
    assert_eq!(state["active_tab"], state["tabs"][1]["id"]);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn zooming_reports_the_level_back() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.action("lazybird::ZoomIn");
    browser.wait_for("the page to zoom in", |state| {
        state["tabs"][0]["zoom"]
            .as_f64()
            .is_some_and(|zoom| zoom > 1.)
    });
    browser.action("lazybird::ResetZoom");
    browser.wait_for("the zoom to reset", |state| {
        state["tabs"][0]["zoom"] == json!(1.0)
    });
    assert_eq!(browser.active_tab()["url"], json!(pages.url("/page.html")));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_restored_tab_comes_back_with_its_history() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let profile = profile_that_restores_sessions();
    let mut browser = Browser::start_in_profile(&[pages.url("/first.html")], profile.path());
    let second = pages.url("/second.html");
    browser.eval(&format!("location.href = '{second}'; 'ok'"));
    browser.wait_for("the second page", |state| {
        state["tabs"][0]["title"] == "second" && state["tabs"][0]["can_go_back"] == true
    });
    browser.quit();

    let mut browser = Browser::start_in_profile(&[], profile.path());
    browser.wait_for("the tab to come back with its history", |state| {
        let tab = &state["tabs"][0];
        state["tabs"].as_array().map(Vec::len) == Some(1)
            && tab["url"] == json!(second)
            && tab["loading"] == false
            && tab["can_go_back"] == true
    });
    browser.action("lazybird::GoBack");
    browser.wait_for("the first page", |state| {
        state["tabs"][0]["title"] == "page"
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_link_from_another_app_opens_a_window_when_only_a_private_one_is_left() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let mut browser = Browser::start_in_profile(&[pages.url("/first.html")], profile.path());
    let normal = browser.state()["window"].clone();
    browser.action("lazybird::NewPrivateWindow");
    let state = browser.wait_for("the private window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let private = state["windows"]
        .as_array()
        .and_then(|windows| windows.iter().find(|window| **window != normal))
        .expect("the private window")
        .clone();
    browser.request(json!({ "op": "action", "name": "lazybird::CloseTab", "window": normal }));
    browser.wait_for_in(&private, "the normal window to close", |state| {
        state["windows"].as_array().map(Vec::len) == Some(1)
    });

    let second = pages.url("/second.html");
    browser.open_from_another_process(&second, profile.path());
    let state = browser.wait_for_in(&private, "a window for the link", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let opened = state["windows"]
        .as_array()
        .and_then(|windows| windows.iter().find(|window| **window != private))
        .expect("the new window")
        .clone();
    let state = browser.wait_for_in(&opened, "the page of the link", |state| {
        state["tabs"][0]["title"] == "second"
    });
    assert_eq!(state["private"], false);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_file_opens_by_its_path() {
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let files = tempfile::tempdir().expect("a directory for the files");
    let file = |name: &str, html: &str| {
        let path = files.path().join(name);
        std::fs::write(&path, html).expect("the file");
        path.to_str().expect("the path as UTF-8").to_owned()
    };
    let mut browser = Browser::start_in_profile(&[file("first page.html", PAGE)], profile.path());
    let state = browser.wait_for("the first file", |state| {
        state["tabs"][0]["title"] == "page"
    });
    assert!(
        state["tabs"][0]["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("file:///") && url.ends_with("/first%20page.html")),
        "{state}"
    );

    browser.open_from_another_process(&file("second.html", SECOND), profile.path());
    browser.wait_for("the second file", |state| {
        state["tabs"][1]["title"] == "second" && state["active_tab"] == state["tabs"][1]["id"]
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_private_window_from_another_launch_is_private() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let mut browser = Browser::start_in_profile(&[pages.url("/first.html")], profile.path());
    let normal = browser.state()["window"].clone();

    browser.open_from_another_process_with(
        &pages.url("/second.html"),
        profile.path(),
        &["--new-window", "--private"],
    );
    let state = browser.wait_for_in(&normal, "a window for the link", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let opened = state["windows"]
        .as_array()
        .and_then(|windows| windows.iter().find(|window| **window != normal))
        .expect("the new window")
        .clone();
    let state = browser.wait_for_in(&opened, "the page of the link", |state| {
        state["tabs"][0]["title"] == "second"
    });
    assert_eq!(state["private"], true);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_cookie_set_just_before_quitting_is_kept() {
    keeps_a_cookie_set_just_before(Browser::quit);
}

/// Quits the browser as the Dock and a logout do.
#[cfg(target_os = "macos")]
fn quit_as_macos_does(browser: Browser) {
    let script = format!(
        "ObjC.import('AppKit');
         $.NSRunningApplication.runningApplicationWithProcessIdentifier({}).terminate",
        browser.pid()
    );
    let status = std::process::Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .stdout(std::process::Stdio::null())
        .status()
        .expect("osascript runs");
    assert!(status.success());
    browser.wait_for_end();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_cookie_set_just_before_macos_quits_the_browser_is_kept() {
    keeps_a_cookie_set_just_before(quit_as_macos_does);
}

fn keeps_a_cookie_set_just_before(quit: impl Fn(Browser)) {
    let pages = Pages::serve(&[("/first.html", PAGE)]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let url = pages.url("/first.html");
    let mut browser = Browser::start_in_profile(std::slice::from_ref(&url), profile.path());
    browser.eval("document.cookie = 'login=kept; max-age=86400; path=/'; 'ok'");
    browser.wait_for_eval("document.cookie", json!("login=kept"));
    quit(browser);

    let mut browser = Browser::start_in_profile(&[url], profile.path());
    browser.wait_for_eval("document.cookie", json!("login=kept"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn every_window_comes_back_with_its_tabs() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let (first, second) = (pages.url("/first.html"), pages.url("/second.html"));
    let profile = profile_that_restores_sessions();
    let mut browser = Browser::start_in_profile(&[first.clone(), second.clone()], profile.path());
    browser.action("lazybird::NewWindow");
    browser.wait_for("the new window", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    browser.quit();

    let mut browser = Browser::start_in_profile(&[], profile.path());
    let state = browser.wait_for("both windows", |state| {
        state["windows"].as_array().map(Vec::len) == Some(2)
    });
    let mut windows: Vec<Vec<String>> = Vec::new();
    for window in state["windows"].as_array().expect("the windows") {
        let state = browser.wait_for_in(window, "the tabs of the window", |state| {
            state["tabs"]
                .as_array()
                .is_some_and(|tabs| !tabs.is_empty())
        });
        let tabs = state["tabs"].as_array().expect("the tabs");
        windows.push(
            tabs.iter()
                .map(|tab| tab["url"].as_str().expect("the URL").to_owned())
                .collect(),
        );
    }
    windows.sort_by_key(Vec::len);
    assert_eq!(
        windows,
        [vec!["about:newtab".to_owned()], vec![first, second]]
    );
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_engine_reports_the_color_of_each_tabs_page() {
    const COLORED: &str = "<!doctype html><title>colored</title>\
        <style>html { background: rgb(10, 20, 30) }</style>\
        <a id=open href=/plain.html target=_blank>Open</a>";
    // The page takes the canvas color of the system's appearance, which the engine reports before the page paints.
    const PLAIN: &str =
        "<!doctype html><title>plain</title><meta name=color-scheme content='light dark'>";
    let pages = Pages::serve(&[("/colored.html", COLORED), ("/plain.html", PLAIN)]);
    let mut browser = Browser::start(&[pages.url("/colored.html")]);
    browser.wait_for("the page's color", |state| {
        state["tabs"][0]["page_background"] == "#0a141e"
    });

    // The page opens its tab itself. Its first color comes before the shell knows of the tab, and a page without a
    // background of its own never changes that color.
    browser.click_page("#open");
    browser.wait_for("the color of the page that the engine opened", |state| {
        state["tabs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|tab| tab["title"] == "plain" && tab["page_background"].is_string())
    });
    browser.quit();
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_command_clicked_link_opens_in_a_background_tab_after_its_page() {
    const LINKS: &str = "<!doctype html><title>links</title><a id=open href=/second.html>Open</a>";
    let pages = Pages::serve(&[
        ("/links.html", LINKS),
        ("/plain.html", PAGE),
        ("/second.html", SECOND),
    ]);
    let mut browser = Browser::start(&[pages.url("/links.html"), pages.url("/plain.html")]);
    browser.wait_for("the second page", |state| {
        state["tabs"][1]["title"] == "page"
    });
    // A tab that the session opens behind another loads only when it shows.
    browser.action("lazybird::SelectTab1");
    browser.wait_for("the page with the link", |state| {
        state["active_tab"] == state["tabs"][0]["id"] && state["tabs"][0]["title"] == "links"
    });
    let link = browser.page_rect("#open");

    let modifier = if cfg!(target_os = "macos") {
        "command"
    } else {
        "control"
    };
    browser.mouse("click", link.center(), json!({ "modifiers": [modifier] }));
    let state = browser.wait_for("the link's tab", |state| {
        state["tabs"].as_array().is_some_and(|tabs| tabs.len() == 3)
    });
    assert_eq!(
        state["active_tab"], state["tabs"][0]["id"],
        "the page with the link stays active: {state:#}"
    );
    browser.wait_for("the link's page in the tab after its page", |state| {
        state["tabs"][1]["title"] == "second" && state["tabs"][2]["title"] == "page"
    });
    browser.quit();
}

/// Counts its `beforeunload` events in the storage, which the other tab reads.
const DRAFT: &str = r#"<!doctype html><title>draft</title><textarea id=field></textarea>
<script>
addEventListener('beforeunload', event => {
  localStorage.asked = Number(localStorage.asked || 0) + 1;
  event.preventDefault();
});
</script>"#;

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_page_with_a_draft_asks_before_its_tab_closes() {
    let pages = Pages::serve(&[
        ("/draft.html", DRAFT),
        ("/other.html", "<title>other</title>"),
    ]);
    let mut browser = browser_with_a_draft(&pages);

    let asks = |state: &serde_json::Value| state["dialog"]["kind"] == "BeforeUnload";
    browser.action("lazybird::CloseTab");
    browser.wait_for("the question", asks);
    browser.answer("dialog", json!({ "accept": false }));
    browser.wait_for("the question to go", |state| state["dialog"].is_null());
    browser.wait_for_eval("document.querySelector('#field').value", json!("Dear"));

    browser.action("lazybird::CloseTab");
    browser.wait_for("the question", asks);
    browser.answer("dialog", json!({ "accept": true }));
    browser.wait_for("the tab to close", |state| {
        state["tabs"].as_array().is_some_and(|tabs| tabs.len() == 1)
    });
    browser.wait_for_eval("localStorage.asked", json!(2));
}

/// Opens a page with typed text, which asks the user to stay, after another page.
fn browser_with_a_draft(pages: &Pages) -> Browser {
    let mut browser = Browser::start(&[pages.url("/other.html"), pages.url("/draft.html")]);
    write_a_draft(&mut browser);
    browser
}

fn write_a_draft(browser: &mut Browser) {
    browser.wait_for_eval("document.querySelector('#field')?.id", json!("field"));
    let field = browser.page_rect("#field").center();
    browser.mouse("click", field, json!({}));
    browser.wait_for_eval("document.activeElement.id", json!("field"));
    browser.request(json!({ "op": "type", "text": "Dear" }));
    browser.wait_for_eval("document.querySelector('#field').value", json!("Dear"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_page_with_a_new_frame_asks_again_before_the_browser_quits() {
    let pages = Pages::serve(&[("/draft.html", DRAFT)]);
    let mut browser = Browser::start(&[pages.url("/draft.html"), pages.url("/draft.html?2")]);
    write_a_draft(&mut browser);
    browser.action("lazybird::NextTab");
    write_a_draft(&mut browser);

    let asks = |state: &serde_json::Value| state["dialog"]["kind"] == "BeforeUnload";
    browser.action("lazybird::Quit");
    let first = browser.wait_for("the first question", asks)["active_tab"].clone();
    browser.answer("dialog", json!({ "accept": true }));
    browser.wait_for("the second question", |state| {
        asks(state) && state["active_tab"] != first
    });
    browser.request(json!({
        "op": "eval",
        "tab": first,
        "script": "document.body.append(document.createElement('iframe')), frames.length",
    }));
    browser.answer("dialog", json!({ "accept": true }));
    browser.wait_for("the page with the new frame to ask again", |state| {
        asks(state) && state["active_tab"] == first
    });
    browser.answer("dialog", json!({ "accept": true }));
    browser.wait_for_end();
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_page_with_a_draft_asks_before_the_browser_quits() {
    let pages = Pages::serve(&[
        ("/draft.html", DRAFT),
        ("/other.html", "<title>other</title>"),
    ]);
    let mut browser = browser_with_a_draft(&pages);
    for stays in [true, false] {
        browser.action("lazybird::Quit");
        browser.wait_for("the question", |state| {
            state["dialog"]["kind"] == "BeforeUnload"
        });
        if stays {
            browser.answer("dialog", json!({ "accept": false }));
            browser.wait_for("the question to go", |state| state["dialog"].is_null());
            browser.wait_for_eval("document.querySelector('#field').value", json!("Dear"));
        }
    }
    browser.answer("dialog", json!({ "accept": true }));
    browser.wait_for_end();
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_reload_can_bypass_the_cache() {
    let pages = Pages::serve(&[("/page.html", "<!doctype html><title>page</title>")]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let mut reload = |action: &str, count: usize| {
        browser.wait_for("the page", |state| {
            state["tabs"][0]["title"] == "page" && state["tabs"][0]["loading"] == false
        });
        browser.action(action);
        browser.wait_until("the request", || {
            pages.requests_for("/page.html").len() == count
        });
        pages.requests_for("/page.html").remove(count - 1)
    };
    let normal = reload("lazybird::Reload", 2);
    assert_ne!(normal.cache_control, "no-cache");
    let without_cache = reload("lazybird::ReloadWithoutCache", 3);
    assert_eq!(without_cache.cache_control, "no-cache");
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_duplicated_tab_has_the_history_and_session_storage_of_the_original() {
    let pages = Pages::serve(&[("/first.html", PAGE), ("/second.html", SECOND)]);
    let mut browser = Browser::start(&[pages.url("/first.html")]);
    browser.eval(&format!("location.href = '{}'", pages.url("/second.html")));
    browser.wait_for("the second page", |state| {
        state["tabs"][0]["title"] == "second" && state["tabs"][0]["can_go_back"] == true
    });
    browser.eval("sessionStorage.setItem('kept', 'yes')");

    browser.request(json!({ "op": "tab_menu" }));
    browser.request(json!({ "op": "menu", "item": "Duplicate" }));
    browser.wait_for("the copy", |state| {
        let copy = &state["tabs"][1];
        state["active_tab"] == copy["id"]
            && copy["title"] == "second"
            && copy["loading"] == false
            && copy["can_go_back"] == true
    });
    browser.wait_for_eval("sessionStorage.getItem('kept')", json!("yes"));
}
