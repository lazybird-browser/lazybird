use std::time::Duration;

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, KeyEventKind, TabId};

fn lock(tab: TabId, host: Option<&str>) -> EngineEvent {
    EngineEvent::PointerLock {
        tab,
        locked: true,
        host: host.map(str::to_owned),
    }
}

fn unlock(tab: TabId) -> EngineEvent {
    EngineEvent::PointerLock {
        tab,
        locked: false,
        host: None,
    }
}

fn notice_text(test: &mut BrowserTest) -> Option<String> {
    if !test.shows("pointer-lock-notice") {
        return None;
    }
    test.read(|browser, _| browser.pointer_lock.as_ref().map(|lock| lock.notice_text()))
}

/// The active tab of the active window, whose page has the keyboard, as after a click on it.
fn focused_page(cx: &mut TestAppContext) -> (BrowserTest, TabId) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://game.example"]);
    test.update(|browser, window, cx| {
        window.activate_window();
        browser.focus_page(window, cx);
    });
    test.commands();
    let tab = test.active_tab();
    (test, tab)
}

#[gpui::test]
fn a_lock_holds_the_pointer_and_names_the_site(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    assert!(test.commands().contains(&Command::PointerCaptured(tab)));
    assert_eq!(
        notice_text(&mut test).as_deref(),
        Some("game.example has control of your pointer. Press Esc to show your cursor.")
    );
}

#[gpui::test]
fn a_page_without_a_host_is_named_as_this_page(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, None));
    assert_eq!(
        notice_text(&mut test).as_deref(),
        Some("This page has control of your pointer. Press Esc to show your cursor.")
    );
}

#[gpui::test]
fn the_notice_goes_after_a_few_seconds_and_the_lock_stays(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    test.commands();
    test.wait(Duration::from_secs(3));
    assert!(test.shows("pointer-lock-notice"));
    test.wait(Duration::from_secs(2));
    assert!(!test.shows("pointer-lock-notice"));
    assert!(test.read(|browser, _| browser.pointer_lock.is_some()));
    assert!(test.commands().is_empty());
}

#[gpui::test]
fn escape_gives_the_pointer_back_without_the_page_seeing_the_key(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    test.commands();
    test.keys("escape");
    // Ladybird takes the key as the gesture that ends the lock, and keeps it and its release from the page. The key goes
    // to the engine once, not again through the page.
    assert_eq!(
        test.commands(),
        [KeyEventKind::Down, KeyEventKind::Up].map(|kind| Command::KeyEvent {
            tab,
            kind,
            key: "escape".into(),
            text: None,
            modifiers: 0,
            repeat: false,
        })
    );
    assert!(!test.shows("pointer-lock-notice"));
    test.send(unlock(tab));
    assert!(test.commands().is_empty());
    // Without a lock, the page gets the key.
    test.keys("escape");
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::KeyEvent { key, .. } if key == "escape"))
    );
}

#[gpui::test]
fn the_page_can_end_its_own_lock(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    test.commands();
    test.send(unlock(tab));
    assert!(!test.shows("pointer-lock-notice"));
    assert!(!test.commands().contains(&Command::ExitPointerLock(tab)));
}

#[gpui::test]
fn switching_tabs_ends_the_lock(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    test.commands();
    test.keys("ctrl-shift-tab");
    assert_ne!(test.active_tab(), tab);
    assert!(test.commands().contains(&Command::ExitPointerLock(tab)));
    assert!(!test.shows("pointer-lock-notice"));
}

#[gpui::test]
fn leaving_the_window_ends_the_lock(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    test.commands();
    test.deactivate_window();
    assert!(test.commands().contains(&Command::ExitPointerLock(tab)));
    assert!(!test.shows("pointer-lock-notice"));
}

#[gpui::test]
fn the_location_bar_taking_the_keyboard_ends_the_lock(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    test.commands();
    test.keys("secondary-l");
    assert!(test.commands().contains(&Command::ExitPointerLock(tab)));
}

#[gpui::test]
fn closing_the_tab_ends_the_lock(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.send(lock(tab, Some("game.example")));
    test.commands();
    test.keys("secondary-w");
    assert!(!test.tabs().contains(&tab));
    assert!(test.read(|browser, _| browser.pointer_lock.is_none()));
    assert!(!test.shows("pointer-lock-notice"));
}

#[gpui::test]
fn a_background_tab_cannot_lock_the_pointer(cx: &mut TestAppContext) {
    let (mut test, active) = focused_page(cx);
    let background = test
        .tabs()
        .into_iter()
        .find(|tab| *tab != active)
        .expect("two tabs are open");
    test.send(lock(background, Some("example.com")));
    let commands = test.commands();
    assert!(commands.contains(&Command::ExitPointerLock(background)));
    assert!(!commands.contains(&Command::PointerCaptured(background)));
    assert!(!test.shows("pointer-lock-notice"));
}

#[gpui::test]
fn a_page_without_the_keyboard_cannot_lock_the_pointer(cx: &mut TestAppContext) {
    let (mut test, tab) = focused_page(cx);
    test.keys("secondary-l");
    test.commands();
    test.send(lock(tab, Some("game.example")));
    let commands = test.commands();
    assert!(commands.contains(&Command::ExitPointerLock(tab)));
    assert!(!commands.contains(&Command::PointerCaptured(tab)));
}
