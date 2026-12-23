use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{
    Command, ContextMenu, ContextMenuAction, DictionaryLookup, EngineEvent, LookUpFont,
};

fn lookup(text: &str) -> DictionaryLookup {
    DictionaryLookup {
        text: text.into(),
        font: Some(LookUpFont {
            family: "Georgia".into(),
            weight: 400,
            italic: false,
            point_size: 16.,
            optical_size: None,
        }),
        position: (40., 60.),
    }
}

#[gpui::test]
fn the_page_menu_looks_up_the_word(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            look_up_text: Some("serendipity".into()),
            ..Default::default()
        },
    ));
    let labels = test.menu_labels();
    assert_eq!(
        labels.first().map(String::as_str),
        Some("Look Up “serendipity”")
    );
    test.choose_menu_item("Look Up “serendipity”");
    assert!(test.commands().contains(&Command::ContextMenuAction {
        tab,
        action: ContextMenuAction::LookUp,
    }));
}

#[gpui::test]
fn the_menu_shortens_long_text_to_look_up(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let text = "a sentence that goes on for longer than the menu can show";
    test.send(EngineEvent::ContextMenu(
        tab,
        ContextMenu {
            selected_text: Some(text.into()),
            look_up_text: Some(text.into()),
            ..Default::default()
        },
    ));
    let labels = test.menu_labels();
    assert!(
        labels.contains(&"Look Up “a sentence that goes on for long…”".to_owned()),
        "{labels:?}"
    );
}

#[gpui::test]
fn the_page_menu_has_no_look_up_without_text(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ContextMenu(tab, ContextMenu::default()));
    let labels = test.menu_labels();
    assert!(
        !labels.iter().any(|label| label.starts_with("Look Up")),
        "{labels:?}"
    );
}

#[gpui::test]
fn the_engines_lookup_shows_the_definition_over_the_word(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.frame(tab, 800, 600);
    test.send(EngineEvent::DictionaryLookup(tab, lookup("serendipity")));
    let (shown, expected) = test.read(|browser, _| {
        let shown = browser
            .shown_definition
            .as_ref()
            .map(|shown| (shown.tab, shown.lookup.clone(), shown.position));
        (shown, browser.page_to_window(tab, 40., 60.))
    });
    let (shown_tab, shown_lookup, position) = shown.expect("the window shows the definition");
    assert_eq!(shown_tab, tab);
    assert_eq!(shown_lookup, lookup("serendipity"));
    assert_eq!(Some(position), expected);
}

#[gpui::test]
fn a_hidden_tabs_lookup_shows_nothing(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let hidden = test.tabs()[0];
    test.send(EngineEvent::DictionaryLookup(hidden, lookup("serendipity")));
    assert!(test.read(|browser, _| browser.shown_definition.is_none()));
}
