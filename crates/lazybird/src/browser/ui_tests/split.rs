use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::Command;

/// The tests show pages as the window does where there is no native view: as copies of their frames.
#[gpui::test]
fn each_pane_of_a_split_shows_the_frames_of_its_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.keys("secondary-\\");
    assert!(test.shows("split"));
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::SetSplitTab { tab: Some(tab), .. } if *tab == first)),
        "the first tab shows in the second pane"
    );

    test.frame(first, 40, 30);
    test.frame(second, 40, 30);
    assert!(test.has_frame(first));
    assert!(test.has_frame(second));
}

#[gpui::test]
fn a_click_in_the_second_pane_goes_to_its_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let first = test.tabs()[0];
    test.keys("secondary-\\");
    test.commands();

    // GPUI reports a change of focus only in the active window.
    test.update(|_, window, _| window.activate_window());
    test.click_across("split", 0.75);
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::MouseEvent { tab, .. } if *tab == first))
    );
    // GPUI reports the change of focus when the window draws.
    assert!(test.shows("split"));
    assert_eq!(test.active_tab(), first);
}

#[gpui::test]
fn the_tabs_of_a_split_share_a_row_in_the_tab_list(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    assert!(!test.shows("split-tabs"));

    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Open in Split View");
    assert_eq!(
        test.tabs(),
        [b, c, a],
        "the tab moves beside the active tab"
    );
    let row = test
        .find("split-tabs")
        .expect("the split's tabs share a row");
    let left = test
        .find(&format!("tab-{c}"))
        .expect("the active tab shows");
    let right = test.find(&format!("tab-{a}")).expect("the other tab shows");
    assert!(row.contains(&left.center()) && row.contains(&right.center()));
    assert_eq!(left.top(), right.top());
    assert!(
        left.right() <= right.left(),
        "the left pane's tab comes first"
    );

    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Close Split View");
    assert!(!test.shows("split-tabs"));
}

#[gpui::test]
fn the_active_tab_opens_a_split_with_the_tab_shown_before_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, _, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.click(&format!("tab-{a}"));
    test.click(&format!("tab-{c}"));
    test.commands();

    test.right_click(&format!("tab-{c}"));
    test.choose_menu_item("Open in Split View");
    assert!(
        test.commands().iter().any(
            |command| matches!(command, Command::SetSplitTab { tab: Some(tab), .. } if *tab == a)
        ),
        "the tab shown before pairs with the active tab"
    );
    assert!(test.shows("split-tabs"));
}

fn split_tabs(commands: Vec<Command>) -> Vec<Option<crate::engine::TabId>> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::SetSplitTab { tab, .. } => Some(tab),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_split_waits_while_another_tab_shows_and_comes_back_with_either_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Open in Split View");
    assert_eq!(split_tabs(test.commands()), [Some(a)]);

    test.click(&format!("tab-{b}"));
    let commands = test.commands();
    let mut active: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            Command::SetTabActive { tab, active } => Some((*tab, *active)),
            _ => None,
        })
        .collect();
    active.sort();
    assert_eq!(
        active,
        [(a, false), (b, true), (c, false)],
        "only the other tab shows"
    );
    assert_eq!(split_tabs(commands), [None]);
    assert!(!test.shows("split"), "the other tab shows alone");
    assert!(
        test.shows("split-tabs"),
        "the split keeps its row in the tab list"
    );

    test.click(&format!("tab-{a}"));
    assert_eq!(split_tabs(test.commands()), [Some(a)]);
    assert!(test.shows("split"));
    assert_eq!(
        test.active_tab(),
        a,
        "the clicked tab of the split is the active one"
    );

    test.click(&format!("tab-{b}"));
    test.click(&format!("tab-{c}"));
    assert_eq!(split_tabs(test.commands()), [None, Some(a)]);
    assert_eq!(test.active_tab(), c);
}

#[gpui::test]
fn closing_a_split_that_waits_separates_its_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Open in Split View");
    test.click(&format!("tab-{b}"));
    test.commands();

    test.right_click(&format!("tab-{c}"));
    test.choose_menu_item("Close Split View");
    assert!(!test.shows("split-tabs"));
    test.click(&format!("tab-{c}"));
    assert_eq!(split_tabs(test.commands()), []);
    assert!(!test.shows("split"));
}

impl BrowserTest {
    /// Drops the tab on the upper edge of the target, before it, or on its middle.
    fn drag_tab(&mut self, tab: crate::engine::TabId, target: &str, onto_middle: bool) {
        let from = self.center_of(&format!("tab-{tab}"));
        let bounds = self.find(target).expect("the target shows");
        let to = if onto_middle {
            bounds.center()
        } else {
            bounds.center() - gpui::point(gpui::px(0.), bounds.size.height / 3.)
        };
        self.drag(from, to);
    }
}

#[gpui::test]
fn dragging_a_tab_out_of_a_split_ends_the_split(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Open in Split View");
    test.commands();

    test.drag_tab(a, &format!("tab-{b}"), false);
    assert_eq!(test.tabs(), [a, b, c]);
    assert_eq!(split_tabs(test.commands()), [None]);
    assert!(!test.shows("split"));
    assert!(!test.shows("split-tabs"));
    test.click(&format!("tab-{a}"));
    assert_eq!(
        split_tabs(test.commands()),
        [],
        "the split does not come back"
    );
}

#[gpui::test]
fn a_tab_dropped_on_a_tab_of_a_split_takes_its_place(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Open in Split View");
    assert_eq!(test.tabs(), [b, c, a]);
    test.commands();

    test.drag_tab(b, &format!("tab-{a}"), true);
    assert_eq!(
        test.tabs(),
        [c, b, a],
        "the replaced tab stays beside the split"
    );
    assert_eq!(split_tabs(test.commands()).last(), Some(&Some(b)));
    assert_eq!(test.active_tab(), c, "the tab that was active stays active");
    let row = test.find("split-tabs").expect("the split keeps its row");
    let dropped = test
        .find(&format!("tab-{b}"))
        .expect("the dropped tab shows");
    assert!(row.contains(&dropped.center()));
}

#[gpui::test]
fn the_tab_that_shows_dropped_on_a_split_that_waits_shows_the_split(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Open in Split View");
    test.click(&format!("tab-{b}"));
    assert!(!test.shows("split"));
    test.commands();

    test.drag_tab(b, &format!("tab-{a}"), true);
    assert_eq!(test.tabs(), [c, b, a]);
    assert!(
        test.shows("split"),
        "the split shows with the tab that showed"
    );
    assert_eq!(split_tabs(test.commands()).last(), Some(&Some(b)));
    assert_eq!(test.active_tab(), b);
}

#[gpui::test]
fn dragging_a_tab_of_a_split_onto_the_other_swaps_their_sides(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let [a, b, c] = test.tabs()[..] else {
        panic!("three tabs are open");
    };
    test.right_click(&format!("tab-{a}"));
    test.choose_menu_item("Open in Split View");
    assert_eq!(test.tabs(), [b, c, a]);
    test.commands();

    test.drag_tab(a, &format!("tab-{c}"), true);
    assert_eq!(test.tabs(), [b, a, c], "the tabs trade places in the list");
    assert_eq!(
        split_tabs(test.commands()).last(),
        Some(&Some(c)),
        "the other tab shows in the second pane"
    );
    assert!(test.shows("split"));
    assert!(test.shows("split-tabs"));
    assert_eq!(test.active_tab(), c, "the active tab stays active");
    let left = test.find(&format!("tab-{a}")).expect("the tab shows");
    let right = test.find(&format!("tab-{c}")).expect("the tab shows");
    assert!(
        left.right() <= right.left(),
        "the dragged tab is on the left"
    );
}
