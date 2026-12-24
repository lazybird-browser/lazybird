use gpui::{ClipboardEntry, Modifiers, Pixels, Platform as _, Point, TestAppContext, point, px};
use serde_json::Value;

use super::BrowserTest;
use crate::{
    engine::{Command, EngineEvent, Frame, TabId},
    hub::Hub,
};

/// `width` and `height` are in device pixels. The red of a pixel is its column and the green is its row, modulo 256. So
/// a test can find where a pixel came from by its color.
fn frame(width: u32, height: u32) -> Frame {
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            bgra.extend_from_slice(&[0, y as u8, x as u8, 255]);
        }
    }
    Frame {
        width,
        height,
        device_pixel_ratio: 2.,
        bgra,
    }
}

fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    pixels.truncate(info.buffer_size());
    (info.width, info.height, pixels)
}

impl BrowserTest {
    /// This takes every recorded command, not only the screenshot requests. So a later call sees only newer commands.
    fn screenshot_requests(&mut self) -> Vec<(TabId, u64, bool)> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::TakeScreenshot {
                    tab,
                    request,
                    full_page,
                } => Some((tab, request, full_page)),
                _ => None,
            })
            .collect()
    }

    /// The engine sends a still at twice the size of the page, as on a Retina display. Returns the bounds of the page
    /// in the window, in points.
    fn start_screenshot(&mut self) -> gpui::Bounds<Pixels> {
        let tab = self.active_tab();
        self.click("screenshot-button");
        let [(requested_tab, request, false)] = self.screenshot_requests()[..] else {
            panic!("the button asks for one screenshot of what the page shows");
        };
        assert_eq!(requested_tab, tab);
        let page = self
            .find("screenshot")
            .expect("the screenshot covers the page");
        let (width, height) = (
            (f32::from(page.size.width) * 2.) as u32,
            (f32::from(page.size.height) * 2.) as u32,
        );
        self.send(EngineEvent::Screenshot {
            tab,
            request,
            image: Some(frame(width, height)),
        });
        page
    }

    fn move_to(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    fn click_at(&mut self, position: Point<Pixels>) {
        self.cx.simulate_click(position, Modifiers::none());
        self.cx.run_until_parked_with_frame();
    }

    /// The scripts that look for the element under the pointer, since the last call.
    fn element_lookups(&mut self) -> Vec<u64> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::Evaluate {
                    request, script, ..
                } if script.contains("elementFromPoint") => Some(request),
                _ => None,
            })
            .collect()
    }

    /// `sides` are the left, top, right and bottom of the element, as fractions of the page.
    fn answer_element(&mut self, request: u64, sides: Option<[f32; 4]>) {
        let tab = self.active_tab();
        let text = match sides {
            Some([left, top, right, bottom]) => serde_json::json!({
                "left": left, "top": top, "right": right, "bottom": bottom,
            }),
            None => Value::Null,
        };
        self.send(EngineEvent::ScriptResult {
            tab,
            request_id: request,
            text: Some(text.to_string()),
        });
    }

    fn screenshot_state(&mut self) -> Value {
        self.read(|browser, _| browser.automation_screenshot())
    }

    fn clipboard_png(&mut self) -> Vec<u8> {
        let item = self
            .cx
            .platform()
            .read_from_clipboard()
            .expect("something was copied");
        match item.entries() {
            [ClipboardEntry::Image(image)] => image.bytes.clone(),
            entries => panic!("an image was not copied: {entries:?}"),
        }
    }

    fn notice(&mut self) -> Option<String> {
        self.read(|browser, _| browser.notice_message().map(str::to_owned))
    }
}

fn at(page: gpui::Bounds<Pixels>, x: f32, y: f32) -> Point<Pixels> {
    page.origin + point(px(x), px(y))
}

#[gpui::test]
fn the_selected_part_of_the_still_is_copied(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let page = test.start_screenshot();
    assert_eq!(test.screenshot_state()["stage"], "selecting");
    assert!(test.shows("screenshot-visible"));
    assert!(test.shows("screenshot-full-page"));
    assert!(!test.shows("screenshot-copy"), "nothing is selected yet");

    test.drag(at(page, 10., 20.), at(page, 110., 70.));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([10.0, 20.0, 100.0, 50.0])
    );
    assert!(test.shows("screenshot-selection"));
    assert!(
        !test.shows("screenshot-visible"),
        "the choices of what to save give way to the selection"
    );

    test.click("screenshot-copy");
    assert!(
        !test.shows("screenshot"),
        "the screenshot is done once copied"
    );
    let (width, height, pixels) = decode(&test.clipboard_png());
    // The selection is in points of the page. The still is in device pixels, two for each point. So the copy is twice
    // the size of the selection.
    assert_eq!((width, height), (200, 100));
    assert_eq!(
        pixels[..3],
        [20, 40, 0],
        "it starts where the selection does"
    );
    let last = pixels.len() - 3;
    assert_eq!(pixels[last..], [219, 139, 0]);
    assert_eq!(test.notice().as_deref(), Some("Copied the screenshot"));
}

#[gpui::test]
fn the_selection_moves_and_resizes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let page = test.start_screenshot();
    test.drag(at(page, 100., 100.), at(page, 200., 160.));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([100.0, 100.0, 100.0, 60.0])
    );

    let corner = test
        .find("screenshot-handle-bottom-right")
        .expect("the selection has handles")
        .center();
    test.drag(corner, corner + point(px(50.), px(40.)));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([100.0, 100.0, 150.0, 100.0])
    );

    // The left edge moves past the right edge. So the two edges change places.
    let left = test.find("screenshot-handle-left").unwrap().center();
    test.drag(left, left + point(px(200.), px(0.)));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([250.0, 100.0, 50.0, 100.0])
    );

    // The drag goes past the page, but the selection stays inside the page.
    test.drag(at(page, 270., 150.), at(page, -500., -500.));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([0.0, 0.0, 50.0, 100.0])
    );

    // A press outside the selection starts a new selection. This drag is shorter than the smallest selection. So
    // nothing is selected.
    test.drag(at(page, 300., 300.), at(page, 301., 301.));
    assert_eq!(test.screenshot_state()["selection"], Value::Null);
    assert!(test.shows("screenshot-visible"));
}

#[gpui::test]
fn all_of_the_still_is_saved_to_the_downloads_folder(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let downloads = tempfile::tempdir().unwrap();
    test.cx
        .update(|_, cx| Hub::set_screenshots_directory(downloads.path().to_owned(), cx));
    let page = test.start_screenshot();

    test.click("screenshot-visible");
    assert_eq!(test.screenshot_state()["stage"], "preview");
    assert!(test.shows("screenshot-preview"));
    test.click("screenshot-download");
    assert!(!test.shows("screenshot"));

    let saved: Vec<_> = std::fs::read_dir(downloads.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let [path] = &saved[..] else {
        panic!("one screenshot is saved: {saved:?}");
    };
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("Screenshot ") && name.ends_with(" Page.png"),
        "it is named after when it was taken and the page's title: {name}"
    );
    let (width, height, _) = decode(&std::fs::read(path).unwrap());
    assert_eq!(
        (width, height),
        (
            (f32::from(page.size.width) * 2.) as u32,
            (f32::from(page.size.height) * 2.) as u32
        )
    );
    assert_eq!(test.notice(), Some(format!("Saved {name}")));
}

#[gpui::test]
fn the_whole_page_is_asked_for_and_shown(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let downloads = tempfile::tempdir().unwrap();
    test.cx
        .update(|_, cx| Hub::set_screenshots_directory(downloads.path().to_owned(), cx));
    let tab = test.active_tab();
    test.start_screenshot();

    test.click("screenshot-full-page");
    let [(requested_tab, request, true)] = test.screenshot_requests()[..] else {
        panic!("the button asks for a screenshot of the whole page");
    };
    assert_eq!(requested_tab, tab);
    assert_eq!(test.screenshot_state()["stage"], "capturing_full_page");

    // The browser ignores the answer to an older request.
    test.send(EngineEvent::Screenshot {
        tab,
        request: request - 1,
        image: Some(frame(10, 10)),
    });
    assert_eq!(test.screenshot_state()["stage"], "capturing_full_page");

    test.send(EngineEvent::Screenshot {
        tab,
        request,
        image: Some(frame(300, 5000)),
    });
    assert_eq!(test.screenshot_state()["stage"], "full_page_preview");
    assert_eq!(
        test.screenshot_state()["size"],
        serde_json::json!([300, 5000])
    );
    test.click("screenshot-download");
    let path = std::fs::read_dir(downloads.path())
        .unwrap()
        .next()
        .expect("the screenshot is saved")
        .unwrap()
        .path();
    let (width, height, _) = decode(&std::fs::read(path).unwrap());
    assert_eq!((width, height), (300, 5000));
}

#[gpui::test]
fn the_screenshot_is_given_up(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com", "https://www.ladybird.org"]);
    let [first, second] = test.tabs()[..] else {
        unreachable!();
    };

    test.start_screenshot();
    test.keys("escape");
    assert!(!test.shows("screenshot"));
    assert_eq!(test.screenshot_state(), Value::Null);

    test.start_screenshot();
    test.click("screenshot-button");
    assert!(!test.shows("screenshot"));
    test.keys("secondary-shift-s");
    assert_eq!(test.screenshot_requests().len(), 1);
    assert!(test.shows("screenshot"));
    test.keys("secondary-shift-s");
    assert!(!test.shows("screenshot"));

    test.start_screenshot();
    test.update(|browser, window, cx| browser.activate_tab(first, window, cx));
    assert!(!test.shows("screenshot"));

    // The engine can send the same URL again. That does not close the screenshot. A new URL does.
    test.start_screenshot();
    test.change_url(first, "https://www.example.com");
    assert!(test.shows("screenshot"));
    test.change_url(first, "https://www.example.org");
    assert!(!test.shows("screenshot"));

    test.click("screenshot-button");
    let [(_, request, false)] = test.screenshot_requests()[..] else {
        panic!("the button asks for a screenshot");
    };
    test.send(EngineEvent::Screenshot {
        tab: first,
        request,
        image: None,
    });
    assert!(!test.shows("screenshot"));
    assert_eq!(
        test.notice().as_deref(),
        Some("Unable to take a screenshot of the page")
    );
    let _ = second;
}

#[gpui::test]
fn the_new_tab_page_has_no_screenshot(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["about:newtab"]);
    test.click("screenshot-button");
    assert!(test.screenshot_requests().is_empty());
    assert!(!test.shows("screenshot"));
}

/// The part of the page that the fractions cover, as `screenshot_state` reports it.
fn part(page: gpui::Bounds<Pixels>, [left, top, right, bottom]: [f32; 4]) -> [f32; 4] {
    let (width, height) = (f32::from(page.size.width), f32::from(page.size.height));
    [
        left * width,
        top * height,
        (right - left) * width,
        (bottom - top) * height,
    ]
}

fn assert_rect(actual: &Value, expected: [f32; 4]) {
    let actual: [f32; 4] = serde_json::from_value(actual.clone())
        .unwrap_or_else(|_| panic!("{actual} is not a rectangle"));
    for (actual_side, side) in actual.iter().zip(expected) {
        assert!(
            (actual_side - side).abs() < 0.1,
            "{actual:?}, not {expected:?}"
        );
    }
}

#[gpui::test]
fn a_click_selects_the_element_under_the_pointer(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let page = test.start_screenshot();
    let inside = page.origin + point(page.size.width * 0.3, page.size.height * 0.3);
    let sides = [0.25, 0.25, 0.5, 0.75];

    test.move_to(inside);
    let [request] = test.element_lookups()[..] else {
        panic!("the window looks for the element");
    };
    test.answer_element(request, Some(sides));
    assert!(test.shows("screenshot-element"));
    assert!(!test.shows("screenshot-hint"));
    assert_rect(&test.screenshot_state()["element"], part(page, sides));
    assert_eq!(test.screenshot_state()["selection"], Value::Null);

    test.click_at(inside);
    assert_rect(&test.screenshot_state()["selection"], part(page, sides));
    assert!(!test.shows("screenshot-element"));
    assert!(test.shows("screenshot-copy"));

    // The selection now has the pointer, so the window looks for no more elements.
    test.move_to(inside + point(px(5.), px(5.)));
    assert!(test.element_lookups().is_empty());

    // A click outside the selection drops it.
    test.click_at(at(page, 5., 5.));
    assert_eq!(test.screenshot_state()["selection"], Value::Null);
}

#[gpui::test]
fn a_drag_on_a_highlighted_element_selects_the_dragged_area(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let page = test.start_screenshot();
    test.move_to(at(page, 100., 100.));
    let request = test.element_lookups()[0];
    test.answer_element(request, Some([0., 0., 1., 1.]));
    assert!(test.shows("screenshot-element"));

    test.drag(at(page, 100., 100.), at(page, 200., 160.));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([100.0, 100.0, 100.0, 60.0])
    );
}

#[gpui::test]
fn one_search_for_an_element_runs_at_a_time(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let page = test.start_screenshot();
    test.move_to(at(page, 100., 100.));
    test.move_to(at(page, 110., 100.));
    test.move_to(at(page, 120., 100.));
    let [first] = test.element_lookups()[..] else {
        panic!("the later moves wait for the answer to the first");
    };
    test.answer_element(first, Some([0., 0., 0.5, 0.5]));
    let [second] = test.element_lookups()[..] else {
        panic!("the window looks again, where the pointer is now");
    };
    test.answer_element(second, None);
    assert!(!test.shows("screenshot-element"));
    assert!(test.element_lookups().is_empty());
}

#[gpui::test]
fn the_highlight_goes_when_the_pointer_leaves_the_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let page = test.start_screenshot();
    for away in ["screenshot-visible", "screenshot-button"] {
        test.move_to(at(page, 100., 100.));
        let request = test.element_lookups()[0];
        test.answer_element(request, Some([0., 0., 1., 1.]));
        assert!(test.shows("screenshot-element"));

        test.hover(away);
        assert!(!test.shows("screenshot-element"), "on {away}");
        assert!(test.element_lookups().is_empty(), "on {away}");
    }
}
