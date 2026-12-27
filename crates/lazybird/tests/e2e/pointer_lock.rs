use serde_json::json;

use crate::support::{Browser, Pages};

const GAME: &str = r#"<!doctype html><title>game</title>
<canvas id=canvas width=300 height=200 style="background: teal"></canvas>
<script>
var moved = 0;
var escapes = 0;
var errors = 0;
canvas.addEventListener('click', () => canvas.requestPointerLock());
document.addEventListener('pointerlockerror', () => errors++);
document.addEventListener('mousemove', event => {
  if (document.pointerLockElement)
    moved += event.movementX * devicePixelRatio;
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape')
    escapes++;
});
function locked() { return document.pointerLockElement ? document.pointerLockElement.id : null; }
</script>"#;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the Ladybird build and a window session, and hides the cursor while the page holds it"]
fn a_click_locks_the_pointer_and_escape_gives_it_back() {
    use crate::support::Frames;

    fn notice(state: &serde_json::Value) -> Option<&str> {
        state["pointer_lock"]["notice"].as_str()
    }

    let pages = Pages::serve(&[("/game.html", GAME)]);
    let mut browser = Browser::start_with(&[pages.url("/game.html")], Frames::Remote);
    browser.request(json!({ "op": "activate" }));
    let canvas = browser.page_rect("#canvas").center();
    browser.mouse("click", canvas, json!({}));
    browser.wait_for_eval("locked()", json!("canvas"));
    let state = browser.wait_for("the notice", |state| notice(state).is_some());
    let host = pages
        .url("/")
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split([':', '/']).next())
        .map(str::to_owned)
        .unwrap_or_default();
    assert_eq!(
        notice(&state),
        Some(
            format!("{host} has control of your pointer. Press Esc to show your cursor.").as_str()
        )
    );

    // The pointer moves however far the mouse goes, in device pixels.
    for _ in 0..2 {
        browser.request(json!({ "op": "locked_move", "dx": 20, "dy": 0 }));
    }
    browser.wait_for_eval("String(Math.round(moved))", json!(40));

    browser.request(json!({ "op": "key", "keys": "escape" }));
    browser.wait_for_eval("locked()", json!(null));
    browser.wait_for("the lock to end", |state| state["pointer_lock"].is_null());
    assert_eq!(browser.eval("String(escapes)"), json!(0));
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn copies_of_frames_refuse_the_lock() {
    let pages = Pages::serve(&[("/game.html", GAME)]);
    let mut browser = Browser::start(&[pages.url("/game.html")]);
    browser.request(json!({ "op": "activate" }));
    let canvas = browser.page_rect("#canvas").center();
    browser.mouse("click", canvas, json!({}));
    browser.wait_for_eval("String(errors)", json!(1));
    assert_eq!(browser.eval("locked()"), json!(null));
    assert!(browser.state()["pointer_lock"].is_null());
}
