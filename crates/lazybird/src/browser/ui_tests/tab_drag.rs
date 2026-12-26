use gpui::{Bounds, Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px};

use super::BrowserTest;
use crate::{
    browser::Privacy,
    engine::{Command, WindowId},
    hub::Hub,
};

impl BrowserTest {
    fn window_bounds_of(&mut self, window: WindowId) -> Bounds<Pixels> {
        let handle = self
            .cx
            .cx
            .read(|cx| Hub::global(cx).window(window))
            .expect("the window is open");
        self.cx
            .cx
            .update(|cx| handle.update(cx, |_, window, _| window.bounds()))
            .expect("the window is open")
    }

    /// Puts the window just right of this window.
    fn place_right_of_this_window(&mut self, window: WindowId) {
        let this = self.window_id();
        let this = self.window_bounds_of(this);
        let handle = self
            .cx
            .cx
            .read(|cx| Hub::global(cx).window(window))
            .expect("the window is open");
        let origin = point(this.right() + px(10.), this.top());
        self.cx
            .cx
            .update(|cx| {
                handle.update(cx, |_, window, _| {
                    window.set_bounds(Bounds::new(origin, this.size), None)
                })
            })
            .expect("the window is open");
        self.cx.run_until_parked_with_frame();
    }

    /// Opens the URLs in the window, and loads their tabs.
    fn open_urls_in(&mut self, window: WindowId, urls: &[&str]) {
        let before = self.tabs_of(window);
        let handle = self
            .cx
            .cx
            .read(|cx| Hub::global(cx).window(window))
            .expect("the window is open");
        let urls: Vec<String> = urls.iter().map(|url| url.to_string()).collect();
        self.cx
            .cx
            .update(|cx| {
                handle.update(cx, |browser, window, cx| {
                    browser.open_urls(&urls, window, cx)
                })
            })
            .expect("the window is open");
        self.cx.run_until_parked_with_frame();
        for (tab, url) in self
            .tabs_of(window)
            .into_iter()
            .filter(|tab| !before.contains(tab))
            .zip(&urls)
        {
            self.load(tab, url, "Other");
        }
        self.commands();
    }

    /// The user presses on `from`, and moves through the points without letting go.
    fn press_and_move(&mut self, from: Point<Pixels>, through: &[Point<Pixels>]) {
        self.cx.simulate_mouse_move(from, None, Modifiers::none());
        self.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked_with_frame();
        for position in std::iter::once(from + point(px(1.), px(0.))).chain(through.iter().copied())
        {
            self.cx
                .simulate_mouse_move(position, Some(MouseButton::Left), Modifiers::none());
            self.cx.run_until_parked_with_frame();
        }
    }

    /// The pointer moves on through the points, with the button still down.
    fn press_and_move_on(&mut self, through: &[Point<Pixels>]) {
        for position in through {
            self.cx
                .simulate_mouse_move(*position, Some(MouseButton::Left), Modifiers::none());
            self.cx.run_until_parked_with_frame();
        }
    }

    fn release(&mut self, at: Point<Pixels>) {
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    /// The bounds of each ghost window, on the screen.
    fn ghosts(&mut self) -> Vec<Bounds<Pixels>> {
        self.cx.cx.update(|cx| {
            cx.windows()
                .into_iter()
                .filter_map(|handle| handle.downcast::<crate::browser::tabs::drag::TabGhost>())
                .filter_map(|handle| handle.update(cx, |_, window, _| window.bounds()).ok())
                .collect()
        })
    }

    /// Where a point on the screen is in this window.
    fn in_this_window(&mut self, on_screen: Point<Pixels>) -> Point<Pixels> {
        let this = self.window_id();
        on_screen - self.window_bounds_of(this).origin
    }
}

fn moves_to(commands: &[Command], window: WindowId) -> Vec<crate::engine::TabId> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::MoveTabToWindow { tab, window: to } if *to == window => Some(*tab),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn dragging_a_tab_out_of_the_window_opens_it_in_a_new_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let window = test.window_id();
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    let from = test.find(&format!("tab-{second}")).unwrap().center();
    let size = test.window_bounds_of(window).size;
    // Near the bottom of the screen, the new window would hang off the screen's edge.
    let outside = point(size.width + px(200.), size.height + px(50.));

    test.drag(from, outside);

    assert_eq!(test.tabs(), [first]);
    let windows = test.windows();
    let [(new_window, _)] = windows
        .iter()
        .filter(|(id, _)| *id != window)
        .copied()
        .collect::<Vec<_>>()[..]
    else {
        panic!("one new window opened: {:?}", windows.len());
    };
    assert_eq!(test.tabs_of(new_window), [second]);
    assert_eq!(moves_to(&test.commands(), new_window), [second]);
    let bounds = test.window_bounds_of(new_window);
    let dropped_at = test.window_bounds_of(window).origin + outside;
    assert!(
        bounds.contains(&dropped_at),
        "the new window opens under the pointer: {bounds:?}, {dropped_at:?}"
    );
    assert_eq!(bounds.size, size, "the new window is as large as the first");
    let screen = test
        .cx
        .cx
        .update(|cx| cx.primary_display())
        .expect("a display")
        .visible_bounds();
    assert!(
        screen.contains(&bounds.origin)
            && screen.contains(&(bounds.bottom_right() - point(px(1.), px(1.)))),
        "the new window is on the screen: {bounds:?} on {screen:?}"
    );
}

#[gpui::test]
fn dragging_the_only_tab_out_of_the_window_leaves_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let [tab] = test.tabs()[..] else {
        panic!("one tab opened");
    };
    let from = test.find(&format!("tab-{tab}")).unwrap().center();
    let window = test.window_id();
    let size = test.window_bounds_of(window).size;

    test.drag(from, point(size.width + px(200.), from.y));

    assert_eq!(test.tabs(), [tab]);
    assert_eq!(test.windows().len(), 1);
}

#[gpui::test]
fn dropping_a_tab_on_another_window_moves_it_beside_the_tab_there(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    let other = test.open_other_window("https://example.net", Privacy::Normal);
    test.open_urls_in(other, &["https://example.edu"]);
    let [other_first, other_second] = test.tabs_of(other)[..] else {
        panic!("the other window has two tabs");
    };
    test.place_right_of_this_window(other);
    // Both windows lay out their tabs alike. So the other window's first tab is where this window's first tab is.
    let first_row = test.find(&format!("tab-{first}")).unwrap();
    let other_origin = test.window_bounds_of(other).origin;
    let below_other_first = other_origin + first_row.center() + point(px(0.), px(5.));
    let from = test.find(&format!("tab-{second}")).unwrap().center();

    let to = test.in_this_window(below_other_first);
    test.drag(from, to);

    assert_eq!(test.tabs(), [first]);
    assert_eq!(test.tabs_of(other), [other_first, second, other_second]);
    assert_eq!(test.active_tab_of(other), Some(second));
    assert_eq!(moves_to(&test.commands(), other), [second]);
}

#[gpui::test]
fn a_tab_dropped_on_a_window_of_other_privacy_opens_in_a_new_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let window = test.window_id();
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    let private = test.open_other_window("https://example.net", Privacy::Private);
    test.place_right_of_this_window(private);
    let from = test.find(&format!("tab-{second}")).unwrap().center();
    let private_center = test.window_bounds_of(private).center();
    let on_private = test.in_this_window(private_center);

    test.drag(from, on_private);

    assert_eq!(test.tabs(), [first]);
    assert_eq!(test.tabs_of(private).len(), 1);
    let new_windows: Vec<WindowId> = test
        .windows()
        .into_iter()
        .map(|(id, _)| id)
        .filter(|id| *id != window && *id != private)
        .collect();
    let [new_window] = new_windows[..] else {
        panic!("one new window opened");
    };
    assert_eq!(test.tabs_of(new_window), [second]);
}

#[gpui::test]
fn the_ghost_of_a_tab_follows_the_pointer_inside_the_window_and_out(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let window = test.window_id();
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    let size = test.window_bounds_of(window).size;
    let origin = test.window_bounds_of(window).origin;

    for place in ["inside", "outside"] {
        // A drop inside the window moves the rows. So each drag finds the tab again.
        let row = test.find(&format!("tab-{second}")).unwrap();
        let from = row.center();
        // The drag starts once the pointer moves a little. The pointer holds the tab there.
        let started = from + point(px(8.), px(0.));
        let grab = started - row.origin;
        let at = match place {
            // At the top of the other tab, where a drop moves the tab before it.
            "inside" => {
                let other = test.find(&format!("tab-{first}")).unwrap();
                point(other.center().x, other.top() + px(3.))
            }
            _ => point(size.width + px(200.), from.y + px(50.)),
        };

        test.press_and_move(from, &[started, at]);
        let [ghost] = test.ghosts()[..] else {
            panic!("one ghost shows {place} the window");
        };
        assert!(
            ghost.contains(&(origin + at - grab + point(px(1.), px(1.)))),
            "{place} the window, the pointer holds the ghost where it took the tab: {ghost:?}"
        );
        test.release(at);
        assert_eq!(
            test.ghosts(),
            [],
            "the ghost goes when the tab is dropped {place} the window"
        );
    }
}

#[gpui::test]
fn the_ghost_moves_with_the_pointer(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let second = test.tabs()[1];
    let from = test.find(&format!("tab-{second}")).unwrap().center();
    let started = from + point(px(8.), px(0.));

    // The drag starts on one move, and moves on the next.
    test.press_and_move(from, &[started, started + point(px(10.), px(0.))]);
    let [first] = test.ghosts()[..] else {
        panic!("one ghost shows");
    };
    test.press_and_move_on(&[started + point(px(310.), px(200.))]);
    let [moved] = test.ghosts()[..] else {
        panic!("one ghost shows");
    };
    assert_eq!(moved.origin - first.origin, point(px(300.), px(200.)));
}

#[gpui::test]
fn escape_cancels_the_drag_of_a_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let window = test.window_id();
    let tabs = test.tabs();
    let [first, second] = tabs[..] else {
        panic!("two tabs opened");
    };
    let size = test.window_bounds_of(window).size;
    let from = test.find(&format!("tab-{second}")).unwrap().center();
    let other = test.find(&format!("tab-{first}")).unwrap();
    let started = from + point(px(8.), px(0.));
    let before_first = point(other.center().x, other.top() + px(3.));
    let outside = point(size.width + px(200.), from.y);

    for at in [before_first, outside] {
        test.press_and_move(from, &[started, at]);
        assert_eq!(test.ghosts().len(), 1, "{at:?}");
        test.commands();
        test.keys("escape");
        assert_eq!(test.ghosts(), [], "{at:?}");
        test.press_and_move_on(&[started, at]);
        assert_eq!(test.ghosts(), [], "the drag doesn't start again: {at:?}");
        test.release(at);
        assert_eq!(test.tabs(), tabs, "{at:?}");
        assert_eq!(test.windows().len(), 1, "{at:?}");
        assert!(
            !test
                .commands()
                .iter()
                .any(|command| matches!(command, Command::KeyEvent { key, .. } if key == "escape")),
            "the page doesn't get the key: {at:?}"
        );
    }

    test.drag(from, before_first);
    assert_eq!(test.tabs(), [second, first], "the next drag works");
}
