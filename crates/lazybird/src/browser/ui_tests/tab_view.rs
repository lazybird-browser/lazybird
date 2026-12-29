use gpui::{Modifiers, MouseButton, TestAppContext, point, px, size};

use super::{BrowserTest, closing::ask_to_stay};
use crate::engine::{Command, EngineEvent, TabId, TabSettings};

const THREE: [&str; 3] = [
    "https://a.example/",
    "https://b.example/",
    "https://c.example/",
];

impl BrowserTest {
    /// The tabs that the panel lists, from top to bottom.
    fn listed_tabs(&mut self) -> Vec<TabId> {
        let mut rows: Vec<_> = self
            .tabs()
            .into_iter()
            .filter_map(|tab| Some((self.find(&format!("tab-view-row-{tab}"))?.top(), tab)))
            .collect();
        rows.sort_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap());
        rows.into_iter().map(|(_, tab)| tab).collect()
    }
}

#[gpui::test]
fn the_button_opens_the_panel_beside_it_in_every_layout(cx: &mut TestAppContext) {
    type Change = fn(&mut TabSettings);
    let layouts: [(&str, Change); 5] = [
        ("strip", |settings| settings.vertical_tabs = false),
        ("left sidebar", |_| {}),
        ("right sidebar", |settings| {
            settings.vertical_tabs_on_right = true
        }),
        ("everything in the sidebar", |settings| {
            settings.everything_in_sidebar = true
        }),
        ("icons", |settings| settings.vertical_tabs_expanded = false),
    ];
    for (layout, change) in layouts {
        let mut test = BrowserTest::new(cx, &THREE);
        test.change_tab_settings(change);
        test.wait(std::time::Duration::from_secs(1));

        test.click("tab-view-button");
        let button = test.find("tab-view-button").unwrap();
        let panel = test.find("tab-view-panel").expect(layout);
        if layout == "strip" {
            assert!(panel.top() > button.bottom(), "{layout}");
            let first_tab = test.tabs()[0];
            let first_tab = test.find(&format!("strip-tab-{first_tab}")).unwrap();
            assert!(button.right() <= first_tab.left(), "{layout}");
        } else {
            assert!(panel.bottom() < button.top(), "{layout}");
        }
        assert_eq!(test.listed_tabs(), test.tabs(), "{layout}");

        test.click("tab-view-button");
        assert!(!test.shows("tab-view-panel"), "{layout}");
    }
}

#[gpui::test]
fn the_search_finds_tabs_by_title_and_address(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let [a, b, _] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.load(a, "https://a.example/", "Drinking bird");
    test.keys("secondary-shift-a");

    test.type_text("BIRD drink");
    assert_eq!(test.listed_tabs(), [a]);
    test.keys("secondary-a");
    test.type_text("b.example");
    assert_eq!(test.listed_tabs(), [b]);
    test.keys("enter");
    assert_eq!(test.active_tab(), b);
    assert!(!test.shows("tab-view-panel"));

    test.keys("secondary-shift-a");
    assert_eq!(test.listed_tabs().len(), 3, "the search starts over");
    test.type_text("nothing");
    assert!(test.shows("tab-view-no-match"));
    test.keys("down enter");
    assert_eq!(test.active_tab(), b);
}

#[gpui::test]
fn new_tab_pages_are_left_out(cx: &mut TestAppContext) {
    const CUSTOM: &str = "https://start.example/";
    let mut test = BrowserTest::new(cx, &[THREE[0], "about:newtab", CUSTOM, THREE[1]]);
    test.send(EngineEvent::NewTabPage(CUSTOM.into()));
    let [a, new_tab, custom, b] = test.tabs()[..] else {
        panic!("four tabs are open");
    };
    test.change_url(custom, &format!("{CUSTOM}#weather"));
    test.update(|browser, window, cx| browser.activate_tab(new_tab, window, cx));
    test.keys("secondary-shift-a");
    assert_eq!(test.listed_tabs(), [a, b]);
    test.keys("down enter");
    assert_eq!(test.active_tab(), b, "the keyboard starts at the first tab");

    test.change_url(new_tab, THREE[2]);
    test.keys("secondary-shift-a");
    assert_eq!(test.listed_tabs(), [a, new_tab, b]);
}

#[gpui::test]
fn a_window_with_only_a_new_tab_page_lists_nothing(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["about:newtab"]);
    test.keys("secondary-shift-a");
    assert!(test.listed_tabs().is_empty());
    assert!(test.shows("tab-view-no-match"));
    test.keys("down enter");
    assert!(test.shows("tab-view-panel"));
}

#[gpui::test]
fn the_arrow_keys_start_at_the_active_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    assert_eq!(test.active_tab(), c);
    test.keys("secondary-shift-a up enter");
    assert_eq!(test.active_tab(), b);
    test.keys("secondary-shift-a down down enter");
    assert_eq!(test.active_tab(), a);
}

#[gpui::test]
fn a_click_shows_the_tab_and_closes_the_panel(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let first = test.tabs()[0];
    test.click("tab-view-button");
    test.click(&format!("tab-view-row-{first}"));
    assert_eq!(test.active_tab(), first);
    assert!(!test.shows("tab-view-panel"));
}

#[gpui::test]
fn tabs_close_from_the_panel_which_stays_open(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.update(|browser, _, cx| browser.set_tab_pinned(a, true, cx));
    test.click("tab-view-button");
    assert!(!test.shows(&format!("tab-view-close-{a}")));
    let middle_click = |test: &mut BrowserTest, tab| {
        test.click_with(
            &format!("tab-view-row-{tab}"),
            MouseButton::Middle,
            Modifiers::none(),
        )
    };
    middle_click(&mut test, a);
    assert_eq!(test.listed_tabs(), [a, b, c], "a pinned tab stays");

    test.click(&format!("tab-view-close-{c}"));
    assert_eq!(test.listed_tabs(), [a, b]);
    middle_click(&mut test, b);
    assert_eq!(test.listed_tabs(), [a]);
    test.type_text("b.example");
    assert!(
        test.shows("tab-view-no-match"),
        "the search keeps the keyboard"
    );
}

#[gpui::test]
fn a_page_that_asks_before_closing_shows_its_question(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let first = test.tabs()[0];
    test.set_asks_before_closing(first);
    test.click("tab-view-button");
    test.hover(&format!("tab-view-row-{first}"));
    test.click(&format!("tab-view-close-{first}"));
    test.send(ask_to_stay(first));
    assert_eq!(test.active_tab(), first);
    assert!(!test.shows("tab-view-panel"));
}

#[gpui::test]
fn the_menu_of_a_tab_opens_over_the_panel(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let first = test.tabs()[0];
    test.click("tab-view-button");
    test.right_click(&format!("tab-view-row-{first}"));
    let menu = test
        .read(|browser, _| browser.page_popup_bounds())
        .expect("the menu is open");
    test.commands();
    test.cx
        .simulate_click(menu.origin + point(px(30.), px(16.)), Modifiers::none());
    test.cx.run_until_parked_with_frame();
    assert!(test.commands().contains(&Command::Reload(first)));
    assert!(test.shows("tab-view-panel"));
    test.type_text("a.example");
    assert_eq!(test.listed_tabs(), [first], "the search has the keyboard");
}

#[gpui::test]
fn a_tab_of_a_group_shows_its_color_and_is_found_by_its_name(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    let group = test.group_tabs(b, a);
    test.update(|browser, _, cx| {
        browser.group_mut(group).unwrap().name = "Research".into();
        // The list has the tabs of a folded group too.
        browser.toggle_group_collapsed(group, cx);
    });
    test.click("tab-view-button");
    assert_eq!(test.listed_tabs(), [a, b, c]);
    for (tab, in_group) in [(a, true), (b, true), (c, false)] {
        assert_eq!(test.shows(&format!("tab-view-group-{tab}")), in_group);
    }
    test.type_text("research");
    assert_eq!(test.listed_tabs(), [a, b]);
}

#[gpui::test]
fn the_panel_closes_when_the_user_turns_to_something_else(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    for keys in ["escape", "secondary-shift-a", "secondary-l", "ctrl-tab"] {
        test.keys("secondary-shift-a");
        assert!(test.shows("tab-view-panel"), "{keys}");
        test.keys(keys);
        assert!(!test.shows("tab-view-panel"), "{keys}");
    }

    test.click("tab-view-button");
    let page = test.find("page-area").unwrap();
    let position = page.bottom_right() - point(px(10.), px(10.));
    test.cx.simulate_click(position, Modifiers::none());
    assert!(!test.shows("tab-view-panel"));
}

#[gpui::test]
fn many_tabs_fit_in_a_small_window(cx: &mut TestAppContext) {
    let urls: Vec<String> = (0..40).map(|n| format!("https://{n}.example/")).collect();
    let urls: Vec<&str> = urls.iter().map(String::as_str).collect();
    for vertical_tabs in [false, true] {
        let mut test = BrowserTest::new(cx, &urls);
        test.change_tab_settings(|settings| settings.vertical_tabs = vertical_tabs);
        test.resize(size(px(640.), px(400.)));
        test.click("tab-view-button");
        let panel = test.find("tab-view-panel").unwrap();
        let button = test.find("tab-view-button").unwrap();
        assert!(panel.top() >= px(0.) && panel.bottom() <= px(400.));
        assert!(panel.left() >= px(0.) && panel.right() <= px(640.));
        assert!(!panel.intersects(&button));
        let active = test.active_tab();
        let row = test.find(&format!("tab-view-row-{active}")).unwrap();
        assert!(
            panel.contains(&row.center()),
            "the list scrolls to the active tab"
        );
    }
}
