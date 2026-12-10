//! Tooltips and the messages of form controls.

use std::time::Duration;

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{EngineEvent, TabId};

fn tooltip(tab: TabId, text: Option<&str>) -> EngineEvent {
    EngineEvent::TooltipChanged {
        tab,
        position: (40., 40.),
        text: text.map(str::to_owned),
    }
}

#[gpui::test]
fn a_tooltip_shows_once_the_pointer_rests(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(tooltip(tab, Some("Details")));
    assert!(!test.shows("tooltip"));
    test.wait(Duration::from_millis(400));
    assert!(!test.shows("tooltip"));
    test.wait(Duration::from_millis(400));
    assert!(test.shows("tooltip"));

    test.send(tooltip(tab, None));
    assert!(!test.shows("tooltip"));
}

#[gpui::test]
fn the_same_title_again_keeps_the_tooltip(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(tooltip(tab, Some("Details")));
    test.wait(Duration::from_secs(1));
    test.send(tooltip(tab, Some("Details")));
    assert!(
        test.shows("tooltip"),
        "moving within the element keeps the tooltip"
    );
}

#[gpui::test]
fn a_form_controls_message_shows_until_the_user_types(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ValidationMessage {
        tab,
        position: (40., 40.),
        message: "Fill out this field.".into(),
    });
    assert!(test.shows("validation-message"));
    test.keys("a");
    assert!(!test.shows("validation-message"));
}

#[gpui::test]
fn a_form_controls_message_goes_away_by_itself(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ValidationMessage {
        tab,
        position: (40., 40.),
        message: "Fill out this field.".into(),
    });
    test.wait(Duration::from_secs(4));
    assert!(test.shows("validation-message"));
    test.wait(Duration::from_secs(2));
    assert!(!test.shows("validation-message"));
}
