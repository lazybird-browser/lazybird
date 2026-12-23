use serde_json::{Value, json};

use crate::support::{Browser, Pages};

const WORDS: &str = r#"<!doctype html><title>words</title>
<p style="font: 32px Georgia, serif"><span id=word>serendipity</span> happens</p>
<script>
function selectWord() {
  const range = document.createRange();
  range.selectNodeContents(document.getElementById('word'));
  getSelection().removeAllRanges();
  getSelection().addRange(range);
  return 'selected';
}
</script>"#;

fn definition_of(state: &Value, text: &str) -> bool {
    state["definition"]["text"] == text
}

#[test]
#[ignore = "needs the Ladybird build and a window session, and shows the system's definition popover"]
fn a_force_click_looks_up_the_word_under_the_pointer() {
    let pages = Pages::serve(&[("/words.html", WORDS)]);
    let mut browser = Browser::start(&[pages.url("/words.html")]);
    browser.wait_for("the page", |state| state["tabs"][0]["title"] == "words");
    let word = browser.page_rect("#word");
    browser.request(json!({ "op": "look_up", "selector": "#word" }));
    let state = browser.wait_for("the definition", |state| {
        definition_of(state, "serendipity")
    });
    let definition = &state["definition"];
    assert!(definition["font"].is_string(), "{definition:#}");
    // The popover draws the word over the page's word, from the start of its baseline.
    let position = &definition["window_position"];
    let (x, y) = (
        position[0].as_f64().unwrap_or_default(),
        position[1].as_f64().unwrap_or_default(),
    );
    assert!(
        (word.x - 2. ..word.x + word.width / 2.).contains(&x)
            && (word.y..word.y + word.height + 2.).contains(&y),
        "the baseline starts at ({x}, {y}), outside the word at ({}, {}) of {} by {}",
        word.x,
        word.y,
        word.width,
        word.height
    );
}

#[test]
#[ignore = "needs the Ladybird build and a window session, and shows the system's definition popover"]
fn the_context_menu_looks_up_the_selected_word() {
    let pages = Pages::serve(&[("/words.html", WORDS)]);
    let mut browser = Browser::start(&[pages.url("/words.html")]);
    browser.wait_for_eval("selectWord()", json!("selected"));
    let word = browser.page_rect("#word").center();
    browser.mouse("click", word, json!({ "button": "right" }));
    let item = "Look Up “serendipity”";
    browser.wait_for("the menu", |state| {
        state["menu"]
            .as_array()
            .is_some_and(|items| items.contains(&json!(item)))
    });
    browser.request(json!({ "op": "menu", "item": item }));
    browser.wait_for("the definition", |state| {
        definition_of(state, "serendipity")
    });
}
