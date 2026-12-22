use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, SharedDisplay, SharedDisplayKind, TabId, TabIndicators};

fn start_sharing(test: &mut BrowserTest, tab: TabId) {
    test.send(EngineEvent::DisplaySharing {
        tab,
        displays: vec![SharedDisplay {
            kind: SharedDisplayKind::Window,
            label: "Notes".to_owned(),
        }],
    });
    test.send(EngineEvent::TabIndicators {
        tab,
        indicators: TabIndicators {
            sharing_display: true,
            ..Default::default()
        },
        muted: false,
    });
}

fn stop_commands(commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .filter(|command| matches!(command, Command::StopSharingDisplay(_)))
        .collect()
}

#[gpui::test]
fn a_tab_sharing_a_window_shows_a_button_that_stops_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let button = format!("tab-stop-sharing-{tab}");
    assert!(
        !test.shows(&button),
        "a tab that shares nothing shows no button"
    );

    start_sharing(&mut test, tab);
    test.click(&button);
    assert_eq!(
        stop_commands(test.commands()),
        vec![Command::StopSharingDisplay(tab)]
    );

    test.send(EngineEvent::DisplaySharing {
        tab,
        displays: Vec::new(),
    });
    test.send(EngineEvent::TabIndicators {
        tab,
        indicators: TabIndicators::default(),
        muted: false,
    });
    assert!(!test.shows(&button));
}

#[gpui::test]
fn the_tab_menu_stops_sharing_only_while_the_tab_shares(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();

    test.right_click(&format!("tab-{tab}"));
    assert!(!test.menu_labels().contains(&"Stop Sharing".to_owned()));
    test.keys("escape");

    start_sharing(&mut test, tab);
    test.right_click(&format!("tab-{tab}"));
    test.choose_menu_item("Stop Sharing");
    assert_eq!(
        stop_commands(test.commands()),
        vec![Command::StopSharingDisplay(tab)]
    );
}
