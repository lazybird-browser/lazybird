use std::process::Command;

use serde_json::json;

use crate::support::{Browser, Pages};

/// Ladybird keeps the screen on while a video with sound plays. It has no `navigator.wakeLock` yet.
const VIDEO: &str = r#"<!doctype html><title>video</title>
<video id=video src="/video-with-sound.webm" loop muted></video>"#;

/// Whether macOS lists an assertion of the process that keeps the display on.
fn keeps_the_display_awake(pid: u32) -> bool {
    let output = Command::new("pmset")
        .args(["-g", "assertions"])
        .output()
        .expect("pmset runs");
    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        line.trim_start().starts_with(&format!("pid {pid}("))
            && line.contains("PreventUserIdleDisplaySleep")
    })
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn a_playing_video_keeps_the_display_awake() {
    let pages = Pages::serve_with_files(
        &[("/video.html", VIDEO)],
        &[(
            "/video-with-sound.webm",
            include_bytes!("fixtures/video-with-sound.webm"),
        )],
    );
    let mut browser = Browser::start(&[pages.url("/video.html")]);
    let pid = browser.pid();
    assert!(!keeps_the_display_awake(pid));

    browser.eval("document.getElementById('video').play().then(() => 'playing')");
    browser.wait_until("the display to be kept awake", || {
        keeps_the_display_awake(pid)
    });

    browser.eval("document.getElementById('video').pause()");
    browser.wait_for_eval(
        "String(document.getElementById('video').paused)",
        json!(true),
    );
    browser.wait_until("the display to be let sleep", || {
        !keeps_the_display_awake(pid)
    });
}
