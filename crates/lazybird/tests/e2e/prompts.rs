use serde_json::json;

use crate::support::{Browser, PRIVATE_USER, Pages};

const FORM: &str = r#"<!doctype html><title>form</title>
<form><input id=email type=email required><button id=submit>Submit</button></form>"#;

#[cfg(target_os = "macos")]
const LINKS: &str = r#"<!doctype html><title>links</title>
<a id=settings href="x-apple.systempreferences:com.apple.preference.security">Open Settings</a>"#;

/// The quote and the space would give the application an argument of the page's own.
#[cfg(windows)]
const LINKS: &str = r#"<!doctype html><title>links</title>
<a id=app href="lazybird-test:hello&quot; --argument">Open the app</a>"#;

const CLIPBOARD: &str = r#"<!doctype html><title>clipboard</title>
<button id=read onclick="navigator.clipboard.readText().then(() => document.title = 'read', e => document.title = 'refused: ' + e.name)">Read</button>"#;

const ALERT: &str = r#"<!doctype html><title>alert</title>
<button id=ask onclick="document.title = confirm('Sure?') ? 'yes' : 'no'">Ask</button>"#;

const CONTROLS: &str = r##"<!doctype html><title>controls</title>
<select id=bird><option value=robin>Robin</option><option value=heron>Heron</option></select>
<input id=time type=time value="08:00">
<button id=pick-time onclick="document.querySelector('#time').showPicker()">Pick</button>
<input id=color type=color value="#112233">"##;

/// The input fills the frame, so a click on the middle of the frame opens the picker.
const COLOR_FRAME: &str = r#"<!doctype html><title>frame</title>
<iframe id=frame srcdoc="<!doctype html><input type=color style='position:fixed;inset:0;width:100%;height:100%'>"></iframe>"#;

const PRIVATE: &str = "<!doctype html><title>signed in</title>";
const TO_PRIVATE: &str =
    r#"<!doctype html><title>start</title><a id=private href="/private/page.html">Private</a>"#;

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_page_that_needs_a_password_asks_until_the_password_is_right() {
    let pages = Pages::serve(&[("/start.html", TO_PRIVATE), ("/private/page.html", PRIVATE)]);
    // The browser starts once its pages load, and the private page does not load until the user signs in.
    let mut browser = Browser::start(&[pages.url("/start.html")]);
    let (username, password) = PRIVATE_USER;
    browser.click_page("#private");

    let state = browser.wait_for("the sign-in dialog", |state| {
        state["dialog"]["kind"] == "Authentication"
    });
    assert_eq!(
        state["dialog"]["message"],
        json!("This site is asking you to sign in.")
    );
    browser.answer(
        "authentication",
        json!({ "accept": true, "username": username, "password": "wrong" }),
    );
    browser.wait_for("the sign-in dialog to go", |state| {
        state["dialog"].is_null()
    });
    browser.wait_for("the sign-in dialog again", |state| {
        state["dialog"]["kind"] == "Authentication"
    });
    browser.answer(
        "authentication",
        json!({ "accept": true, "username": username, "password": password }),
    );
    browser.wait_for_eval("document.title", json!("signed in"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn submitting_an_empty_required_field_shows_its_message() {
    let pages = Pages::serve(&[("/form.html", FORM)]);
    let mut browser = Browser::start(&[pages.url("/form.html")]);
    browser.click_page("#submit");
    let state = browser.wait_for("the field's message", |state| {
        state["validation_message"].is_string()
    });
    assert!(
        state["validation_message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
}

// The link opens macOS's System Settings.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_link_to_another_application_asks_and_cancel_leaves_it_closed() {
    let pages = Pages::serve(&[("/links.html", LINKS)]);
    let mut browser = Browser::start(&[pages.url("/links.html")]);
    browser.click_page("#settings");
    let state = browser.wait_for("the question", |state| {
        state["dialog"]["kind"] == "ExternalUrl"
    });
    assert_eq!(state["dialog"]["application"], json!("System Settings"));
    browser.answer("external_url", json!({ "accept": false }));
    browser.wait_for("the question to go", |state| state["dialog"].is_null());

    browser.click_page("#settings");
    browser.wait_for("the question again", |state| {
        state["dialog"]["kind"] == "ExternalUrl"
    });
    browser.answer("external_url", json!({ "accept": false }));
}

/// Links of the scheme `lazybird-test` write their command line to the file.
#[cfg(windows)]
struct TestApplication;

#[cfg(windows)]
impl TestApplication {
    const KEY: &str = r"HKCU\Software\Classes\lazybird-test";

    fn register(opened: &std::path::Path) -> Self {
        let shell = std::env::var("ComSpec").expect("the path of cmd.exe");
        let command = format!(r#""{shell}" /d /c echo "%1">{}"#, opened.display());
        let open_key = format!(r"{}\shell\open\command", Self::KEY);
        for arguments in [
            ["add", Self::KEY, "/f", "/v", "URL Protocol", "/d", ""].as_slice(),
            &["add", &open_key, "/f", "/ve", "/d", &command],
        ] {
            let status = std::process::Command::new("reg").args(arguments).status();
            assert!(status.expect("reg runs").success());
        }
        Self
    }
}

#[cfg(windows)]
impl Drop for TestApplication {
    fn drop(&mut self) {
        std::process::Command::new("reg")
            .args(["delete", Self::KEY, "/f"])
            .status()
            .ok();
    }
}

#[cfg(windows)]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_link_to_another_application_opens_it_after_the_question() {
    let directory = tempfile::tempdir().expect("a directory for the application's file");
    let opened = directory.path().join("opened.txt");
    let _application = TestApplication::register(&opened);
    let pages = Pages::serve(&[("/links.html", LINKS)]);
    let mut browser = Browser::start(&[pages.url("/links.html")]);

    browser.click_page("#app");
    let state = browser.wait_for("the question", |state| {
        state["dialog"]["kind"] == "ExternalUrl"
    });
    assert_eq!(
        state["dialog"]["application"],
        json!("Windows Command Processor")
    );
    assert!(!opened.exists());
    browser.answer("external_url", json!({ "accept": true }));
    browser.wait_for("the application to open", |_| {
        std::fs::read_to_string(&opened).is_ok_and(|text| !text.is_empty())
    });
    let link = std::fs::read_to_string(&opened).expect("the application's file");
    assert_eq!(link.trim(), r#""lazybird-test:hello%22%20--argument""#);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn reading_the_clipboard_waits_for_the_paste_button() {
    let pages = Pages::serve(&[("/clipboard.html", CLIPBOARD)]);
    let mut browser = Browser::start(&[pages.url("/clipboard.html")]);

    // The engine asks only when the system clipboard has text. The test does not change the clipboard.
    browser.click_page("#read");
    browser.wait_for("the Paste button (the clipboard must hold text)", |state| {
        state["paste_prompt"]["enabled"] == true
    });
    browser.answer("paste", json!({ "accept": false }));
    browser.wait_for_eval("document.title", json!("refused: NotAllowedError"));

    browser.click_page("#read");
    browser.wait_for("the Paste button", |state| {
        state["paste_prompt"]["enabled"] == true
    });
    browser.answer("paste", json!({ "accept": true }));
    browser.wait_for_eval("document.title", json!("read"));
}

// Ladybird reaches no security keys on Windows, so it rejects the request without a prompt.
#[cfg(not(windows))]
#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn cancelling_a_passkey_sign_in_rejects_the_pages_request() {
    const PASSKEY: &str = r#"<!doctype html><title>passkey</title>
<button id=get onclick="navigator.credentials.get({ publicKey: { challenge: new Uint8Array(32), rpId: 'localhost' } }).then(() => document.title = 'signed in', e => document.title = 'get: ' + e.name)">Sign in</button>"#;

    let pages = Pages::serve(&[("/passkey.html", PASSKEY)]);
    let mut browser = Browser::start(&[pages.url("/passkey.html")]);
    browser.click_page("#get");
    let state = browser.wait_for("a step of the sign-in", |state| {
        state["passkey"].is_string()
    });
    assert!(
        state["passkey"]
            .as_str()
            .is_some_and(|step| step.starts_with("SecurityKey")),
        "with no passkey kept, the browser asks for a security key: {}",
        state["passkey"]
    );
    browser.answer("passkey", json!(null));
    browser.wait_for_eval("document.title", json!("get: NotAllowedError"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_dialog_names_the_frame_that_asks() {
    let frames = Pages::serve(&[("/frame.html", ALERT)]);
    // `localhost` and `127.0.0.1` are two sites.
    let origin = frames.url("").replace("localhost", "127.0.0.1");
    for (frame, title) in [
        (
            format!("src='{origin}/frame.html'"),
            format!("An embedded page at {origin} says"),
        ),
        (
            "sandbox='allow-scripts allow-modals' srcdoc='<button onclick=\"alert(1)\">Ask</button>'"
                .into(),
            "This document says".into(),
        ),
    ] {
        let page = format!("<!doctype html><title>page</title><iframe {frame}></iframe>");
        let pages = Pages::serve(&[("/page.html", &page)]);
        let mut browser = Browser::start(&[pages.url("/page.html")]);
        browser.click_in_frame("iframe");
        let state = browser.wait_for("the dialog", |state| !state["dialog"].is_null());
        assert_eq!(state["dialog"]["title"], json!(title));
    }
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_confirm_dialog_answers_the_page() {
    let pages = Pages::serve(&[("/alert.html", ALERT)]);
    let mut browser = Browser::start(&[pages.url("/alert.html")]);
    browser.click_page("#ask");
    let state = browser.wait_for("the dialog", |state| state["dialog"]["kind"] == "Confirm");
    assert_eq!(state["dialog"]["message"], json!("Sure?"));
    browser.answer("dialog", json!({ "accept": true }));
    browser.wait_for_eval("document.title", json!("yes"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_controls_of_a_page_take_what_the_user_picks() {
    let pages = Pages::serve(&[("/controls.html", CONTROLS)]);
    let mut browser = Browser::start(&[pages.url("/controls.html")]);

    browser.click_page("#bird");
    let state = browser.wait_for("the options", |state| !state["menu"].is_null());
    assert_eq!(state["menu"], json!(["Robin", "Heron"]));
    browser.request(json!({ "op": "key", "keys": "down enter" }));
    browser.wait_for_eval("document.querySelector('#bird').value", json!("heron"));

    browser.click_page("#pick-time");
    browser.wait_for("the time picker", |state| state["dialog"]["type"] == "time");
    browser.request(json!({ "op": "key", "keys": "secondary-a" }));
    browser.request(json!({ "op": "type", "text": "2:05 pm" }));
    browser.request(json!({ "op": "key", "keys": "enter" }));
    browser.wait_for_eval("document.querySelector('#time').value", json!("14:05"));

    browser.click_page("#color");
    browser.wait_for("the color picker", |state| {
        state["dialog"]["kind"] == "Color"
    });
    browser.answer("dialog", json!({ "accept": false }));
    browser.wait_for("the color picker to close", |state| {
        state["dialog"].is_null()
    });
    browser.wait_for_eval("document.querySelector('#color').value", json!("#112233"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_color_picker_closes_when_the_page_removes_its_frame() {
    let pages = Pages::serve(&[("/frame.html", COLOR_FRAME)]);
    let mut browser = Browser::start(&[pages.url("/frame.html")]);
    browser.wait_for_eval(
        "String(document.querySelector('#frame').contentDocument.querySelector('input') !== null)",
        json!(true),
    );
    browser.click_page("#frame");
    browser.wait_for("the color picker", |state| {
        state["dialog"]["kind"] == "Color"
    });
    browser.eval("document.querySelector('#frame').remove()");
    browser.wait_for("the color picker to close", |state| {
        state["dialog"].is_null()
    });
}
