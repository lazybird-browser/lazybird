//! The tests call the window's text input as the system's input method does. GPUI's test window has no input method.

use gpui::{EntityInputHandler as _, TestAppContext};

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, InputMethodState, TabId};

fn text_commands(commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                Command::SetMarkedText { .. }
                    | Command::CommitText { .. }
                    | Command::UnmarkText(_)
                    | Command::KeyEvent { .. }
            )
        })
        .collect()
}

fn marked(tab: TabId, text: &str) -> Command {
    Command::SetMarkedText {
        tab,
        text: text.into(),
    }
}

fn committed(tab: TabId, text: &str) -> Command {
    Command::CommitText {
        tab,
        text: text.into(),
    }
}

impl BrowserTest {
    /// The user works in a text field of the page.
    fn in_text_field(cx: &mut TestAppContext, urls: &[&str]) -> (Self, TabId) {
        let mut test = Self::new(cx, urls);
        let tab = test.active_tab();
        test.update(|browser, window, cx| browser.focus_page(window, cx));
        test.set_field_takes_text(tab, true);
        test.commands();
        (test, tab)
    }

    fn set_field_takes_text(&mut self, tab: TabId, enabled: bool) {
        self.send(EngineEvent::InputMethodState(
            tab,
            InputMethodState {
                enabled,
                sensitive: false,
                caret: None,
            },
        ));
    }

    fn mark(&mut self, text: &str) {
        self.update(|browser, window, cx| {
            browser.replace_and_mark_text_in_range(None, text, None, window, cx)
        });
    }

    fn commit(&mut self, text: &str) {
        self.update(|browser, window, cx| browser.replace_text_in_range(None, text, window, cx));
    }

    fn marked_range(&mut self) -> Option<std::ops::Range<usize>> {
        self.update(|browser, window, cx| browser.marked_text_range(window, cx))
    }
}

#[gpui::test]
fn composed_text_reaches_the_page_as_it_changes(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::in_text_field(cx, &["https://example.com"]);
    test.mark("に");
    test.mark("にほん");
    assert_eq!(test.marked_range(), Some(0..3));
    // The input method has the keys while it composes.
    test.keys("left");
    test.commit("日本");
    assert_eq!(
        text_commands(test.commands()),
        [
            marked(tab, "に"),
            marked(tab, "にほん"),
            committed(tab, "日本")
        ]
    );
    assert_eq!(test.marked_range(), None);

    test.keys("left");
    assert!(
        matches!(
            &text_commands(test.commands())[..],
            [Command::KeyEvent { tab: key_tab, .. }, ..] if *key_tab == tab
        ),
        "the page has the keys again"
    );
}

/// The system counts in UTF-16, where the emoji has two units.
#[gpui::test]
fn the_composed_text_is_counted_as_the_system_counts(cx: &mut TestAppContext) {
    let (mut test, _) = BrowserTest::in_text_field(cx, &["https://example.com"]);
    test.mark("a🐦b");
    assert_eq!(test.marked_range(), Some(0..4));
    let (text, caret) = test.update(|browser, window, cx| {
        let text = browser.text_for_range(1..3, &mut None, window, cx);
        let caret = browser.selected_text_range(false, window, cx);
        (text, caret.expect("the field has a caret").range)
    });
    assert_eq!(text.as_deref(), Some("🐦"));
    assert_eq!(caret, 4..4);
}

#[gpui::test]
fn deleting_the_composed_text_ends_the_composition(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::in_text_field(cx, &["https://example.com"]);
    test.mark("に");
    test.mark("");
    assert_eq!(
        text_commands(test.commands()),
        [marked(tab, "に"), marked(tab, "")]
    );
    assert_eq!(test.marked_range(), None);
}

#[gpui::test]
fn showing_another_tab_leaves_the_composed_text_in_the_page(cx: &mut TestAppContext) {
    let (mut test, tab) =
        BrowserTest::in_text_field(cx, &["https://a.example", "https://b.example"]);
    test.mark("にほん");
    test.commands();
    let other = test.tabs()[0];
    test.click(&format!("tab-{other}"));
    assert_eq!(text_commands(test.commands()), [Command::UnmarkText(tab)]);
    assert_eq!(test.marked_range(), None);
}

#[gpui::test]
fn text_goes_nowhere_without_a_field_that_takes_it(cx: &mut TestAppContext) {
    let (mut test, tab) = BrowserTest::in_text_field(cx, &["https://example.com"]);
    test.mark("に");
    test.commands();
    test.set_field_takes_text(tab, false);
    assert_eq!(test.marked_range(), None);
    test.mark("ほ");
    test.commit("本");
    assert_eq!(text_commands(test.commands()), []);
}
