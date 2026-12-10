//! The extensions button's panel, which lists every extension's button, as Firefox's does.

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, ExtensionAction};

fn extension(id: &str, name: &str, title: &str, pinned: bool) -> ExtensionAction {
    ExtensionAction {
        id: id.into(),
        name: name.into(),
        title: title.into(),
        badge_text: String::new(),
        badge_background_color: None,
        badge_text_color: None,
        enabled: true,
        pinned,
        has_options_page: false,
        icon: None,
    }
}

impl BrowserTest {
    fn send_extensions(&mut self) {
        self.send(EngineEvent::ExtensionActions {
            actions: vec![
                extension("readeck@readeck.com", "readeck", "Readeck", true),
                extension("imagus@example", "Imagus", "", false),
            ],
            has_extensions: true,
        });
    }

    fn panel_names(&mut self) -> Vec<String> {
        self.read(|browser, _| {
            browser
                .extension_buttons
                .extensions
                .iter()
                .map(|extension| extension.name.to_string())
                .collect()
        })
    }
}

#[gpui::test]
fn the_panel_opens_an_extension_that_is_not_pinned(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    assert_eq!(test.panel_names(), ["Readeck", "Imagus"]);
    assert!(!test.shows("extensions-panel"));

    test.click("extensions-button");
    assert!(test.shows("extensions-panel"));
    assert!(test.shows("extensions-panel-row-1"));

    let tab = test.active_tab();
    test.click("extensions-panel-row-1");
    assert!(test.commands().contains(&Command::ClickExtensionAction {
        tab,
        extension_id: "imagus@example".into()
    }));
    assert!(!test.shows("extensions-panel"));
}

#[gpui::test]
fn the_panel_pins_and_unpins(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    test.click("extensions-button");
    test.click("extensions-panel-pin-1");
    assert!(test.commands().contains(&Command::SetExtensionPinned {
        extension_id: "imagus@example".into(),
        pinned: true
    }));
    test.click("extensions-panel-pin-0");
    assert!(test.commands().contains(&Command::SetExtensionPinned {
        extension_id: "readeck@readeck.com".into(),
        pinned: false
    }));
    assert!(
        test.shows("extensions-panel"),
        "pinning leaves the panel open"
    );
}

#[gpui::test]
fn the_panel_closes_on_escape_and_on_its_button(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    test.click("extensions-button");
    test.keys("escape");
    assert!(!test.shows("extensions-panel"));
    test.click("extensions-button");
    test.click("extensions-button");
    assert!(!test.shows("extensions-panel"));
}
