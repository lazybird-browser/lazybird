//! Screenshots of the page: the still that the user selects a part of, all of what shows or the whole page, and the
//! picture that is copied or saved to the downloads folder.

use gpui::{ClipboardEntry, Pixels, Point, TestAppContext, point, px};
use serde_json::Value;

use super::BrowserTest;
use crate::{
    engine::{Command, EngineEvent, Frame, TabId},
    hub::Hub,
};

/// A picture of `width` by `height` device pixels whose red is the column and green the row, each modulo 256.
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

/// The width, the height and the RGB pixels of a PNG.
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
    /// The screenshots that the window asked the engine for since the last time this was called.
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

    /// Starts a screenshot with the toolbar's button, and has the engine send a still of the page at twice the size the
    /// page shows at, as on a Retina display. Returns where the page is in the window.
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
    // The selection is in the page's points, and the still in device pixels, twice as many.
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

    // The corner's handle moves the corner, and the opposite one stays.
    let corner = test
        .find("screenshot-handle-bottom-right")
        .expect("the selection has handles")
        .center();
    test.drag(corner, corner + point(px(50.), px(40.)));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([100.0, 100.0, 150.0, 100.0])
    );

    // The edge's handle moves only that edge, past the other one too.
    let left = test.find("screenshot-handle-left").unwrap().center();
    test.drag(left, left + point(px(200.), px(0.)));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([250.0, 100.0, 50.0, 100.0])
    );

    // A press inside moves the selection, which stays within the page.
    test.drag(at(page, 270., 150.), at(page, -500., -500.));
    assert_eq!(
        test.screenshot_state()["selection"],
        serde_json::json!([0.0, 0.0, 50.0, 100.0])
    );

    // A press outside starts the selection over, and a click selects nothing.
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

    // A screenshot asked for before is not the one waited for.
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

    // With Escape.
    test.start_screenshot();
    test.keys("escape");
    assert!(!test.shows("screenshot"));
    assert_eq!(test.screenshot_state(), Value::Null);

    // With the button that started it, or the key binding.
    test.start_screenshot();
    test.click("screenshot-button");
    assert!(!test.shows("screenshot"));
    test.keys("cmd-shift-s");
    assert_eq!(test.screenshot_requests().len(), 1);
    assert!(test.shows("screenshot"));
    test.keys("cmd-shift-s");
    assert!(!test.shows("screenshot"));

    // When another tab shows.
    test.start_screenshot();
    test.update(|browser, window, cx| browser.activate_tab(first, window, cx));
    assert!(!test.shows("screenshot"));

    // When the page goes elsewhere, but not when it says again where it is.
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

    // When the engine has none to give.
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
