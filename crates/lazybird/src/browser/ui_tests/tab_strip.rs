use gpui::TestAppContext;

use super::BrowserTest;

impl BrowserTest {
    /// The settings put the tabs in a strip at the top of the window.
    fn with_tab_strip(cx: &mut TestAppContext, urls: &[&str]) -> Self {
        let mut test = Self::new(cx, urls);
        test.change_tab_settings(|settings| settings.vertical_tabs = false);
        test.commands();
        test
    }
}

const THREE: [&str; 3] = [
    "https://a.example",
    "https://b.example",
    "https://c.example",
];

#[gpui::test]
fn the_strip_shows_opens_and_closes_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    assert!(!test.shows(&format!("tab-{a}")), "the sidebar is gone");

    test.click(&format!("strip-tab-{a}"));
    assert_eq!(test.active_tab(), a);
    test.click(&format!("strip-close-tab-{a}"));
    assert_eq!(test.tabs(), [b, c]);

    test.click("strip-new-tab");
    let new = test.active_tab();
    assert_eq!(test.tabs(), [b, c, new]);
}

#[gpui::test]
fn dragging_a_tab_along_the_strip_moves_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    let from = test.find(&format!("strip-tab-{c}")).unwrap().center();
    let to = test.find(&format!("strip-tab-{a}")).unwrap().center();
    test.drag(from, to);
    assert_eq!(test.tabs(), [c, a, b]);
}

#[gpui::test]
fn a_pinned_tab_goes_first_and_narrow(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.right_click(&format!("strip-tab-{c}"));
    test.choose_menu_item("Pin");
    assert_eq!(test.tabs(), [c, a, b]);
    let pinned = test
        .find(&format!("strip-pinned-tab-{c}"))
        .expect("the pinned tab shows");
    let other = test.find(&format!("strip-tab-{a}")).unwrap();
    assert!(pinned.size.width < other.size.width);
    assert!(pinned.left() < other.left());
}

#[gpui::test]
fn a_click_on_a_group_in_the_strip_hides_its_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &THREE);
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    let group = test.group_tabs(b, a);
    test.click(&format!("tab-{c}"));
    test.change_tab_settings(|settings| settings.vertical_tabs = false);

    let header = format!("strip-group-{}", group.0);
    test.click(&header);
    for tab in [a, b] {
        assert!(!test.shows(&format!("strip-tab-{tab}")));
    }
    assert!(test.shows(&format!("strip-tab-{c}")));
    test.click(&header);
    for tab in [a, b] {
        assert!(test.shows(&format!("strip-tab-{tab}")));
    }
}
