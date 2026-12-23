use gpui::{Bounds, Pixels, Point, TestAppContext, point, px};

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
    let outside = point(size.width + px(200.), from.y + px(100.));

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
