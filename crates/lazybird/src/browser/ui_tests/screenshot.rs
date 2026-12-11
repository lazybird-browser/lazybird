use gpui::{ClipboardEntry, Pixels, Point, TestAppContext, point, px};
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

    fn screenshot_state(&mut self) -> Value {
        self.read(|browser, _| browser.automation_screenshot())
    }

    fn clipboard_png(&mut self) -> Vec<u8> {
        let item = self.cx.read_from_clipboard().expect("something was copied");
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
    test.send(EngineEvent::UrlChanged(
        first,
        "https://www.example.com".into(),
    ));
    assert!(test.shows("screenshot"));
    test.send(EngineEvent::UrlChanged(
        first,
        "https://www.example.org".into(),
    ));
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
