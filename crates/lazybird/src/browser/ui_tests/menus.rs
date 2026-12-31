use std::sync::Arc;

use gpui::{ClipboardKind, Entity, MenuItem, Platform as _, TestAppContext};
use gpui_component::menu::{PopupMenu, PopupMenuItem};

use super::BrowserTest;
use crate::{
    browser::Privacy,
    engine::{
        AppearanceSettings, Command, ContextMenu, ContextMenuAction, ContextMenuKind, EditCommand,
        EngineEvent, ExtensionMenuItem, ExtensionMenuItemKind, ExtensionMenuOwner, Link,
        MediaState, ShowBookmarksBar, TabId,
    },
};

fn has(commands: &[Command], command: &Command) -> bool {
    commands.contains(command)
}

#[gpui::test]
fn the_page_menu_views_the_source(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(tab, ContextMenu::default()));
    let labels = test.menu_labels();
    assert!(
        labels.contains(&"View Page Source".to_owned()),
        "{labels:?}"
    );
    assert!(
        !labels.contains(&"Inspect Element".to_owned()),
        "no developer tools client is connected"
    );
    test.choose_menu_item("View Page Source");
    assert!(has(&test.commands(), &Command::ViewSource(tab)));
}

#[gpui::test]
fn the_page_menu_inspects_the_element_while_the_developer_tools_can(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            can_inspect_element: true,
            ..Default::default()
        },
    ));
    test.choose_menu_item("Inspect Element");
    assert!(has(
        &test.commands(),
        &Command::ContextMenuAction {
            tab,
            action: ContextMenuAction::InspectElement
        }
    ));
}

#[gpui::test]
fn the_developer_keys(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.keys("secondary-alt-u");
    assert!(has(&test.commands(), &Command::ViewSource(tab)));
    test.keys("secondary-alt-i");
    assert!(has(&test.commands(), &Command::OpenDevTools));
}

#[gpui::test]
fn the_browser_menu_stops_the_developer_tools_only_while_they_run(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let stop = "Developer > Stop Developer Tools".to_owned();

    test.click("app-menu-button");
    let items = test.menu_items();
    assert!(items.contains(&(stop.clone(), false)), "{items:?}");
    test.update(|browser, _, cx| browser.close_page_popup(cx));

    test.send(EngineEvent::DevToolsChanged(Some(6000)));
    test.click("app-menu-button");
    assert!(test.menu_items().contains(&(stop.clone(), true)));
    test.choose_menu_item(&stop);
    assert!(has(&test.commands(), &Command::CloseDevTools));
}

#[gpui::test]
fn selected_text_can_be_copied_as_a_link_to_its_highlight(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            has_selection: true,
            makes_link_to_highlight: true,
            ..Default::default()
        },
    ));
    test.choose_menu_item("Copy Link to Highlight");
    assert!(has(
        &test.commands(),
        &Command::ContextMenuAction {
            tab,
            action: ContextMenuAction::CopyLinkToHighlight
        }
    ));
}

#[gpui::test]
fn selected_white_space_can_be_copied(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            has_selection: true,
            ..Default::default()
        },
    ));
    assert_eq!(test.menu_labels(), ["Copy"]);
}

fn link_menu() -> ContextMenu {
    ContextMenu {
        kind: ContextMenuKind::Link,
        link: Some(Link {
            noun: "Link".into(),
        }),
        ..Default::default()
    }
}

#[gpui::test]
fn the_link_menu_copies_and_searches_for_the_selected_text(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(tab, link_menu()));
    assert!(
        !test.menu_labels().contains(&"Copy".to_owned()),
        "no text is selected"
    );

    let menu = ContextMenu {
        has_selection: true,
        search_label: Some("Search for “words”".into()),
        ..link_menu()
    };
    test.send(EngineEvent::ContextMenu(tab, menu.clone()));
    test.choose_menu_item("Copy");
    assert!(has(
        &test.commands(),
        &Command::Edit {
            tab,
            command: EditCommand::Copy
        }
    ));

    test.send(EngineEvent::ContextMenu(tab, menu));
    test.choose_menu_item("Search for “words”");
    assert!(has(
        &test.commands(),
        &Command::ContextMenuAction {
            tab,
            action: ContextMenuAction::SearchSelection
        }
    ));
}

#[gpui::test]
fn the_link_menu_opens_the_link_in_a_new_window_or_a_private_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(tab, link_menu()));
    test.choose_menu_item("Open Link in New Window");
    assert!(has(
        &test.commands(),
        &Command::ContextMenuAction {
            tab,
            action: ContextMenuAction::OpenLinkInNewWindow
        }
    ));

    test.send(EngineEvent::ContextMenu(tab, link_menu()));
    test.choose_menu_item("Open Link in Private Window");
    assert!(has(
        &test.commands(),
        &Command::ContextMenuAction {
            tab,
            action: ContextMenuAction::OpenLinkInPrivateWindow
        }
    ));
}

#[gpui::test]
fn the_link_menu_of_a_private_window_opens_no_normal_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(tab, link_menu()));
    let labels = test.menu_labels();
    assert!(
        !labels.contains(&"Open Link in New Window".to_owned()),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Open Link in Private Window".to_owned()),
        "{labels:?}"
    );
}

#[gpui::test]
fn the_media_menu_sets_the_speed(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let media = |playback_rate| ContextMenu {
        kind: ContextMenuKind::Media,
        media: Some(MediaState {
            is_video: true,
            playback_rate,
            ..Default::default()
        }),
        ..Default::default()
    };

    // A page can keep the element at one speed.
    test.send(EngineEvent::ContextMenu(tab, media(None)));
    let labels = test.menu_labels();
    assert!(
        !labels.iter().any(|label| label.starts_with("Speed")),
        "{labels:?}"
    );
    test.update(|browser, _, cx| browser.close_page_popup(cx));

    test.send(EngineEvent::ContextMenu(tab, media(Some(1.))));
    test.choose_menu_item("Speed > 1.5×");
    assert!(has(
        &test.commands(),
        &Command::ContextMenuAction {
            tab,
            action: ContextMenuAction::SetPlaybackRate(150)
        }
    ));
}

#[gpui::test]
fn the_page_scrolls_under_its_menu(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.frame(tab, 800, 600);
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            position: (10., 10.),
            ..Default::default()
        },
    ));
    assert!(test.shows("page-popup"));
    test.commands();

    let page = test.find("page-area").expect("the page shows");
    let below_the_menu = page.bottom_right() - gpui::point(gpui::px(40.), gpui::px(40.));
    test.scroll(below_the_menu, -100.);
    assert!(
        test.commands().iter().any(|command| matches!(
            command,
            Command::MouseEvent { tab: scrolled, event }
                if *scrolled == tab && event.r#type == ladybird_sys::LB_MOUSE_WHEEL
        )),
        "the page scrolls"
    );
}

fn extension_item(extension: &str, id: u64, parent: Option<u64>, title: &str) -> ExtensionMenuItem {
    ExtensionMenuItem {
        extension_id: extension.into(),
        extension_name: format!("{extension} name"),
        id,
        parent,
        kind: ExtensionMenuItemKind::Normal,
        title: title.into(),
        enabled: true,
        checked: false,
        icon: None,
    }
}

#[gpui::test]
fn the_items_of_extensions_show_in_the_menu(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            extension_items: vec![
                extension_item("one", 1, None, "Only Item"),
                extension_item("two", 2, None, "First"),
                extension_item("two", 3, None, "More"),
                extension_item("two", 4, Some(3), "Nested"),
            ],
            ..Default::default()
        },
    ));
    let labels = test.menu_labels();
    for expected in ["Only Item", "two name > First", "two name > More > Nested"] {
        assert!(
            labels.contains(&expected.to_owned()),
            "{expected} in {labels:?}"
        );
    }
    test.choose_menu_item("two name > More > Nested");
    assert!(has(
        &test.commands(),
        &Command::ClickExtensionMenuItem {
            tab,
            item: 4,
            modifiers: 0
        }
    ));
}

fn hidden_menus(commands: &[Command]) -> Vec<(TabId, u64)> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::HideExtensionMenu { tab, menu } => Some((*tab, *menu)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn extensions_hear_that_the_menu_closed(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let menu = ContextMenu {
        extension_menu: 7,
        extension_items: vec![extension_item("one", 1, None, "Item")],
        ..Default::default()
    };
    test.send(EngineEvent::ContextMenu(tab, menu.clone()));
    assert_eq!(hidden_menus(&test.commands()), [], "the menu is open");
    test.keys("escape");
    assert_eq!(hidden_menus(&test.commands()), [(tab, 7)]);

    test.send(EngineEvent::ContextMenu(tab, menu));
    test.choose_menu_item("Item");
    assert_eq!(hidden_menus(&test.commands()), [(tab, 7)]);
}

#[gpui::test]
fn a_menu_that_cannot_show_is_closed_for_extensions(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let hidden_tab = test.tabs()[0];
    test.send(EngineEvent::ContextMenu(
        hidden_tab,
        ContextMenu {
            extension_menu: 7,
            ..Default::default()
        },
    ));
    assert!(test.menu_labels().is_empty());
    assert_eq!(hidden_menus(&test.commands()), [(hidden_tab, 7)]);
}

#[gpui::test]
fn an_extension_changes_its_items_in_the_open_menu(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let change = |menu, extension: &str, items| EngineEvent::ExtensionMenuChanged {
        tab,
        menu,
        extension_id: extension.into(),
        items,
    };
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            extension_menu: 7,
            extension_items: vec![
                extension_item("one", 1, None, "Before"),
                extension_item("two", 2, None, "Other"),
            ],
            ..Default::default()
        },
    ));
    let extension_labels = |test: &mut BrowserTest| {
        let labels = test.menu_labels();
        let reload = labels.iter().position(|label| label == "View Page Source");
        labels[reload.expect("the browser's items stay") + 1..].to_vec()
    };
    assert_eq!(extension_labels(&mut test), ["Before", "Other"]);

    test.send(change(
        7,
        "one",
        vec![extension_item("one", 1, None, "After")],
    ));
    assert_eq!(extension_labels(&mut test), ["After", "Other"]);
    test.send(change(
        7,
        "three",
        vec![extension_item("three", 3, None, "New")],
    ));
    assert_eq!(extension_labels(&mut test), ["After", "Other", "New"]);
    test.send(change(7, "two", vec![]));
    assert_eq!(extension_labels(&mut test), ["After", "New"]);
    test.send(change(6, "one", vec![]));
    assert_eq!(
        extension_labels(&mut test),
        ["After", "New"],
        "a change to an earlier menu does nothing"
    );
    assert_eq!(hidden_menus(&test.commands()), [], "the menu stays open");

    // The last item is the new one, so the keys reach the changed menu.
    test.keys("up enter");
    assert!(has(
        &test.commands(),
        &Command::ClickExtensionMenuItem {
            tab,
            item: 3,
            modifiers: 0
        }
    ));
}

/// The menu that the window opened last, for the engine to add the items of extensions to.
fn opened_menu(test: &BrowserTest) -> Option<(TabId, u64, ExtensionMenuOwner)> {
    test.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::OpenExtensionMenu { tab, menu, owner } => Some((tab, menu, owner)),
            _ => None,
        })
        .next_back()
}

fn send_items_of_one(test: &mut BrowserTest, tab: TabId, menu: u64) {
    test.send(EngineEvent::ExtensionMenuChanged {
        tab,
        menu,
        extension_id: "one".into(),
        items: vec![
            extension_item("one", 1, None, "First"),
            extension_item("one", 2, None, "Second"),
        ],
    });
}

#[gpui::test]
fn the_items_of_extensions_show_in_the_menu_of_a_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let hidden = test.tabs()[0];
    test.right_click(&format!("tab-{hidden}"));
    let (tab, menu, owner) = opened_menu(&test).expect("the engine hears of the menu");
    assert_eq!((tab, owner), (hidden, ExtensionMenuOwner::Tab));
    assert!(test.menu_labels().contains(&"Close Tab".to_owned()));

    send_items_of_one(&mut test, tab, menu);
    assert!(test.menu_labels().contains(&"Close Tab".to_owned()));
    test.choose_menu_item("one name > Second");
    let commands = test.commands();
    assert!(has(
        &commands,
        &Command::ClickExtensionMenuItem {
            tab,
            item: 2,
            modifiers: 0
        }
    ));
    assert_eq!(hidden_menus(&commands), [(tab, menu)]);
}

#[gpui::test]
fn the_menu_of_an_unloaded_tab_asks_for_no_items(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let hidden = test.tabs()[0];
    test.send(EngineEvent::TabDiscarded(hidden));
    test.right_click(&format!("tab-{hidden}"));
    assert!(test.menu_labels().contains(&"Close Tab".to_owned()));
    assert_eq!(opened_menu(&test), None);
}

#[gpui::test]
fn the_items_of_extensions_show_in_the_menu_of_a_bookmark(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let active = test.active_tab();
    test.send_bookmarks();
    test.send(EngineEvent::AppearanceSettings(AppearanceSettings {
        show_bookmarks_bar: ShowBookmarksBar::Always,
        ..Default::default()
    }));
    test.commands();
    test.right_click("bookmark-0");
    let (tab, menu, owner) = opened_menu(&test).expect("the engine hears of the menu");
    assert_eq!(
        (tab, owner),
        (active, ExtensionMenuOwner::Bookmark("a".into()))
    );
    send_items_of_one(&mut test, tab, menu);
    let labels = test.menu_labels();
    assert_eq!(labels.last().map(String::as_str), Some("one name > Second"));
}

fn menu_of_extension_page(hides_browser_items: bool) -> ContextMenu {
    ContextMenu {
        extension_menu: 7,
        extension_items: vec![
            extension_item("one", 1, None, "Other"),
            extension_item("two", 2, None, "First"),
            extension_item("two", 3, None, "Second"),
        ],
        overriding_extension: Some("two".into()),
        hides_browser_items,
        ..Default::default()
    }
}

#[gpui::test]
fn an_extension_makes_the_menu_of_its_page_its_own(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(tab, menu_of_extension_page(true)));
    assert_eq!(test.menu_labels(), ["First", "Second", "Other"]);

    test.send(EngineEvent::ExtensionMenuChanged {
        tab,
        menu: 7,
        extension_id: "two".into(),
        items: vec![extension_item("two", 3, None, "Changed")],
    });
    assert_eq!(test.menu_labels(), ["Changed", "Other"]);
}

#[gpui::test]
fn an_extension_puts_its_items_before_those_of_the_browser(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(tab, menu_of_extension_page(false)));
    let labels = test.menu_labels();
    assert_eq!(labels[..3], ["First", "Second", "Back"]);
    assert_eq!(labels.last().map(String::as_str), Some("Other"));
}

#[gpui::test]
fn a_menu_without_any_items_does_not_show(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let menu = ContextMenu {
        extension_items: Vec::new(),
        ..menu_of_extension_page(true)
    };
    test.send(EngineEvent::ContextMenu(tab, menu));
    assert!(!test.shows("page-popup"));
    assert_eq!(hidden_menus(&test.commands()), [(tab, 7)]);
}

#[gpui::test]
fn the_browser_menu_copies_the_system_info(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.click("app-menu-button");
    test.choose_menu_item("Developer > Copy System Info");
    let info = test
        .cx
        .platform()
        .read_clipboard(ClipboardKind::Standard)
        .and_then(|item| item.text())
        .expect("text was copied");
    let parts: Vec<&str> = info.split(" | ").collect();
    let version = concat!("Lazybird ", env!("CARGO_PKG_VERSION"), " (");
    assert!(parts[0].starts_with(version), "{info}");
    assert!(parts[1].starts_with("Ladybird "), "{info}");
    if cfg!(target_os = "macos") {
        assert!(parts[2].starts_with("macOS "), "{info}");
    }
    assert_eq!(parts[3], std::env::consts::ARCH);
    let notice = test.read(|browser, _| browser.notice_message().map(str::to_owned));
    assert_eq!(notice.as_deref(), Some("Copied the system info"));
}

#[gpui::test]
fn the_browser_menu_opens_the_issue_templates_in_a_new_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.click("app-menu-button");
    test.choose_menu_item("Report an Issue");
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::CreateTab { text, .. }
            if text == "https://github.com/lazybird-browser/lazybird/issues/new/choose"
    )));
    assert_eq!(test.tabs().len(), 2);
}

#[gpui::test]
fn the_menu_bar_opens_the_issue_templates_in_a_new_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let menus = test
        .read(|_, cx| cx.get_menus())
        .expect("the menus are set");
    let items: Vec<_> = menus[0]
        .items
        .iter()
        .filter_map(|item| match item {
            MenuItem::Action { name, action, .. } => Some((name.as_ref(), action)),
            _ => None,
        })
        .collect();
    let copy = items
        .iter()
        .position(|(name, _)| *name == "Copy System Info")
        .expect("the Lazybird menu copies the system info");
    let (name, action) = items[copy + 1];
    assert_eq!(name, "Report an Issue");
    test.cx
        .update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    test.cx.run_until_parked();
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::CreateTab { text, .. }
            if text == "https://github.com/lazybird-browser/lazybird/issues/new/choose"
    )));
}

#[gpui::test]
fn the_browser_menu_shows_the_history_and_the_bookmarks_in_new_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.commands();
    for (item, page) in [
        ("History", "about:history"),
        ("Bookmarks", "about:bookmarks"),
    ] {
        test.click("app-menu-button");
        test.choose_menu_item(item);
        assert_eq!(test.opened_tabs(), [page]);
    }
    test.click("app-menu-button");
    test.choose_menu_item("New Tab");
    assert_eq!(test.tabs().len(), 4);
}

#[gpui::test]
fn an_icon_that_comes_late_leaves_the_open_submenu_alone(cx: &mut TestAppContext) {
    fn submenus(menu: &Entity<PopupMenu>, test: &mut BrowserTest) -> Vec<Entity<PopupMenu>> {
        let menu = menu.clone();
        test.update(move |_, _, cx| {
            menu.update(cx, |menu, _| {
                menu.items_mut()
                    .iter()
                    .filter_map(|item| match item {
                        PopupMenuItem::Submenu { menu, .. } => Some(menu.clone()),
                        _ => None,
                    })
                    .collect()
            })
        })
    }
    /// For each item with a label, whether it shows an icon.
    fn icons(menu: &Entity<PopupMenu>, test: &mut BrowserTest) -> Vec<(String, bool)> {
        let menu = menu.clone();
        test.update(move |_, _, cx| {
            menu.update(cx, |menu, _| {
                menu.items_mut()
                    .iter()
                    .filter_map(|item| match item {
                        PopupMenuItem::Item { label, icon, .. }
                        | PopupMenuItem::Submenu { label, icon, .. } => {
                            Some((label.to_string(), icon.is_some()))
                        }
                        _ => None,
                    })
                    .collect()
            })
        })
    }

    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let items = vec![
        extension_item("one", 1, None, "Group"),
        extension_item("one", 2, Some(1), "Child"),
        ExtensionMenuItem {
            checked: true,
            kind: ExtensionMenuItemKind::Checkbox,
            ..extension_item("one", 3, Some(1), "Checked")
        },
    ];
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            extension_menu: 7,
            extension_items: items,
            ..ContextMenu::default()
        },
    ));
    let menu = test
        .read(|browser, _| browser.open_page_popup_menu().cloned())
        .expect("the drawn menu");
    let submenu = submenus(&menu, &mut test).pop().expect("the submenu");
    assert_eq!(
        icons(&submenu, &mut test),
        [("Child".into(), false), ("Checked".into(), false)]
    );

    let icon = Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::PNG,
        b"png".to_vec(),
    ));
    let late_icons = |menu| EngineEvent::ExtensionMenuIcons {
        tab,
        menu,
        icons: vec![(1, icon.clone()), (2, icon.clone()), (3, icon.clone())],
    };
    test.send(late_icons(6));
    assert_eq!(
        icons(&menu, &mut test).last(),
        Some(&("Group".into(), false))
    );

    test.send(late_icons(7));
    assert_eq!(
        icons(&menu, &mut test).last(),
        Some(&("Group".into(), true))
    );
    assert_eq!(
        submenus(&menu, &mut test).pop(),
        Some(submenu.clone()),
        "the submenu is the same, so it stays open"
    );
    assert_eq!(
        icons(&submenu, &mut test),
        [("Child".into(), true), ("Checked".into(), false)],
        "a checked item keeps its check mark"
    );
}
