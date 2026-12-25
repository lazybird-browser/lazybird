use std::process::Command;

use serde_json::json;

use crate::support::{Browser, Frames, Pages};

const PAGE: &str = "<!doctype html><title>page</title><h1>Hello</h1>
<button id=ask onclick=\"confirm('Sure?')\">Ask</button>
<button id=notify onclick='Notification.requestPermission()'>Notify</button>";

/// Kills the processes that show pages. Only the browser of the test is their ancestor.
fn crash_pages(browser: &Browser) {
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
    let pages: Vec<String> = processes
        .iter()
        .filter(|(pid, _, line)| line.contains("ladybird-render") && is_descendant(*pid))
        .map(|(pid, _, _)| pid.to_string())
        .collect();
    assert!(!pages.is_empty(), "no process shows a page:\n{listing}");
    let status = Command::new("kill")
        .arg("-SEGV")
        .args(&pages)
        .status()
        .expect("kill runs");
    assert!(status.success(), "the processes {pages:?} are killed");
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
