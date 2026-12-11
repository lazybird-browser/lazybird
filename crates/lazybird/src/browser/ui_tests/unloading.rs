use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, TabId, UnloadCheck};

fn tab_commands(commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                Command::UnloadTab(_)
                    | Command::SetTabActive { active: true, .. }
                    | Command::SetTabPinned { .. }
                    | Command::CreateTab { .. }
            )
        })
        .collect()
}

fn created_tabs(commands: Vec<Command>) -> Vec<(TabId, String)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::CreateTab { tab, text, .. } => Some((tab, text)),
            _ => None,
        })
        .collect()
}

impl BrowserTest {
    fn is_unloaded(&mut self, tab: TabId) -> bool {
        self.read(|browser, _| {
            browser
                .tabs
                .iter()
                .find(|other| other.id == tab)
                .expect("the tab is open")
                .unloaded
        })
    }
}

#[gpui::test]
fn unloading_a_hidden_tab_asks_the_engine(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org", "https://b.org"]);
    let [hidden, active] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.right_click(&format!("tab-{hidden}"));
    test.choose_menu_item("Unload Tab");
    assert_eq!(tab_commands(test.commands()), [Command::UnloadTab(hidden)]);
    assert_eq!(test.active_tab(), active);
}

#[gpui::test]
fn unloading_the_active_tab_shows_another_tab_first(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org", "https://b.org"]);
    let [other, active] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.right_click(&format!("tab-{active}"));
    test.choose_menu_item("Unload Tab");
    assert_eq!(
        tab_commands(test.commands()),
        [
            Command::SetTabActive {
                tab: other,
                active: true
            },
            Command::UnloadTab(active),
        ]
    );
    assert_eq!(test.active_tab(), other);
}

#[gpui::test]
fn a_tab_that_the_engine_would_keep_cannot_be_unloaded(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org", "https://b.org"]);
    let [hidden, _] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.set_unload_check(hidden, UnloadCheck::Kept);
    test.right_click(&format!("tab-{hidden}"));
    assert!(
        test.menu_items()
            .contains(&("Unload Tab".to_owned(), false))
    );
}

#[gpui::test]
fn the_menu_names_the_tabs_of_the_same_site_that_unload_too(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org", "https://b.org"]);
    let [hidden, _] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.set_unload_check(hidden, UnloadCheck::Unloads { other_tabs: 2 });
    test.right_click(&format!("tab-{hidden}"));
    test.choose_menu_item("Unload This and 2 Other Tabs from the Same Site");
    assert_eq!(tab_commands(test.commands()), [Command::UnloadTab(hidden)]);
}

#[gpui::test]
fn a_pinned_tab_cannot_be_unloaded(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org", "https://b.org"]);
    let [tab, _] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.right_click(&format!("tab-{tab}"));
    test.choose_menu_item("Pin");
    assert_eq!(
        tab_commands(test.commands()),
        [Command::SetTabPinned { tab, pinned: true }]
    );

    test.right_click(&format!("pinned-tab-{tab}"));
    assert!(
        test.menu_items()
            .contains(&("Unload Tab".to_owned(), false))
    );
}

#[gpui::test]
fn a_discarded_tab_looks_unloaded_and_comes_back_when_it_shows(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org", "https://b.org"]);
    let [discarded, _] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    assert!(!test.shows("unloaded-ring"));

    test.send(EngineEvent::TabDiscarded(discarded));
    assert!(test.is_unloaded(discarded));
    let ring = test.find("unloaded-ring").expect("the ring shows");
    let row = test
        .find(&format!("tab-{discarded}"))
        .expect("the tab shows");
    assert!(row.intersects(&ring), "the ring is on the discarded tab");

    test.click(&format!("tab-{discarded}"));
    assert_eq!(
        created_tabs(test.commands()),
        [(discarded, "https://a.org".to_owned())]
    );
    assert!(!test.is_unloaded(discarded));
    assert!(!test.shows("unloaded-ring"));
}

#[gpui::test]
fn a_tab_that_the_user_showed_while_the_engine_discarded_it_loads_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org"]);
    let tab = test.active_tab();
    test.send(EngineEvent::TabDiscarded(tab));
    assert_eq!(
        created_tabs(test.commands()),
        [(tab, "https://a.org".to_owned())]
    );
    assert!(!test.is_unloaded(tab));
}

#[gpui::test]
fn a_long_notice_shows_all_its_text(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.org"]);
    let mut notice_height = |text: &str| {
        test.send(EngineEvent::Notice {
            title: "Lazybird can't unload this tab".into(),
            text: text.into(),
        });
        test.find("notice-message")
            .expect("the notice shows")
            .size
            .height
    };
    let one_line = notice_height("");
    let long = notice_height(
        "Another open tab uses the same process. Unloading this tab would free no memory.",
    );
    assert!(
        long >= one_line * 2.,
        "the message wraps: {long:?} and {one_line:?}"
    );
}
