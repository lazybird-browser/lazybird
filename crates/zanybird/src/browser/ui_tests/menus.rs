//! The menus of the page and of the browser, and their key bindings.

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, ContextMenu, ContextMenuAction, EngineEvent};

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
    test.keys("cmd-alt-u");
    assert!(has(&test.commands(), &Command::ViewSource(tab)));
    test.keys("cmd-alt-i");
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
