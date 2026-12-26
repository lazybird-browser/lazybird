use std::process::Command;

use serde_json::json;

use crate::support::{Browser, Frames, Pages};

const PAGE: &str = "<!doctype html><title>page</title><h1>Hello</h1>
<button id=ask onclick=\"confirm('Sure?')\">Ask</button>
<button id=notify onclick='Notification.requestPermission()'>Notify</button>";

/// The processes that show pages. Only the browser of the test is their ancestor.
fn page_processes(browser: &Browser) -> Vec<u32> {
    let output = Command::new("ps")
        .args(["-axo", "pid=,ppid=,comm="])
        .output()
        .expect("the list of processes");
    let listing = String::from_utf8_lossy(&output.stdout).into_owned();
    let processes: Vec<(u32, u32, &str)> = listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let parent = fields.next()?.parse().ok()?;
            Some((pid, parent, line))
        })
        .collect();
    let is_descendant = |mut pid: u32| {
        while let Some((_, parent, _)) = processes.iter().find(|process| process.0 == pid) {
            if *parent == browser.pid() {
                return true;
            }
            pid = *parent;
        }
        false
    };
    let pages: Vec<u32> = processes
        .iter()
        .filter(|(pid, _, line)| line.contains("ladybird-render") && is_descendant(*pid))
        .map(|(pid, _, _)| *pid)
        .collect();
    assert!(!pages.is_empty(), "no process shows a page:\n{listing}");
    pages
}

fn crash_process(pid: u32) {
    let status = Command::new("kill")
        .args(["-SEGV", &pid.to_string()])
        .status()
        .expect("kill runs");
    assert!(status.success(), "the process {pid} is killed");
}

fn crash_pages(browser: &Browser) {
    for pid in page_processes(browser) {
        crash_process(pid);
    }
}

fn a_crashed_page_comes_back(frames: Frames) {
    let pages = Pages::serve(&[("/", PAGE)]);
    let mut browser = Browser::start_with(&[pages.url("/")], frames);
    crash_pages(&browser);
    browser.wait_for("the crash", |state| state["tabs"][0]["crash"] == "Crashed");

    browser.action("lazybird::Reload");
    browser.wait_for("the page", |state| state["tabs"][0]["crash"].is_null());
    browser.wait_for_eval("document.title", json!("page"));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_crashed_page_comes_back_with_a_reload() {
    a_crashed_page_comes_back(Frames::Copied);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_crashed_page_in_a_remote_layer_comes_back_with_a_reload() {
    a_crashed_page_comes_back(Frames::Remote);
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_crash_takes_the_questions_of_the_page_along() {
    let pages = Pages::serve(&[("/", PAGE)]);
    let mut browser = Browser::start(&[pages.url("/")]);
    browser.click_page("#ask");
    browser.wait_for("the dialog", |state| !state["dialog"].is_null());
    crash_pages(&browser);
    browser.wait_for("the crash without the dialog", |state| {
        state["tabs"][0]["crash"] == "Crashed" && state["dialog"].is_null()
    });

    browser.action("lazybird::Reload");
    browser.wait_for("the page", |state| state["tabs"][0]["crash"].is_null());
    browser.click_page("#ask");
    browser.wait_for("the dialog of the new page", |state| {
        !state["dialog"].is_null()
    });
    browser.answer("dialog", json!({ "accept": false }));

    browser.click_page("#notify");
    browser.wait_for("the permission prompt", |state| {
        !state["permission"].is_null()
    });
    crash_pages(&browser);
    browser.wait_for("the crash without the permission prompt", |state| {
        state["tabs"][0]["crash"] == "Crashed" && state["permission"].is_null()
    });
}

/// Serves the frame and the page that shows it, and opens the page.
fn browser_with_frame() -> Browser {
    // `localhost` and `127.0.0.1` are two sites, so the frame has a process of its own.
    let frames = Pages::serve(&[(
        "/frame.html",
        "<!doctype html><button onclick='alert(1)'>Ask</button>
<input type=date style='position: absolute; left: 0; top: 60px; width: 200px'>",
    )]);
    let page = format!(
        "<!doctype html><title>page</title><iframe src='{}'></iframe>",
        frames.url("/frame.html").replace("localhost", "127.0.0.1")
    );
    let pages = Pages::serve(&[("/page.html", &page)]);
    Browser::start(&[pages.url("/page.html")])
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_dialog_goes_away_with_the_process_of_its_frame() {
    let mut browser = browser_with_frame();
    browser.click_in_frame("iframe");
    browser.wait_for("the dialog", |state| !state["dialog"].is_null());
    // The process of the page started before the one of its frame.
    let mut processes = page_processes(&browser);
    processes.sort_unstable();
    for pid in &processes[1..] {
        crash_process(*pid);
    }
    let state = browser.wait_for("the dialog to go", |state| state["dialog"].is_null());
    assert!(state["tabs"][0]["crash"].is_null(), "the page still shows");
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_date_picker_goes_away_with_its_frame() {
    let mut browser = browser_with_frame();
    let frame = browser.page_rect("iframe");
    // The icon that opens the picker is at the end of the input.
    let icon = (frame.x + 190., frame.y + 72.);
    browser.mouse("click", icon, json!({}));
    browser.wait_for("the date picker", |state| state["dialog"]["type"] == "date");
    browser.eval("document.querySelector('iframe').remove()");
    browser.wait_for("the date picker to go", |state| state["dialog"].is_null());
}
