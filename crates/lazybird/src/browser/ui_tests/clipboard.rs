use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{ClipboardContent, Command, EngineEvent, KeyEventKind};
use ladybird_sys as sys;

#[gpui::test]
fn the_engine_reads_what_it_wrote_to_the_clipboard(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::WriteClipboard(ClipboardContent::Text {
        text: "copied text".into(),
        web_custom_data: None,
    }));
    test.send(EngineEvent::ReadClipboard(7));
    assert_eq!(
        test.commands(),
        [Command::ClipboardRead {
            request: 7,
            text: Some("copied text".into()),
            web_custom_data: None,
        }]
    );
}

#[gpui::test]
fn the_engine_reads_the_data_of_a_pages_own_types(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    // The bytes are not UTF-8. A page can also copy data of its own types without any text.
    let web_custom_data = vec![0, 0xff, b'a'];
    for (text, text_read) in [("copied text", Some("copied text")), ("", None)] {
        test.send(EngineEvent::WriteClipboard(ClipboardContent::Text {
            text: text.into(),
            web_custom_data: Some(web_custom_data.clone()),
        }));
        test.send(EngineEvent::ReadClipboard(9));
        assert_eq!(
            test.commands(),
            [Command::ClipboardRead {
                request: 9,
                text: text_read.map(str::to_owned),
                web_custom_data: Some(web_custom_data.clone()),
            }]
        );
    }
}

#[gpui::test]
fn the_engine_reads_no_text_from_an_image_on_the_clipboard(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::WriteClipboard(ClipboardContent::Png(vec![
        0x89, b'P', b'N', b'G',
    ])));
    test.send(EngineEvent::ReadClipboard(8));
    assert_eq!(
        test.commands(),
        [Command::ClipboardRead {
            request: 8,
            text: None,
            web_custom_data: None,
        }]
    );
}

#[gpui::test]
fn the_page_gets_the_undo_and_redo_keys(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let key = |kind, modifiers| Command::KeyEvent {
        tab,
        kind,
        key: "z".into(),
        text: None,
        modifiers,
        repeat: false,
    };
    let secondary = if cfg!(target_os = "macos") {
        sys::LB_MOD_SUPER
    } else {
        sys::LB_MOD_CTRL
    };
    test.keys("secondary-z");
    assert_eq!(
        test.commands(),
        [
            key(KeyEventKind::Down, secondary),
            key(KeyEventKind::Up, secondary)
        ]
    );
    test.keys("secondary-shift-z");
    let redo = secondary | sys::LB_MOD_SHIFT;
    assert_eq!(
        test.commands(),
        [key(KeyEventKind::Down, redo), key(KeyEventKind::Up, redo)]
    );
}
