use gpui::TestAppContext;

use super::{BrowserTest, engine_state::watch_quit};
use crate::{
    browser::Privacy,
    engine::{Command, Dialog, DialogKind, DialogSpeaker, EngineEvent, TabId},
};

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

pub(super) fn ask_to_stay(tab: TabId) -> EngineEvent {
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

#[gpui::test]
fn a_window_closes_after_every_page_agreed(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, THREE_PAGES);
    test.open_other_window("https://example.com/other", Privacy::Normal);
    let tabs = test.tabs();
    let [first, second, shown] = tabs[..3] else {
        panic!("three tabs are open: {tabs:?}");
    };
    test.set_asks_before_closing(first);
    test.set_asks_before_closing(second);
    test.commands();

    test.press_close_button();
    assert_eq!(asked_and_closed(&mut test), (vec![first], vec![]));
    assert_eq!(test.active_tab(), first, "the tab that asks shows");
    test.send(answer(first, true));
    assert_eq!(
        asked_and_closed(&mut test),
        (vec![second], vec![]),
        "the tab stays until the other page agrees"
    );
    test.send(ask_to_stay(second));
    test.press_close_button();
    assert_eq!(asked_and_closed(&mut test), (vec![], vec![]));
    test.send(answer(second, false));
    assert_eq!(asked_and_closed(&mut test), (vec![], vec![]));
    assert_eq!(test.tabs(), tabs, "the window keeps every tab");
    assert_eq!(test.active_tab(), second, "the page with the draft shows");

    test.update(|browser, window, cx| browser.activate_tab(shown, window, cx));
    test.press_close_button();
    test.send(answer(first, true));
    assert_eq!(asked_and_closed(&mut test), (vec![first, second], vec![]));
    test.send(answer(second, true));
    assert_eq!(asked_and_closed(&mut test), (vec![], tabs));
    assert_eq!(test.windows().len(), 1);
}

#[gpui::test]
fn a_page_that_changed_after_it_agreed_asks_again_before_the_window_closes(
    cx: &mut TestAppContext,
) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    test.open_other_window("https://example.com/other", Privacy::Normal);
    let tabs = test.tabs();
    test.set_asks_before_closing(tabs[0]);
    test.set_asks_before_closing(tabs[1]);
    test.commands();

    test.press_close_button();
    test.send(answer(tabs[0], true));
    assert_eq!(asked_and_closed(&mut test), (tabs.clone(), vec![]));
    test.set_still_agrees_to_close(tabs[0], false);
    test.send(answer(tabs[1], true));
    assert_eq!(asked_and_closed(&mut test), (vec![tabs[0]], vec![]));
    assert_eq!(test.active_tab(), tabs[0]);

    test.set_still_agrees_to_close(tabs[0], true);
    test.send(answer(tabs[0], true));
    assert_eq!(asked_and_closed(&mut test), (vec![], tabs));
    assert_eq!(test.windows().len(), 1);
}

#[gpui::test]
fn a_page_that_changed_after_it_agreed_asks_again_before_the_app_quits(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let other_window = test.open_other_window("https://example.com/other", Privacy::Normal);
    let tab = test.active_tab();
    let other = test.tabs_of(other_window)[0];
    test.set_asks_before_closing(tab);
    test.set_asks_before_closing(other);
    test.commands();

    test.keys("secondary-q");
    let first = asked_and_closed(&mut test).0[0];
    let second = if first == tab { other } else { tab };
    test.send(answer(first, true));
    test.set_still_agrees_to_close(first, false);
    test.send(answer(second, true));
    assert!(!quit.get());
    assert_eq!(
        asked_and_closed(&mut test),
        (vec![second, first], vec![]),
        "only the page that changed asks again"
    );

    test.send(answer(first, false));
    assert!(!quit.get());
    assert_eq!(asked_and_closed(&mut test), (vec![], vec![]));

    test.set_still_agrees_to_close(first, true);
    test.keys("secondary-q");
    test.send(answer(first, true));
    test.send(answer(second, true));
    assert!(quit.get());
}

#[gpui::test]
fn a_window_without_drafts_closes_at_once(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.open_other_window("https://example.com/other", Privacy::Normal);
    test.press_close_button();
    assert_eq!(test.windows().len(), 1);
}

#[gpui::test]
fn the_app_quits_after_the_pages_of_every_window_agreed(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let other_window = test.open_other_window("https://example.com/other", Privacy::Private);
    let tabs = test.tabs();
    let other = test.tabs_of(other_window)[0];
    test.set_asks_before_closing(tabs[0]);
    test.set_asks_before_closing(other);
    test.commands();

    // The windows ask in turn, and either can be the one that the user works in.
    let ask = |test: &mut BrowserTest| {
        test.keys("secondary-q");
        let (asked, closed) = asked_and_closed(test);
        assert_eq!((asked.len(), closed.len()), (1, 0));
        asked[0]
    };
    let first = ask(&mut test);
    let second = if first == other { tabs[0] } else { other };
    test.send(answer(first, true));
    assert_eq!(asked_and_closed(&mut test), (vec![second], vec![]));
    test.send(answer(second, false));
    assert!(!quit.get());
    assert_eq!(asked_and_closed(&mut test), (vec![], vec![]));
    assert_eq!(test.windows().len(), 2);

    assert_eq!(ask(&mut test), first, "a new request asks every page again");
    test.send(answer(first, true));
    if second == other {
        assert_eq!(
            test.active_tab(),
            tabs[1],
            "the saved session keeps the tab that the user had in front"
        );
    }
    assert!(!quit.get());
    test.send(answer(second, true));
    assert!(quit.get());
}

#[gpui::test]
fn the_app_quits_at_once_without_drafts(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-q");
    assert!(quit.get());
}

#[gpui::test]
fn quitting_goes_on_when_the_tab_that_asked_is_gone(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tab = test.active_tab();
    test.set_asks_before_closing(tab);
    test.keys("secondary-q");
    assert!(!quit.get());
    test.send(EngineEvent::TabClosed(tab));
    assert!(quit.get());
}
