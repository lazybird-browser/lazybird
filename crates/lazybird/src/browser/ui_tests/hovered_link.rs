use gpui::{Bounds, Modifiers, Pixels, Point, TestAppContext, point, px};

use super::BrowserTest;
use crate::engine::EngineEvent;

fn move_pointer(test: &mut BrowserTest, position: Point<Pixels>) {
    test.cx
        .simulate_mouse_move(position, None, Modifiers::none());
    test.cx.run_until_parked_with_frame();
}

fn hover_link(test: &mut BrowserTest, url: &str) {
    let tab = test.active_tab();
    test.send(EngineEvent::LinkHovered(tab, Some(url.into())));
}

fn address_as_drawn(test: &mut BrowserTest) -> Bounds<Pixels> {
    test.find_as_drawn("hovered-link")
        .expect("the address of the link shows")
}

#[gpui::test]
fn the_address_of_a_link_moves_out_of_the_pointers_way(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let area = test.find("page-area").expect("the page shows");
    move_pointer(&mut test, area.center());
    hover_link(&mut test, "https://example.com/a");
    let left = address_as_drawn(&mut test);
    assert_eq!(left.bottom_left(), area.bottom_left());

    move_pointer(&mut test, left.center());
    let right = address_as_drawn(&mut test);
    assert_eq!(right.bottom_right(), area.bottom_right());
    assert_eq!(right.size, left.size);

    move_pointer(&mut test, right.center());
    assert_eq!(address_as_drawn(&mut test), left);

    let tab = test.active_tab();
    test.send(EngineEvent::LinkHovered(tab, None));
    assert!(!test.shows("hovered-link"));
}

#[gpui::test]
fn the_address_shows_on_the_right_for_a_link_in_the_left_corner(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let area = test.find("page-area").expect("the page shows");
    move_pointer(&mut test, area.bottom_left() + point(px(10.), px(-10.)));
    hover_link(&mut test, "https://example.com/a");
    assert_eq!(
        address_as_drawn(&mut test).bottom_right(),
        area.bottom_right()
    );
}

#[gpui::test]
fn a_long_address_is_cut_off(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let area = test.find("page-area").expect("the page shows");
    move_pointer(&mut test, area.center());
    hover_link(&mut test, "https://example.com/a");
    let short = address_as_drawn(&mut test);
    let long = format!("https://example.com/{}", "long/".repeat(200));
    hover_link(&mut test, &long);
    let address = address_as_drawn(&mut test);
    assert_eq!(address.size.width, px(600.).min(area.size.width));
    assert_eq!(address.size.height, short.size.height);
}
