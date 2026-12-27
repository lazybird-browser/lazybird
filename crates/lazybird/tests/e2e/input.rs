use serde_json::{Value, json};

use crate::support::{Browser, Frames, Pages};

// The pages listen to the mouse and the wheel. Without a listener, the engine sometimes drops a drag or a scroll in the
// first second after the page loads. With a listener, the engine gives every one of them to the page.
const PAGE: &str = r#"<!doctype html><title>input</title>
<style>body { margin: 0; height: 3000px } #press { position: absolute; left: 80px; top: 80px; width: 160px; height: 60px }
#text { position: absolute; left: 80px; top: 200px; margin: 0; font-size: 40px }</style>
<button id=press onclick="document.title = 'clicked ' + event.detail" ondblclick="document.title = 'double clicked'">Press</button>
<p id=text>select me please</p>
<script>addEventListener('mousemove', () => {});</script>"#;

const TALL: &str = r#"<!doctype html><title>tall</title><style>body { margin: 0; height: 3000px }</style>
<p id=text style="margin: 200px 80px; font-size: 40px">scroll me</p>
<script>addEventListener('wheel', () => document.title = 'wheel', { passive: false });</script>"#;

// The zone takes dropped files, and shows their names and the text of the first.
const DROP_ZONE: &str = r#"<!doctype html><title>drop</title>
<style>body { margin: 0 } #zone { position: absolute; left: 40px; top: 40px; width: 300px; height: 200px }</style>
<div id=zone></div>
<script>
zone.addEventListener('dragover', event => event.preventDefault());
zone.addEventListener('drop', async event => {
    event.preventDefault();
    const files = [...event.dataTransfer.files];
    document.title = files.map(file => file.name).join(' ') + ': ' + await files[0].text();
});
</script>"#;

const RED: &str =
    "<!doctype html><title>red</title><style>html { background: rgb(255, 0, 0) }</style>";

/// The color profile of the display changes the color a little. So the check accepts a range of reds.
#[cfg(target_os = "macos")]
fn is_red([red, green, blue]: [u8; 3]) -> bool {
    red > 180 && green < 120 && blue < 120
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn clicks_on_the_page_reach_it() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let button = browser.page_rect("#press").center();
    browser.mouse("click", button, json!({}));
    browser.wait_for("the click", |state| {
        state["tabs"][0]["title"] == "clicked 1"
    });
    browser.mouse("click", button, json!({ "count": 2 }));
    browser.wait_for("the double click", |state| {
        state["tabs"][0]["title"] == "double clicked"
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_click_over_the_native_page_view_reaches_the_page() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start_with(&[pages.url("/page.html")], Frames::Remote);
    let button = browser.page_rect("#press").center();
    browser.mouse("click", button, json!({}));
    browser.wait_for("the click", |state| {
        state["tabs"][0]["title"] == "clicked 1"
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_right_click_on_the_page_opens_its_context_menu() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let button = browser.page_rect("#press").center();
    browser.mouse("click", button, json!({ "button": "right" }));
    browser.wait_for("the context menu", |state| {
        state["menu"]
            .as_array()
            .is_some_and(|items| items.contains(&json!("View Page Source")))
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn dragging_across_text_selects_it() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let text = browser.page_rect("#text");
    let (_, middle) = text.center();
    browser.mouse("down", (text.x + 1., middle), json!({}));
    browser.mouse("drag", (text.x + text.width / 2., middle), json!({}));
    browser.mouse("drag", (text.x + text.width - 2., middle), json!({}));
    browser.mouse("up", (text.x + text.width - 2., middle), json!({}));
    // The drag ends inside the last letter. The exact point decides whether the engine selects that letter. So the
    // check ignores the end of the text.
    browser.wait_for_eval(
        "String(getSelection()).startsWith('select me plea') ? 'selected' : String(getSelection())",
        json!("selected"),
    );
}

fn drop_files_on_the_zone(frames: Frames) {
    let files = tempfile::tempdir().expect("a directory for the dropped files");
    let first = files.path().join("first.txt");
    let second = files.path().join("second.txt");
    std::fs::write(&first, "hello").expect("the first file is written");
    std::fs::write(&second, "world").expect("the second file is written");
    let pages = Pages::serve(&[("/drop.html", DROP_ZONE)]);
    let mut browser = Browser::start_with(&[pages.url("/drop.html")], frames);
    let zone = browser.page_rect("#zone").center();
    browser.request(json!({
        "op": "drop_files", "x": zone.0, "y": zone.1, "paths": [first, second],
    }));
    browser.wait_for("the page to read the files", |state| {
        state["tabs"][0]["title"] == "first.txt second.txt: hello"
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn files_dropped_on_the_page_reach_it() {
    drop_files_on_the_zone(Frames::Copied);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn files_dropped_over_the_native_page_view_reach_the_page() {
    drop_files_on_the_zone(Frames::Remote);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_drop_of_too_many_files_leaves_the_page_running() {
    let files = tempfile::tempdir().expect("a directory for the dropped file");
    let file = files.path().join("first.txt");
    std::fs::write(&file, "hello").expect("the file is written");
    let pages = Pages::serve(&[("/drop.html", DROP_ZONE)]);
    let mut browser = Browser::start(&[pages.url("/drop.html")]);
    let zone = browser.page_rect("#zone").center();
    // One message carries up to 16,000 files.
    for count in [16_001, 1] {
        browser.request(json!({
            "op": "drop_files", "x": zone.0, "y": zone.1, "paths": vec![&file; count],
        }));
    }
    let state = browser.wait_for("the page to read the one file, or to crash", |state| {
        state["tabs"][0]["title"] == "first.txt: hello" || !state["tabs"][0]["crash"].is_null()
    });
    assert!(state["tabs"][0]["crash"].is_null());
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_file_dropped_on_the_new_tab_page_opens_in_its_tab() {
    let files = tempfile::tempdir().expect("a directory for the dropped file");
    let file = files.path().join("dropped.html");
    std::fs::write(&file, "<!doctype html><title>dropped</title>").expect("the file is written");
    let mut browser = Browser::start(&[]);
    // The state has no position for the new tab page, which isn't a page of the engine's. In a window of the default
    // size, 1280 by 840, this point is right of the widest sidebar and below the toolbar.
    browser.request(json!({
        "op": "drop_files", "x": 800, "y": 420, "paths": [file],
    }));
    browser.wait_for("the file to open", |state| {
        state["tabs"][0]["title"] == "dropped"
    });
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn scrolling_over_the_page_scrolls_it() {
    let pages = Pages::serve(&[("/tall.html", TALL)]);
    let mut browser = Browser::start(&[pages.url("/tall.html")]);
    let text = browser.page_rect("#text").center();
    browser.request(json!({ "op": "scroll", "x": text.0, "y": text.1, "dy": -30, "steps": 10 }));
    browser.wait_for_eval("scrollY > 0 ? 'scrolled' : 'not'", json!("scrolled"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn pinching_the_page_zooms_into_it() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let text = browser.page_rect("#text").center();
    browser.request(json!({
        "op": "pinch", "x": text.0, "y": text.1, "steps": 5, "delta": 0.1,
    }));
    browser.wait_for_eval(
        "visualViewport.scale > 1 ? 'zoomed' : 'not'",
        json!("zoomed"),
    );
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn an_address_typed_into_the_location_bar_opens() {
    let pages = Pages::serve(&[("/page.html", PAGE), ("/red.html", RED)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let address = pages.url("/red.html");
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": address.trim_start_matches("http://") }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for("the typed address to open", |state| {
        state["tabs"][0]["url"] == json!(address) && state["tabs"][0]["title"] == "red"
    });
}

/// Ladybird decodes the percent-encoded path of the URL for the location bar. The tab keeps the URL as it is.
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_location_bar_shows_the_address_decoded() {
    let pages = Pages::serve(&[("/caf%C3%A9.html", RED)]);
    let address = pages.url("/caf%C3%A9.html");
    let mut browser = Browser::start(std::slice::from_ref(&address));
    let state = browser.wait_for("the page to open", |state| {
        state["tabs"][0]["url"] == json!(address) && state["tabs"][0]["title"] == "red"
    });
    let decoded = pages.url("/café.html");
    assert_eq!(
        state["location_bar"]["text"],
        json!(decoded.trim_start_matches("http://"))
    );

    // While the user edits, the field shows the whole address, decoded too.
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    let state = browser.state();
    assert_eq!(state["location_bar"]["selected_text"], json!(decoded));
}

/// `setup.py` is also an address. So the engine must search for it only because the user chose the search.
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_chosen_search_for_text_that_is_also_an_address_searches() {
    let pages = Pages::serve(&[("/page.html", PAGE), ("/search", RED)]);
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let config = profile.path().join("config");
    std::fs::create_dir_all(&config).expect("the profile's config directory");
    let settings = json!({
        "firstRunComplete": true,
        "searchEngine": {
            "custom": [{ "name": "Local", "url": pages.url("/search?q=%s") }],
            "engine": "Local",
        },
    });
    std::fs::write(config.join("Settings.json"), settings.to_string())
        .expect("the profile's settings");
    let mut browser = Browser::start_in_profile(&[pages.url("/page.html")], profile.path());

    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": "setup.py" }));
    let state = browser.wait_for("the engine to offer the search", |state| {
        search_row(state).is_some()
    });
    let row = search_row(&state).expect("the row of the search");
    // The arrow keys start from the highlighted row, which is the address.
    let highlighted = state["location_bar"]["selected_suggestion"]
        .as_u64()
        .expect("a highlighted row") as usize;
    assert!(highlighted < row, "{:#}", state["location_bar"]);
    browser.request(json!({ "op": "key", "keys": vec!["down"; row - highlighted].join(" ") }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    let results = pages.url("/search?q=setup.py");
    browser.wait_for("the search to open", |state| {
        state["tabs"][0]["url"] == json!(results) && state["tabs"][0]["title"] == "red"
    });
}

fn search_row(state: &Value) -> Option<usize> {
    state["location_bar"]["suggestions"]
        .as_array()?
        .iter()
        .position(|suggestion| suggestion["kind"] == "Search" && suggestion["text"] == "setup.py")
}

/// The engine learns from the location bar what the typed text led to. So a site that the user typed once completes.
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_site_typed_before_completes_from_its_start() {
    let pages = Pages::serve(&[("/page.html", PAGE), ("/", RED)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let address = pages.url("/");
    let typed = address.trim_start_matches("http://");
    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": typed }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for("the typed address to open", |state| {
        state["tabs"][0]["url"] == json!(address) && state["tabs"][0]["title"] == "red"
    });

    browser.request(json!({ "op": "key", "keys": "secondary-l" }));
    browser.request(json!({ "op": "type", "text": "localh" }));
    let state = browser.wait_for("the engine to offer the address to complete", |state| {
        state["location_bar"]["suggestions"]
            .as_array()
            .is_some_and(|suggestions| {
                suggestions.iter().any(|suggestion| {
                    suggestion["text"] == json!(address)
                        && suggestion["can_be_inline_completed"] == true
                })
            })
    });
    // The location bar shows a site without its last slash.
    let site = typed.trim_end_matches('/');
    assert_eq!(state["location_bar"]["text"], json!(site));
    assert_eq!(
        state["location_bar"]["selected_text"],
        json!(site.trim_start_matches("localh"))
    );
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn resizing_the_window_resizes_the_page() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let page_width = |browser: &mut Browser, window_width: f64| {
        let state = browser.wait_for("the page to fill the window", |state| {
            let page = &state["page"];
            page["x"].as_f64().unwrap_or_default() + page["width"].as_f64().unwrap_or_default()
                == window_width
        });
        state["page"]["width"].as_f64().unwrap()
    };
    browser.request(json!({ "op": "resize", "width": 1000, "height": 700 }));
    let width = page_width(&mut browser, 1000.);
    browser.wait_for_eval("String(innerWidth)", json!(width as u64));

    browser.request(json!({ "op": "resize", "width": 800, "height": 700, "steps": 10 }));
    assert_eq!(page_width(&mut browser, 800.), width - 200.);
    browser.wait_for_eval("String(innerWidth)", json!((width - 200.) as u64));
}

// Screenshots of the window work only on macOS so far.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_screenshot_shows_the_page_and_the_toolbar() {
    let pages = Pages::serve(&[("/red.html", RED)]);
    let mut browser = Browser::start(&[pages.url("/red.html")]);
    let page = browser.state()["page"].clone();
    let (x, y, width, height) = (
        page["x"].as_f64().unwrap(),
        page["y"].as_f64().unwrap(),
        page["width"].as_f64().unwrap(),
        page["height"].as_f64().unwrap(),
    );
    let middle = (x + width / 2., y + height / 2.);
    let screenshot = browser.wait_for_screenshot("the red page", |screenshot| {
        is_red(screenshot.color_at(middle))
    });
    let toolbar = (middle.0, y / 2.);
    assert!(
        !is_red(screenshot.color_at(toolbar)),
        "the toolbar is red: {:?}",
        screenshot.color_at(toolbar)
    );
}

// A double click zooms a window as on a title bar only on macOS.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_double_click_on_the_empty_sidebar_zooms_the_window() {
    let pages = Pages::serve(&[("/page.html", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/page.html")]);
    let size = browser.state()["size"].clone();
    // With one tab, the sidebar is empty below its New Tab row. A drag there moves the window. AppKit moves the window
    // only for the real pointer. So the test zooms the window with a double click, as on a title bar.
    browser.mouse("click", (100., 500.), json!({ "count": 2 }));
    browser.wait_for("the window to zoom", |state| state["size"] != size);
    browser.mouse("click", (100., 500.), json!({ "count": 2 }));
    browser.wait_for("the window to zoom back", |state| state["size"] == size);
}

const CURSORS: &str = r#"<!doctype html><title>cursors</title><style>body { margin: 0 }
div { position: absolute; left: 80px; width: 160px; height: 60px }</style>
<div id=pointer style="top: 80px; cursor: pointer"></div>
<div id=none style="top: 180px; cursor: none"></div>
<div id=image style="top: 280px; cursor: url(data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAEklEQVR4nGP4z8DwHx9mGBkKAMLXf4EvceABAAAAAElFTkSuQmCC) 3 4, auto"></div>
<script>addEventListener('mousemove', () => {});</script>"#;

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_page_sets_the_cursor_over_it() {
    let pages = Pages::serve(&[("/cursors.html", CURSORS)]);
    let mut browser = Browser::start(&[pages.url("/cursors.html")]);
    for (selector, expected) in [
        ("#pointer", json!("PointingHand")),
        ("#none", json!("Hidden")),
        (
            "#image",
            json!({ "width": 8, "height": 8, "hotspot": [3, 4] }),
        ),
    ] {
        let center = browser.page_rect(selector).center();
        browser.hover_until(&format!("the cursor over {selector}"), center, |state| {
            state["tabs"][0]["cursor"] == expected
        });
    }
}

/// The page reports how many frames a second `requestAnimationFrame` ran at over its last 120 frames.
const ANIMATION: &str = r#"<!doctype html><title>animation</title><div id=box style="width: 100px; height: 100px; background: red"></div>
<script>const times = []; (function frame(time) { times.push(time); if (times.length > 121) times.shift();
box.style.transform = `translateX(${times.length}px)`; requestAnimationFrame(frame); })(performance.now());
window.framesPerSecond = () => times.length < 121 ? 0 : Math.round(120000 / (times[120] - times[0]));</script>"#;

/// The rate of `requestAnimationFrame` once it has run for two seconds, which leaves out the frames of the page's load.
fn frames_per_second(browser: &mut Browser) -> f64 {
    browser.wait_for_eval(
        "framesPerSecond() > 0 ? 'running' : 'not'",
        json!("running"),
    );
    std::thread::sleep(std::time::Duration::from_secs(2));
    let rate = browser.eval("String(framesPerSecond())");
    rate.as_f64()
        .or_else(|| rate.as_str().and_then(|rate| rate.parse().ok()))
        .expect("a number")
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn pages_render_at_the_rate_of_the_display_after_going_to_another_site() {
    let pages = Pages::serve(&[("/animation.html", ANIMATION)]);
    let mut browser = Browser::start_with(&[pages.url("/animation.html")], Frames::Remote);
    let display_rate = browser.state()["refresh_rate"]
        .as_f64()
        .expect("the display's refresh rate");
    let near_the_display = |rate: f64| (rate - display_rate).abs() <= display_rate * 0.1;

    let first = frames_per_second(&mut browser);
    assert!(
        near_the_display(first),
        "the first page ran at {first} frames a second on a {display_rate} Hz display"
    );

    // The page of another site comes in another process, with a new page in the engine.
    let other_site = pages
        .url("/animation.html")
        .replace("localhost", "127.0.0.1");
    browser.eval(&format!(
        "location.href = {}",
        serde_json::to_string(&other_site).unwrap()
    ));
    browser.wait_for("the other site", |state| {
        state["tabs"][0]["url"]
            .as_str()
            .is_some_and(|url| url.contains("127.0.0.1"))
            && state["tabs"][0]["loading"] == false
    });
    let second = frames_per_second(&mut browser);
    assert!(
        near_the_display(second),
        "the other site ran at {second} frames a second on a {display_rate} Hz display"
    );
}

/// Outside macOS, the shell holds only the text of a copy.
#[cfg(target_os = "macos")]
const RICH: &str = r#"<!doctype html><title>rich</title>
<p id=source><b>bold</b> words</p><div id=target contenteditable style="min-height: 40px"></div><input id=plain>
<script>
function selectSource() {
  const range = document.createRange();
  range.selectNodeContents(document.getElementById('source'));
  getSelection().removeAllRanges();
  getSelection().addRange(range);
  return 'selected';
}
</script>"#;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session, and replaces the clipboard"]
fn copied_styled_text_pastes_with_its_style() {
    let pages = Pages::serve(&[("/rich.html", RICH)]);
    let mut browser = Browser::start(&[pages.url("/rich.html")]);
    browser.wait_for_eval("selectSource()", json!("selected"));
    browser.action("lazybird::Copy");
    browser.eval("document.getElementById('target').focus(); 'focused'");
    browser.action("lazybird::Paste");
    browser.wait_for_eval(
        "document.querySelector('#target b')?.textContent ?? 'none'",
        json!("bold"),
    );
}

/// The editor of pdf.js copies annotations this way, without any text.
#[test]
#[ignore = "needs the Ladybird build and a window session, and replaces the clipboard"]
fn data_of_a_pages_own_type_pastes() {
    let pages = Pages::serve(&[(
        "/custom.html",
        r#"<!doctype html><title>custom</title><div id=field contenteditable>words</div>
<script>
let text = null;
let copied = 'no';
let pasted = 'none';
addEventListener('copy', event => {
  if (text) event.clipboardData.setData('text/plain', text);
  event.clipboardData.setData('application/x-annotation', 'circle é');
  event.preventDefault();
  copied = 'yes';
});
addEventListener('paste', event => {
  const data = event.clipboardData;
  pasted = `${data.getData('text/plain')}|${data.getData('application/x-annotation')}`;
  event.preventDefault();
});
function prepare(copiedText) {
  text = copiedText;
  copied = 'no';
  pasted = 'none';
  document.getElementById('field').focus();
  getSelection().selectAllChildren(document.getElementById('field'));
  return 'ready';
}
</script>"#,
    )]);
    let mut browser = Browser::start(&[pages.url("/custom.html")]);
    for (prepare, pasted) in [
        ("prepare(null)", "|circle é"),
        ("prepare('words')", "words|circle é"),
    ] {
        browser.wait_for_eval(prepare, json!("ready"));
        browser.action("lazybird::Copy");
        // A paste reads the clipboard at once, so the copy has to reach it first.
        browser.wait_for_eval("copied", json!("yes"));
        browser.action("lazybird::Paste");
        browser.wait_for_eval("pasted", json!(pasted));
    }
}

/// Applications such as TextEdit put rich text on the clipboard only as RTF.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session, and replaces the clipboard"]
fn rich_text_from_another_application_pastes_with_its_style() {
    use std::io::Write as _;

    let mut pbcopy = std::process::Command::new("pbcopy")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("pbcopy runs");
    pbcopy
        .stdin
        .take()
        .expect("pbcopy reads its input")
        .write_all(br"{\rtf1\ansi {\b bold} words}")
        .expect("pbcopy takes the RTF");
    assert!(pbcopy.wait().expect("pbcopy ends").success());

    let pages = Pages::serve(&[("/rich.html", RICH)]);
    let mut browser = Browser::start(&[pages.url("/rich.html")]);
    browser.wait_for_eval(
        "document.getElementById('target').focus(); document.activeElement.id",
        json!("target"),
    );
    browser.action("lazybird::Paste");
    browser.wait_for_eval(
        "document.querySelector('#target b, #target [style*=\"bold\"], #target [style*=\"700\"]')?.textContent ?? document.getElementById('target').innerHTML",
        json!("bold"),
    );
    // A field of plain text gets the text.
    browser.wait_for_eval(
        "document.getElementById('plain').focus(); document.activeElement.id",
        json!("plain"),
    );
    browser.action("lazybird::Paste");
    browser.wait_for_eval(
        "document.getElementById('plain').value",
        json!("bold words"),
    );
}
