use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, SessionHistoryEntry, TabId};

fn navigation(tab: TabId, can_go_back: bool, can_go_forward: bool) -> EngineEvent {
    EngineEvent::NavigationChanged {
        tab,
        can_go_back,
        can_go_forward,
    }
}

fn entry(step: i32, url: &str, title: Option<&str>) -> SessionHistoryEntry {
    SessionHistoryEntry {
        step,
        url: url.into(),
        title: title.map(Into::into),
    }
}

fn history_commands(commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                Command::QuerySessionHistory { .. } | Command::GoToHistoryStep { .. }
            )
        })
        .collect()
}

#[gpui::test]
fn a_right_click_on_back_lists_the_earlier_pages_and_goes_to_the_one_chosen(
    cx: &mut TestAppContext,
) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(navigation(tab, true, false));
    test.commands();

    test.right_click("back-button");
    assert_eq!(
        history_commands(test.commands()),
        vec![Command::QuerySessionHistory { tab, back: true }]
    );
    assert!(
        test.menu_labels().is_empty(),
        "the menu waits for the pages"
    );

    test.send(EngineEvent::SessionHistory {
        tab,
        back: true,
        entries: vec![
            entry(1, "https://example.com/second", Some("Second")),
            entry(0, "https://example.com/first", None),
        ],
    });
    assert_eq!(
        test.menu_labels(),
        vec![
            "Second".to_owned(),
            "https://example.com/first".to_owned(),
            "Show Full History".to_owned(),
        ]
    );

    test.choose_menu_item("https://example.com/first");
    assert_eq!(
        history_commands(test.commands()),
        vec![Command::GoToHistoryStep { tab, step: 0 }]
    );
}

#[gpui::test]
fn a_right_click_on_forward_lists_the_later_pages(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(navigation(tab, false, true));
    test.commands();

    test.right_click("forward-button");
    assert_eq!(
        history_commands(test.commands()),
        vec![Command::QuerySessionHistory { tab, back: false }]
    );
    test.send(EngineEvent::SessionHistory {
        tab,
        back: false,
        entries: vec![entry(2, "https://example.com/next", Some("Next"))],
    });
    test.choose_menu_item("Next");
    assert_eq!(
        history_commands(test.commands()),
        vec![Command::GoToHistoryStep { tab, step: 2 }]
    );
}

#[gpui::test]
fn a_disabled_button_shows_no_history(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.commands();

    test.right_click("back-button");
    test.right_click("forward-button");
    assert!(history_commands(test.commands()).is_empty());
}

#[gpui::test]
fn pages_that_nobody_asked_for_show_no_menu(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(navigation(tab, true, true));

    test.send(EngineEvent::SessionHistory {
        tab,
        back: true,
        entries: vec![entry(0, "https://example.com/first", None)],
    });
    assert!(test.menu_labels().is_empty());

    test.right_click("back-button");
    test.send(EngineEvent::SessionHistory {
        tab,
        back: false,
        entries: vec![entry(2, "https://example.com/next", None)],
    });
    assert!(
        test.menu_labels().is_empty(),
        "an answer for the other direction shows no menu"
    );
}
