use gpui::{TestAppContext, point, px};

use super::BrowserTest;
use crate::engine::{
    Command, Dialog, DialogKind, DialogSpeaker, EngineEvent, ExtensionSidebarChoice, KeyEventKind,
    TabId, TabSettings,
};

const SIDEBAR: TabId = 77;

impl BrowserTest {
    fn open_sidebar(&mut self) {
        let window = self.read(|browser, _| browser.window_id);
        self.send(EngineEvent::ExtensionSidebarOpened {
            window,
            tab: SIDEBAR,
            extension_id: "notes@example".into(),
            name: "Notes".into(),
        });
    }

    fn sidebar_widths(&self) -> Vec<f32> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::ResizeTab {
                    tab: SIDEBAR,
                    size,
                    scale_factor,
                } => Some(size.width as f32 / scale_factor),
                _ => None,
            })
            .collect()
    }
}

#[gpui::test]
fn an_opened_sidebar_shows_beside_the_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    assert!(!test.shows("extension-sidebar"));

    test.open_sidebar();
    assert!(test.shows("extension-sidebar"));
    let commands = test.commands();
    assert!(commands.contains(&Command::ExtensionSidebarPlaced(SIDEBAR)));
    assert!(
        commands.iter().any(|command| matches!(
            command,
            Command::ResizeTab { tab: SIDEBAR, size, scale_factor }
                if size.width as f32 / scale_factor == super::super::extensions::sidebar::DEFAULT_WIDTH
        )),
        "{commands:?}"
    );
    let page = test.find("page-area").expect("the page shows");
    let sidebar = test.find("extension-sidebar").expect("the sidebar shows");
    assert!(
        sidebar.left() >= page.right(),
        "the sidebar is right of the page"
    );
}

#[gpui::test]
fn the_sidebar_goes_left_of_the_page_when_the_tabs_are_on_the_right(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::TabSettings(TabSettings {
        vertical_tabs: true,
        vertical_tabs_on_right: true,
        ..Default::default()
    }));
    test.open_sidebar();
    let page = test.find("page-area").expect("the page shows");
    let sidebar = test.find("extension-sidebar").expect("the sidebar shows");
    assert!(
        sidebar.right() <= page.left(),
        "the sidebar is left of the page"
    );
}

#[gpui::test]
fn the_close_button_closes_the_sidebar(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.open_sidebar();
    test.commands();
    test.click("extension-sidebar-close");
    assert!(
        test.commands()
            .contains(&Command::CloseExtensionSidebar(SIDEBAR))
    );

    test.send(EngineEvent::ExtensionSidebarClosed(SIDEBAR));
    assert!(!test.shows("extension-sidebar"));
}

#[gpui::test]
fn a_hidden_sidebar_does_not_show(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.open_sidebar();
    test.send(EngineEvent::ExtensionSidebarVisibility {
        tab: SIDEBAR,
        visible: false,
    });
    assert!(!test.shows("extension-sidebar"));
    test.send(EngineEvent::ExtensionSidebarVisibility {
        tab: SIDEBAR,
        visible: true,
    });
    assert!(test.shows("extension-sidebar"));
}

#[gpui::test]
fn dragging_the_edge_resizes_the_sidebar(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.open_sidebar();
    test.commands();
    let handle = test
        .find("extension-sidebar-handle")
        .expect("the edge shows");
    let from = handle.center();
    test.drag(from, from - point(px(100.), px(0.)));

    let widths = test.sidebar_widths();
    let width = *widths.last().expect("the sidebar's page got a new size");
    assert!((width - 420.).abs() <= 2., "{widths:?}");
    let kept = test.read(|browser, _| browser.extension_sidebars.width);
    assert_eq!(kept, Some(width));
}

#[gpui::test]
fn the_browser_menu_shows_the_sidebar_of_an_extension(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let window = test.read(|browser, _| browser.window_id);
    let tab = test.active_tab();
    test.send(EngineEvent::ExtensionSidebars {
        window,
        sidebars: vec![ExtensionSidebarChoice {
            id: "notes@example".into(),
            name: "Notes".into(),
        }],
    });
    test.click("app-menu-button");
    test.choose_menu_item("Show Notes Sidebar");
    assert!(test.commands().contains(&Command::ToggleExtensionSidebar {
        tab,
        extension_id: "notes@example".into(),
    }));

    test.open_sidebar();
    test.click("app-menu-button");
    test.choose_menu_item("Hide Notes Sidebar");
    assert!(test.commands().contains(&Command::ToggleExtensionSidebar {
        tab,
        extension_id: "notes@example".into(),
    }));
}

#[gpui::test]
fn the_sidebar_page_takes_clicks_and_keys(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.open_sidebar();
    test.frame(SIDEBAR, 320, 400);
    assert!(test.read(|browser, _| {
        browser
            .shown_extension_sidebar()
            .is_some_and(|sidebar| sidebar.frame.is_some())
    }));
    test.commands();

    // GPUI reports a change of focus only in the active window.
    test.update(|_, window, _| window.activate_window());
    test.click("extension-sidebar");
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::MouseEvent { tab: SIDEBAR, .. }))
    );
    test.keys("a");
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::KeyEvent { tab: SIDEBAR, kind: KeyEventKind::Down, key, .. } if key == "a"
    )));
}

#[gpui::test]
fn a_dialog_of_the_sidebar_page_shows_over_the_sidebar(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.open_sidebar();
    test.send(EngineEvent::Dialog(
        SIDEBAR,
        Dialog {
            kind: DialogKind::Alert,
            speaker: DialogSpeaker::Page,
            message: "Saved".into(),
            default_text: String::new(),
        },
    ));
    assert!(test.shows("extension-sidebar-dialog-scrim"));
    test.commands();
    test.click("dialog-accept");
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::DialogClosed {
            tab: SIDEBAR,
            accepted: true,
            ..
        }
    )));
    assert!(!test.shows("extension-sidebar-dialog-scrim"));
}
