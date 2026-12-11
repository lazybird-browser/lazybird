use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{ClipboardContent, Command, EngineEvent};

#[gpui::test]
fn the_engine_reads_what_it_wrote_to_the_clipboard(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::WriteClipboard(ClipboardContent::Text(
        "copied text".into(),
    )));
    test.send(EngineEvent::ReadClipboard(7));
    assert_eq!(
        test.commands(),
        [Command::ClipboardRead {
            request: 7,
            text: Some("copied text".into()),
        }]
    );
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
        }]
    );
}
