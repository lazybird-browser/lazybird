use gpui::{Modifiers, MouseButton, TestAppContext, point, px};

use super::{super::page_popups::Entry, BrowserTest};
use crate::engine::Command;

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

#[gpui::test]
fn the_empty_place_beside_the_tabs_has_a_menu(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    for selector in ["tab-strip", "sidebar-end"] {
        if selector == "sidebar-end" {
            test.change_tab_settings(|settings| settings.vertical_tabs = true);
        }
        let place = test.find(selector).unwrap();
        let empty = point(place.right() - px(6.), place.center().y);
        let count = test.tabs().len();
        test.right_click_at(empty);
        test.choose_menu_item("New Tab");
        assert_eq!(test.tabs().len(), count + 1, "{selector}");

        let tab = test.active_tab();
        test.change_url(tab, "https://d.example/");
        test.keys("secondary-w");
        assert_eq!(test.tabs().len(), count, "{selector}");
        test.right_click_at(empty);
        test.choose_menu_item("Reopen Closed Tab");
        assert_eq!(test.tabs().len(), count + 1, "{selector}");
    }
}

#[gpui::test]
fn no_closed_tab_can_reopen_before_one_closes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    let strip = test.find("tab-strip").unwrap();
    test.right_click_at(point(strip.right() - px(6.), strip.center().y));
    assert_eq!(
        test.menu_items()[..2],
        [
            ("New Tab".to_owned(), true),
            ("Reopen Closed Tab".to_owned(), false),
        ]
    );
}

/// The checked items of the open menu, with those of its submenus.
fn checked_items(test: &mut BrowserTest) -> Vec<String> {
    fn collect(entries: &[Entry], checked_labels: &mut Vec<String>) {
        for entry in entries {
            match entry {
                Entry::Item {
                    label,
                    checked: true,
                    ..
                } => checked_labels.push(label.to_string()),
                Entry::Submenu { entries, .. } => collect(entries, checked_labels),
                _ => {}
            }
        }
    }
    test.read(|browser, _| {
        let mut checked_labels = Vec::new();
        if let Some(popup) = &browser.page_popup {
            collect(&popup.entries(), &mut checked_labels);
        }
        checked_labels
    })
}

fn open_tab_list_menu(test: &mut BrowserTest) {
    let selector = if test.shows("tab-strip") {
        "tab-strip"
    } else {
        "sidebar-end"
    };
    let place = test.find(selector).unwrap();
    test.right_click_at(point(place.right() - px(6.), place.center().y));
}

#[gpui::test]
fn the_menu_beside_the_tabs_changes_their_layout(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    let mut before = "Along the Top";
    // Each choice gives whether the tabs are vertical, whether everything is in the sidebar, and whether the sidebar is
    // on the right. The last two layouts keep the side that the user chose before.
    for (label, expected) in [
        ("Down the Left Side", (true, false, false)),
        ("Down the Right Side", (true, false, true)),
        ("In the Sidebar", (true, true, true)),
        ("Along the Top", (false, false, true)),
    ] {
        open_tab_list_menu(&mut test);
        assert_eq!(checked_items(&mut test), [before]);
        test.commands();
        test.choose_menu_item(&format!("Tab Layout > {label}"));
        let commands = test.commands();
        assert!(
            matches!(&commands[..], [Command::SetTabSettings(settings), ..]
                if (
                    settings.vertical_tabs,
                    settings.everything_in_sidebar,
                    settings.vertical_tabs_on_right,
                ) == expected),
            "{label}: {commands:?}"
        );
        before = label;
    }
    open_tab_list_menu(&mut test);
    assert_eq!(checked_items(&mut test), [before]);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn the_menu_beside_the_tabs_keeps_the_window_on_top(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    for expected in [
        &["Always on Top", "Along the Top"][..],
        &["Along the Top"][..],
    ] {
        open_tab_list_menu(&mut test);
        test.choose_menu_item("Always on Top");
        open_tab_list_menu(&mut test);
        assert_eq!(checked_items(&mut test), expected);
        test.update(|browser, _, cx| browser.close_page_popup(cx));
    }
}

#[gpui::test]
fn a_middle_click_on_the_new_tab_button_opens_a_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_tab_strip(cx, &THREE);
    test.click_with("strip-new-tab", MouseButton::Middle, Modifiers::none());
    assert_eq!(test.opened_tabs(), [""]);

    #[cfg(target_os = "linux")]
    {
        test.cx.update(|_, cx| {
            let selected = gpui::ClipboardItem::new_string("https://example.com/a\n/b".into());
            cx.write_clipboard(gpui::ClipboardKind::Primary, selected);
        });
        test.click_with("strip-new-tab", MouseButton::Middle, Modifiers::none());
        assert_eq!(test.opened_tabs(), ["https://example.com/a/b"]);
    }
}
