//! Screenshots of the page, which Ladybird takes of what it shows and of the whole page.

use std::path::Path;

use serde_json::json;

use crate::support::{Browser, Frames, Pages};

/// A page taller than the window: blue in its top left corner, red elsewhere, and green along its bottom.
const PAGE: &str = "<!doctype html><title>Colors</title>\
    <style>html, body { margin: 0; background: #ff0000 } div { position: absolute; left: 0 }</style>\
    <div style='top: 0; width: 100px; height: 100px; background: #0000ff'></div>\
    <div style='top: 2900px; width: 100%; height: 100px; background: #00ff00'></div>";

/// The width, the height and the RGB pixels of a PNG.
fn decode(path: &Path) -> (usize, usize, Vec<u8>) {
    let file = std::fs::File::open(path).expect("the screenshot");
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .expect("the screenshot is a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("the screenshot's size")];
    let info = reader.next_frame(&mut pixels).expect("its pixels");
    assert_eq!(info.color_type, png::ColorType::Rgb);
    pixels.truncate(info.buffer_size());
    (info.width as usize, info.height as usize, pixels)
}

fn color(pixels: &[u8], width: usize, (x, y): (usize, usize)) -> [u8; 3] {
    let index = (y * width + x) * 3;
    [pixels[index], pixels[index + 1], pixels[index + 2]]
}

/// Saves the picture that the screenshot shows, and returns where it went.
fn download(browser: &mut Browser) -> std::path::PathBuf {
    let before = browser.state()["notice"].clone();
    browser.request(json!({ "op": "page_screenshot", "action": "download" }));
    let state = browser.wait_for("the screenshot to be saved", |state| {
        state["notice"] != before
            && state["notice"]
                .as_str()
                .is_some_and(|notice| notice.starts_with("Saved "))
    });
    let name = state["notice"].as_str().unwrap()["Saved ".len()..].to_owned();
    browser.home().join("Downloads").join(name)
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn what_the_page_shows_and_the_whole_page_are_saved() {
    let pages = Pages::serve(&[("/colors.html", PAGE)]);
    let mut browser = Browser::start_with(&[pages.url("/colors.html")], Frames::Remote);
    let viewport = browser.eval("JSON.stringify([innerWidth, innerHeight, devicePixelRatio])");
    let [width, height, ratio]: [f64; 3] = serde_json::from_value(viewport.clone())
        .unwrap_or_else(|_| panic!("the page's viewport: {viewport}"));
    let viewport = [width, height];

    browser.request(json!({ "op": "page_screenshot", "action": "start" }));
    let state = browser.wait_for("the still of the page", |state| {
        state["screenshot"]["stage"] == "selecting"
    });
    let expected = [
        (viewport[0] * ratio).round() as u64,
        (viewport[1] * ratio).round() as u64,
    ];
    assert_eq!(
        state["screenshot"]["size"],
        json!(expected),
        "the still is what the page shows, in its device pixels"
    );
    browser.request(json!({ "op": "page_screenshot", "action": "visible" }));
    let path = download(&mut browser);
    let (width, height, pixels) = decode(&path);
    assert_eq!([width as u64, height as u64], expected);
    let at = |x: f64, y: f64| ((x * ratio) as usize, (y * ratio) as usize);
    assert_eq!(color(&pixels, width, at(50., 50.)), [0, 0, 255]);
    assert_eq!(color(&pixels, width, at(150., 150.)), [255, 0, 0]);

    // The whole page is from its top, wherever it is scrolled to.
    browser.eval("scrollTo(0, 1000)");
    browser.wait_for_eval("JSON.stringify(scrollY)", json!(1000));
    browser.request(json!({ "op": "page_screenshot", "action": "start" }));
    browser.wait_for("the still of the page", |state| {
        state["screenshot"]["stage"] == "selecting"
    });
    browser.request(json!({ "op": "page_screenshot", "action": "full_page" }));
    let state = browser.wait_for("the screenshot of the whole page", |state| {
        state["screenshot"]["stage"] == "full_page_preview"
    });
    assert_eq!(
        state["screenshot"]["size"][1],
        json!((3000. * ratio).round() as u64),
        "the screenshot is as tall as the page: {state:#}"
    );
    let path = download(&mut browser);
    let (width, height, pixels) = decode(&path);
    assert_eq!(height as f64, (3000. * ratio).round());
    assert_eq!(color(&pixels, width, at(50., 50.)), [0, 0, 255]);
    assert_eq!(color(&pixels, width, at(150., 1500.)), [255, 0, 0]);
    assert_eq!(color(&pixels, width, (width / 2, height - 1)), [0, 255, 0]);
}
