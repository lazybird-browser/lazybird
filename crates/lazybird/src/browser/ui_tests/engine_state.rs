use std::{cell::Cell, rc::Rc};

use gpui::TestAppContext;

use super::BrowserTest;
use crate::{
    browser::{Privacy, WindowContents},
    engine::{Command, EngineEvent},
};

fn starting(cx: &mut TestAppContext) -> BrowserTest {
    BrowserTest::starting(cx, WindowContents::NewTabPage, Privacy::Normal, |_| {})
}

/// Whether the app quit since this call.
pub(super) fn watch_quit(cx: &mut TestAppContext) -> Rc<Cell<bool>> {
    let quit = Rc::new(Cell::new(false));
    cx.update(|cx| {
        let quit = quit.clone();
        cx.on_app_quit(move |_| {
            quit.set(true);
            async {}
        })
        .detach();
    });
    quit
}

#[gpui::test]
fn the_window_waits_for_the_engine(cx: &mut TestAppContext) {
    let mut test = starting(cx);
    assert!(test.shows("message: Starting Ladybird…"));
    test.keys("secondary-t");
    assert!(
        test.tabs().is_empty(),
        "no tab opens before the engine is ready"
    );

    test.send(EngineEvent::Ready(Ok(())));
    assert!(!test.shows("message: Starting Ladybird…"));
    assert_eq!(test.tabs().len(), 1);
}

#[gpui::test]
fn an_engine_that_does_not_start_says_why(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let mut test = starting(cx);
    test.send(EngineEvent::Ready(Err("no space left".into())));
    let message = "message: Ladybird did not start: no space left";
    assert!(test.shows(message));

    // The engine's thread ends after the failure. The reason stays.
    test.send(EngineEvent::Stopped(1));
    assert!(test.shows(message));
    assert!(!quit.get(), "the user can read the reason");

    test.commands();
    test.keys("secondary-t");
    assert!(test.tabs().is_empty());
    assert!(
        !test
            .commands()
            .iter()
            .any(|command| matches!(command, Command::CreateTab { .. }))
    );
}

#[gpui::test]
fn an_engine_that_stops_before_it_is_ready_leaves_a_message(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let mut test = starting(cx);
    test.send(EngineEvent::Stopped(1));
    assert!(test.shows("message: Ladybird stopped."));
    assert!(!quit.get());
}

#[gpui::test]
fn the_app_quits_with_the_engine_that_ran(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let test = BrowserTest::new(cx, &["https://example.com"]);
    assert!(!quit.get());
    test.cx
        .cx
        .update(|cx| crate::hub::Hub::dispatch(EngineEvent::Stopped(0), cx));
    test.cx.run_until_parked();
    assert!(quit.get());
}

#[gpui::test]
fn a_second_lazybird_in_the_same_profile_quits(cx: &mut TestAppContext) {
    let quit = watch_quit(cx);
    let test = starting(cx);
    let error = "Lazybird is already running with this profile".to_owned();
    test.cx
        .cx
        .update(|cx| crate::hub::Hub::dispatch(EngineEvent::Ready(Err(error)), cx));
    test.cx.run_until_parked();
    assert!(quit.get());
}
