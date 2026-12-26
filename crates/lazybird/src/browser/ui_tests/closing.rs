use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, Dialog, DialogKind, DialogSpeaker, EngineEvent, TabId};

const THREE_PAGES: &[&str] = &[
    "https://example.com",
    "https://example.org",
    "https://example.net",
];

/// The tabs that the engine was told to ask, and those it was told to close.
fn asked_and_closed(test: &mut BrowserTest) -> (Vec<TabId>, Vec<TabId>) {
    let (mut asked, mut closed) = (Vec::new(), Vec::new());
    for command in test.commands() {
        match command {
            Command::AskToCloseTab(tab) => asked.push(tab),
            Command::CloseTab { tab, .. } => closed.push(tab),
            _ => {}
        }
    }
    (asked, closed)
}

fn ask_to_stay(tab: TabId) -> EngineEvent {
    EngineEvent::Dialog(
        tab,
        Dialog {
            kind: DialogKind::BeforeUnload,
            speaker: DialogSpeaker::Page,
            message: String::new(),
            default_text: String::new(),
        },
    )
}

fn answer(tab: TabId, may_close: bool) -> EngineEvent {
    EngineEvent::CloseAnswered { tab, may_close }
}

fn close_others(test: &mut BrowserTest, tab: TabId) {
    test.right_click(&format!("tab-{tab}"));
    test.choose_menu_item("Close Other Tabs");
}

#[gpui::test]
fn a_tab_waits_for_its_page_to_let_it_close(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tab = test.active_tab();
    test.set_asks_before_closing(tab);
    test.commands();
    test.keys("secondary-w");
    assert_eq!(asked_and_closed(&mut test), (vec![tab], vec![]));

    test.send(ask_to_stay(tab));
    test.keys("secondary-w");
    assert!(test.shows("dialog-cancel"), "the page still asks");
    assert_eq!(asked_and_closed(&mut test), (vec![], vec![]));

    test.click("dialog-cancel");
    test.send(answer(tab, false));
    assert!(test.tabs().contains(&tab));
    assert_eq!(asked_and_closed(&mut test), (vec![], vec![]));

    test.keys("secondary-w");
    test.send(answer(tab, true));
    assert!(!test.tabs().contains(&tab));
    assert_eq!(asked_and_closed(&mut test), (vec![tab], vec![tab]));
}

#[gpui::test]
fn the_tabs_that_close_together_ask_one_after_another(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, THREE_PAGES);
    test.keys("secondary-t");
    let kept = test.active_tab();
    let tabs = test.tabs();
    let [first, second, silent] = tabs[..3] else {
        panic!("four tabs are open: {tabs:?}");
    };
    test.set_asks_before_closing(first);
    test.set_asks_before_closing(second);
    test.commands();

    close_others(&mut test, kept);
    assert_eq!(
        asked_and_closed(&mut test),
        (vec![first], vec![silent]),
        "a page with nothing to ask closes at once"
    );
    assert_eq!(test.active_tab(), first, "the tab that asks shows");

    test.send(answer(first, false));
    assert_eq!(asked_and_closed(&mut test), (vec![second], vec![]));
    assert_eq!(test.active_tab(), second);

    test.send(answer(second, true));
    assert_eq!(asked_and_closed(&mut test), (vec![], vec![second]));
    assert_eq!(test.tabs(), [first, kept]);
    assert_eq!(test.active_tab(), kept, "the tab from before shows again");
}

#[gpui::test]
fn the_next_tab_asks_when_the_one_that_asked_is_gone(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, THREE_PAGES);
    let tabs = test.tabs();
    test.set_asks_before_closing(tabs[0]);
    test.set_asks_before_closing(tabs[1]);
    test.commands();
    close_others(&mut test, tabs[2]);
    assert_eq!(asked_and_closed(&mut test), (vec![tabs[0]], vec![]));
    test.send(EngineEvent::TabClosed(tabs[0]));
    assert_eq!(asked_and_closed(&mut test), (vec![tabs[1]], vec![]));
}

#[gpui::test]
fn an_alert_does_not_keep_a_tab_open(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.set_asks_before_closing(tab);
    test.send(EngineEvent::Dialog(
        tab,
        Dialog {
            kind: DialogKind::Alert,
            speaker: DialogSpeaker::Page,
            message: "Hello".into(),
            default_text: String::new(),
        },
    ));
    test.commands();
    test.keys("secondary-w");
    let commands = test.commands();
    let closed = commands
        .iter()
        .position(|command| matches!(command, Command::DialogClosed { .. }));
    let asked = commands
        .iter()
        .position(|command| *command == Command::AskToCloseTab(tab));
    assert!(
        matches!((closed, asked), (Some(closed), Some(asked)) if closed < asked),
        "{commands:#?}"
    );
}
