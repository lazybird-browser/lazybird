use std::time::Duration;

use gpui::{Modifiers, TestAppContext, point, px};

use super::BrowserTest;
use crate::engine::{Command, TabSettings};

fn saved_tab_settings(commands: Vec<Command>) -> Vec<TabSettings> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::SetTabSettings(settings) => Some(settings),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn the_key_collapses_the_sidebar_to_icons_and_back(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    test.change_tab_settings(|_| {});
    let [first, _] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    assert!(test.shows(&format!("tab-{first}")));
    test.commands();

    test.keys("secondary-alt-s");
    assert!(!test.shows(&format!("tab-{first}")));
    test.click(&format!("rail-tab-{first}"));
    assert_eq!(test.active_tab(), first);
    test.wait(Duration::from_secs(1));
    let saved = saved_tab_settings(test.commands());
    assert_eq!(saved.len(), 1);
    assert!(!saved[0].vertical_tabs_expanded);

    test.keys("secondary-alt-s");
    assert!(test.shows(&format!("tab-{first}")));
    assert!(!test.shows(&format!("rail-tab-{first}")));
    test.wait(Duration::from_secs(1));
    assert!(saved_tab_settings(test.commands())[0].vertical_tabs_expanded);
}

#[gpui::test]
fn the_collapsed_sidebar_opens_over_the_page_while_the_pointer_rests_on_it(
    cx: &mut TestAppContext,
) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.change_tab_settings(|settings| settings.vertical_tabs_expanded = false);
    test.wait(Duration::from_millis(300));
    let tab = test.active_tab();
    let page = test.find("page-area").expect("the page shows");

    test.hover(&format!("rail-tab-{tab}"));
    assert!(!test.shows("sidebar-peek"), "the pointer may only pass by");
    test.wait(Duration::from_millis(200));
    assert!(test.shows("sidebar-peek"));
    assert_eq!(
        test.find("page-area"),
        Some(page),
        "the page keeps its size"
    );

    test.cx.simulate_mouse_move(
        page.bottom_right() - point(px(20.), px(20.)),
        None,
        Modifiers::none(),
    );
    assert!(!test.shows("sidebar-peek"));
}

#[gpui::test]
fn the_collapsed_sidebar_stays_closed_when_the_settings_say_so(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.change_tab_settings(|settings| {
        settings.vertical_tabs_expanded = false;
        settings.vertical_tabs_expand_on_hover = false;
    });
    let tab = test.active_tab();
    test.hover(&format!("rail-tab-{tab}"));
    test.wait(Duration::from_secs(1));
    assert!(!test.shows("sidebar-peek"));
}

#[gpui::test]
fn a_button_at_the_bottom_collapses_and_expands_the_sidebar(cx: &mut TestAppContext) {
    for everything_in_sidebar in [false, true] {
        let mut test = BrowserTest::new(cx, &["https://example.com"]);
        test.change_tab_settings(|settings| {
            settings.everything_in_sidebar = everything_in_sidebar;
        });
        let tab = test.active_tab();
        let expanded = test
            .find("toggle-sidebar-button")
            .expect("the button shows");
        assert!(expanded.top() > test.find("sidebar-end").unwrap().bottom());

        test.click("toggle-sidebar-button");
        test.wait(Duration::from_secs(1));
        assert!(test.shows(&format!("rail-tab-{tab}")));
        let collapsed = test.find("toggle-sidebar-button").unwrap();
        assert_eq!(collapsed.left(), expanded.left(), "the button stays");

        test.wait(Duration::from_secs(1));
        assert!(
            !test.shows("sidebar-peek"),
            "the sidebar does not open over the button"
        );
        test.click("toggle-sidebar-button");
        assert!(test.shows(&format!("tab-{tab}")));
    }
}

#[gpui::test]
fn the_sidebar_over_the_page_has_the_button_that_expands_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.change_tab_settings(|settings| settings.vertical_tabs_expanded = false);
    let tab = test.active_tab();
    test.hover(&format!("rail-tab-{tab}"));
    test.wait(Duration::from_secs(1));
    assert!(test.shows("sidebar-peek"));

    test.click("toggle-sidebar-button");
    assert!(!test.shows("sidebar-peek"));
    assert!(test.shows(&format!("tab-{tab}")));
}
