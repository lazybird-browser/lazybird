use gpui::TestAppContext;

use super::BrowserTest;
use crate::{engine::TabId, tab_groups::GroupId};

impl BrowserTest {
    /// The user drops the first tab on the middle of the second, which puts both in one group.
    pub(super) fn group_tabs(&mut self, dragged: TabId, target: TabId) -> GroupId {
        let from = self
            .find(&format!("tab-{dragged}"))
            .expect("the dragged tab shows")
            .center();
        let to = self
            .find(&format!("tab-{target}"))
            .expect("the target tab shows")
            .center();
        self.drag(from, to);
        // The new group's settings open at the pointer, over the tabs.
        self.keys("escape");
        self.group_of(target).expect("the tabs make a group")
    }

    fn group_of(&mut self, tab: TabId) -> Option<GroupId> {
        self.read(|browser, _| browser.tabs[browser.tab_index(tab).expect("open")].group)
    }
}

#[gpui::test]
fn a_new_tab_opens_at_the_end_of_the_active_tab_s_group(cx: &mut TestAppContext) {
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
    let group = test.group_tabs(b, a);
    assert_eq!(test.tabs(), [a, b, c]);
    test.click(&format!("tab-{a}"));

    test.keys("secondary-t");
    let new = test.active_tab();
    assert_eq!(test.tabs(), [a, b, new, c]);
    assert_eq!(test.group_of(new), Some(group));

    test.click(&format!("tab-{c}"));
    test.keys("secondary-t");
    let outside = test.active_tab();
    assert_eq!(test.tabs(), [a, b, new, c, outside]);
    assert_eq!(test.group_of(outside), None);
}

#[gpui::test]
fn a_right_click_on_a_group_opens_its_settings(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let [a, b] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    let group = test.group_tabs(b, a);
    test.click(&format!("tab-{a}"));
    assert!(!test.shows("group-editor"));

    test.right_click(&format!("group-{}", group.0));
    assert!(test.shows("group-editor"));
}

#[gpui::test]
fn a_collapsed_group_shows_only_its_active_tab(cx: &mut TestAppContext) {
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
    let group = test.group_tabs(b, a);
    let header = format!("group-{}", group.0);
    test.click(&format!("tab-{a}"));

    test.click(&header);
    assert!(test.shows(&format!("tab-{a}")));
    assert!(!test.shows(&format!("tab-{b}")));

    test.click(&format!("tab-{c}"));
    assert!(!test.shows(&format!("tab-{a}")));

    test.click(&header);
    assert!(test.shows(&format!("tab-{a}")));
    assert!(test.shows(&format!("tab-{b}")));
}
