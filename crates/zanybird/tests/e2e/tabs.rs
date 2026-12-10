//! Tabs, with the engine's real events.

use serde_json::json;

use crate::support::{Browser, Pages};

const AUDIO: &str = r#"<!doctype html><title>audio</title>
<button id=play onclick="
  const c = new AudioContext(); const o = c.createOscillator(); const g = c.createGain();
  o.frequency.value = 19000; g.gain.value = 0.01; o.connect(g).connect(c.destination); o.start();
  document.title = 'playing';">Play</button>"#;

const PAGE: &str = "<!doctype html><title>page</title><p>Hello</p>";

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
fn view_source_opens_the_source_in_a_new_tab() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    browser.action("zanybird::ViewSource");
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
    browser.action("zanybird::ZoomIn");
    browser.wait_for("the page to zoom in", |state| {
        state["tabs"][0]["zoom"]
            .as_f64()
            .is_some_and(|zoom| zoom > 1.)
    });
    browser.action("zanybird::ResetZoom");
    browser.wait_for("the zoom to reset", |state| {
        state["tabs"][0]["zoom"] == json!(1.0)
    });
    assert_eq!(browser.active_tab()["url"], json!(pages.url("/page.html")));
}
