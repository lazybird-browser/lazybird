//! AppKit tracks a swipe from the events of a touchpad, which a test does not have. So the tests give the browser the
//! updates that AppKit gives.

use std::time::Duration;

use futures::channel::mpsc::{self, UnboundedSender};
use gpui::TestAppContext;

use super::BrowserTest;
use crate::{engine::Command, page_view::SwipeUpdate};

fn navigations(commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .filter(|command| matches!(command, Command::GoBack(_) | Command::GoForward(_)))
        .collect()
}

impl BrowserTest {
    fn start_swipe(&mut self, back: bool) -> UnboundedSender<SwipeUpdate> {
        let (updates, received) = mpsc::unbounded();
        let tab = self.active_tab();
        self.update(|browser, window, cx| browser.follow_swipe(tab, back, received, window, cx));
        updates
    }

    fn swipe(
        &mut self,
        updates: &UnboundedSender<SwipeUpdate>,
        progress: f64,
        finished: Option<bool>,
    ) {
        updates
            .unbounded_send(SwipeUpdate { progress, finished })
            .expect("the browser follows the swipe");
        self.cx.run_until_parked_with_frame();
    }
}

#[gpui::test]
fn a_swipe_goes_back_or_forward_when_the_fingers_lift(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    for (back, command) in [
        (true, Command::GoBack(tab)),
        (false, Command::GoForward(tab)),
    ] {
        let updates = test.start_swipe(back);
        test.swipe(&updates, 0.5, None);
        assert!(test.shows("swipe-indicator"));
        test.swipe(&updates, 1., None);
        assert_eq!(navigations(test.commands()), []);
        test.swipe(&updates, 1., Some(true));
        assert_eq!(navigations(test.commands()), [command]);
        test.wait(Duration::from_millis(300));
        assert!(!test.shows("swipe-indicator"));
    }
}

#[gpui::test]
fn a_short_swipe_goes_nowhere(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let updates = test.start_swipe(true);
    test.swipe(&updates, 0.4, None);
    test.swipe(&updates, 0.4, Some(false));
    test.wait(Duration::from_millis(300));
    assert!(!test.shows("swipe-indicator"));
    assert_eq!(navigations(test.commands()), []);
}
