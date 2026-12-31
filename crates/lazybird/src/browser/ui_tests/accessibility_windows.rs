use gpui::{TestAppContext, accesskit::Role};

use super::BrowserTest;
use crate::engine::Command;

#[gpui::test]
fn a_screen_reader_gets_the_location_bar_without_the_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.start_screen_reader();

    let tree = test.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::TextInput)
    );
    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Document)
    );
    assert!(
        !test
            .commands()
            .iter()
            .any(|command| matches!(command, Command::RequestAccessibilityTree(_)))
    );
}
