use std::path::Path;

use serde_json::json;

use crate::support::{Browser, Frames, Pages};

const PAGE: &str = "<!doctype html><title>Colors</title>\
    <style>html, body { margin: 0; background: #ff0000 } div { position: absolute; left: 0 }</style>\
    <div style='top: 0; width: 100px; height: 100px; background: #0000ff'></div>\
    <div style='top: 2900px; width: 100%; height: 100px; background: #00ff00'></div>";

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

    // The test scrolls the page first. A screenshot of the whole page must still start at the top of the page.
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

const ELEMENTS: &str = "<!doctype html><title>Elements</title>\
    <style>html, body { margin: 0 } body > * { position: absolute; box-sizing: border-box }</style>\
    <div id='card' style='left: 40px; top: 60px; width: 200px; height: 120px; background: #0000ff'>\
    <i id='dot' style='position: absolute; left: 50px; top: 50px; width: 6px; height: 6px'></i></div>\
    <div id='host' style='left: 40px; top: 220px; width: 200px; height: 100px'></div>\
    <iframe id='frame' style='left: 300px; top: 60px; width: 200px; height: 200px; border: 10px solid'\
    srcdoc=\"<style>body { margin: 0 }</style><p style='margin: 20px; width: 80px; height: 50px'>In</p>\"></iframe>\
    <script>host.attachShadow({ mode: 'open' }).innerHTML =\
    `<div style='margin-left: 30px; width: 90px; height: 40px'></div>`</script>";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_click_selects_an_element_of_the_page() {
    let pages = Pages::serve(&[("/elements.html", ELEMENTS)]);
    let mut browser = Browser::start_with(&[pages.url("/elements.html")], Frames::Remote);
    browser.wait_for_eval(
        "JSON.stringify(!!frame.contentDocument?.querySelector('p'))",
        json!(true),
    );
    let card = browser.page_rect("#card");
    let origin = (card.x - 40., card.y - 60.);
    let at = |x: f64, y: f64| (origin.0 + x, origin.1 + y);

    browser.request(json!({ "op": "page_screenshot", "action": "start" }));
    browser.wait_for("the still of the page", |state| {
        state["screenshot"]["stage"] == "selecting"
    });
    let is = |value: &serde_json::Value, expected: [f64; 4]| {
        value.as_array().is_some_and(|sides| {
            sides
                .iter()
                .zip(expected)
                .all(|(side, expected)| (side.as_f64().unwrap() - expected).abs() < 1.)
        })
    };
    let card = [40., 60., 200., 120.];
    for (what, position, expected) in [
        (
            "an element in a shadow root",
            at(90., 240.),
            [70., 220., 90., 40.],
        ),
        (
            "an element in a frame",
            at(340., 100.),
            [330., 90., 80., 50.],
        ),
        ("the parent of a tiny element", at(93., 113.), card),
    ] {
        browser.hover_until(what, position, |state| {
            is(&state["screenshot"]["element"], expected)
        });
    }
    // The real pointer can move between the hover and the click, and then the click selects nothing.
    let selected = (0..20).any(|_| {
        let state = browser.hover_until("the element to click", at(93., 113.), |state| {
            is(&state["screenshot"]["element"], card) || is(&state["screenshot"]["selection"], card)
        });
        if is(&state["screenshot"]["selection"], card) {
            return true;
        }
        browser.mouse("click", at(93., 113.), json!({}));
        false
    });
    assert!(selected, "a click selects the element");
}

const FRAMES: &str = "<!doctype html><title>Frames</title>\
    <style>body { margin: 0; height: 3000px; background: #ff0000 }\
    iframe { position: absolute; left: 0; width: 200px; height: 200px; border: 0 }</style>\
    <iframe style='top: 1000px' srcdoc='<style>html { background: #00ff00 }</style>'></iframe>\
    <iframe style='top: 1200px' sandbox srcdoc='<style>html { background: #0000ff }</style>'></iframe>";

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn what_the_page_shows_includes_its_frames() {
    let pages = Pages::serve(&[("/frames.html", FRAMES)]);
    for frames in [Frames::Remote, Frames::Copied] {
        let mut browser = Browser::start_with(&[pages.url("/frames.html")], frames);
        browser.wait_for_eval("JSON.stringify(document.readyState)", json!("complete"));
        browser.eval("scrollTo(0, 1000)");
        browser.wait_for_eval("JSON.stringify(scrollY)", json!(1000));
        let viewport = browser.eval("JSON.stringify([innerWidth, innerHeight, devicePixelRatio])");
        let [width, height, ratio]: [f64; 3] = serde_json::from_value(viewport).unwrap();

        browser.request(json!({ "op": "page_screenshot", "action": "start" }));
        browser.wait_for("the still of the page", |state| {
            state["screenshot"]["stage"] == "selecting"
        });
        browser.request(json!({ "op": "page_screenshot", "action": "visible" }));
        let path = download(&mut browser);
        let (saved_width, saved_height, pixels) = decode(&path);
        assert_eq!(
            [saved_width as f64, saved_height as f64],
            [(width * ratio).round(), (height * ratio).round()],
            "only what the page shows is saved, with {frames:?} frames"
        );
        let at = |x: f64, y: f64| {
            let position = ((x * ratio) as usize, (y * ratio) as usize);
            color(&pixels, saved_width, position)
        };
        assert_eq!(
            at(100., 100.),
            [0, 255, 0],
            "a frame, with {frames:?} frames"
        );
        assert_eq!(
            at(100., 300.),
            [0, 0, 255],
            "a sandboxed frame, with {frames:?} frames"
        );
        assert_eq!(
            at(300., 100.),
            [255, 0, 0],
            "the page, with {frames:?} frames"
        );
    }
}
