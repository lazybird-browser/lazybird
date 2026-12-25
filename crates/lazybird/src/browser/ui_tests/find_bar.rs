//! The end-to-end tests in `tests/e2e/find.rs` check what the engine and the script find.

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, TabId};

/// The options that the bar gave the script, without the script itself.
#[derive(Debug, PartialEq)]
struct ScriptRun {
    request: u64,
    options: serde_json::Value,
}

fn script_runs(commands: &[Command]) -> Vec<ScriptRun> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Evaluate {
                request, script, ..
            } => {
                let (_, rest) = script.split_once("const options = ")?;
                let (options, _) = rest.split_once(";\n")?;
                Some(ScriptRun {
                    request: *request,
                    options: serde_json::from_str(options).expect("the options are JSON"),
                })
            }
            _ => None,
        })
        .collect()
}

fn engine_finds(commands: &[Command]) -> Vec<Command> {
    commands
        .iter()
        .filter(|command| {
            matches!(
                command,
                Command::Find { .. }
                    | Command::FindNext(_)
                    | Command::FindPrevious(_)
                    | Command::FindEnd(_)
            )
        })
        .cloned()
        .collect()
}

impl BrowserTest {
    fn find_result(&mut self) -> String {
        self.read(|browser, cx| {
            let bar = browser.find_bar.as_ref().expect("the find bar is open");
            bar.result_text(cx).to_string()
        })
    }

    fn find_text(&mut self) -> String {
        self.read(|browser, cx| {
            let bar = browser.find_bar.as_ref().expect("the find bar is open");
            bar.text(cx).to_string()
        })
    }

    fn engine_found(&mut self, tab: TabId, current_match: usize, match_count: usize) {
        self.send(EngineEvent::FindResult {
            tab,
            current_match,
            match_count: Some(match_count),
        });
    }

    fn script_found(&mut self, tab: TabId, request_id: u64, result: &str) {
        self.send(EngineEvent::ScriptResult {
            tab,
            request_id,
            text: Some(result.into()),
        });
    }
}

#[gpui::test]
fn typing_searches_and_enter_moves_between_the_matches(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.keys("secondary-f");
    assert!(test.shows("find-bar"));
    test.commands();

    test.type_text("bird");
    let commands = test.commands();
    assert_eq!(
        engine_finds(&commands).last(),
        Some(&Command::Find {
            tab,
            text: "bird".into(),
            case_sensitive: false
        })
    );
    test.engine_found(tab, 0, 3);
    assert_eq!(test.find_result(), "1 of 3");

    test.keys("enter");
    test.keys("shift-enter");
    test.keys("secondary-g");
    test.keys("secondary-shift-g");
    test.click("find-next");
    test.click("find-previous");
    assert_eq!(
        engine_finds(&test.commands()),
        [
            Command::FindNext(tab),
            Command::FindPrevious(tab),
            Command::FindNext(tab),
            Command::FindPrevious(tab),
            Command::FindNext(tab),
            Command::FindPrevious(tab),
        ]
    );

    test.engine_found(tab, 0, 0);
    assert_eq!(test.find_result(), "No matches");
}

#[gpui::test]
fn match_case_searches_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.keys("secondary-f");
    test.type_text("Bird");
    test.commands();
    test.click("find-case");
    assert_eq!(
        engine_finds(&test.commands()),
        [Command::Find {
            tab,
            text: "Bird".into(),
            case_sensitive: true
        }]
    );
}

#[gpui::test]
fn the_script_finds_whole_words_and_regular_expressions(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.keys("secondary-f");
    test.type_text("b.rd");
    test.commands();

    test.click("find-word");
    test.click("find-regex");
    let commands = test.commands();
    assert_eq!(
        engine_finds(&commands),
        [Command::FindEnd(tab), Command::FindEnd(tab)],
        "the engine takes its own highlights away"
    );
    let runs = script_runs(&commands);
    let options = |word: bool, regex: bool, action: &str| {
        serde_json::json!({
            "action": action,
            "query": "b.rd",
            "caseSensitive": false,
            "word": word,
            "regex": regex,
            "select": true,
        })
    };
    assert_eq!(runs[0].options, options(true, false, "search"));
    assert_eq!(runs[1].options, options(true, true, "search"));

    test.script_found(
        tab,
        runs[1].request,
        r#"{"count":2,"index":0,"markers":[0.1,0.9]}"#,
    );
    assert_eq!(test.find_result(), "1 of 2");
    // A late answer of the engine's own search does not count.
    test.engine_found(tab, 4, 9);
    // Neither does the answer to the run before.
    test.script_found(
        tab,
        runs[0].request,
        r#"{"count":7,"index":0,"markers":[]}"#,
    );
    assert_eq!(test.find_result(), "1 of 2");

    test.keys("enter");
    let runs = script_runs(&test.commands());
    assert_eq!(runs[0].options, options(true, true, "next"));
    test.script_found(
        tab,
        runs[0].request,
        r#"{"count":2,"index":1,"markers":[0.1,0.9]}"#,
    );
    assert_eq!(test.find_result(), "2 of 2");
}

#[gpui::test]
fn a_regular_expression_that_is_wrong_says_so_until_it_is_right(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.keys("secondary-f");
    test.click("find-regex");
    test.type_text("(a");
    let request = script_runs(&test.commands()).last().unwrap().request;
    test.script_found(tab, request, r#"{"error":"Unterminated group"}"#);
    assert_eq!(test.find_result(), "Invalid");

    test.type_text(")");
    let request = script_runs(&test.commands()).last().unwrap().request;
    test.script_found(tab, request, r#"{"count":1,"index":0,"markers":[0.5]}"#);
    assert_eq!(test.find_result(), "1 of 1");
}

#[gpui::test]
fn escape_ends_the_search_and_the_bar_keeps_the_last_text(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.keys("secondary-f");
    test.type_text("bird");
    test.commands();

    test.keys("escape");
    assert!(!test.shows("find-bar"));
    let commands = test.commands();
    assert_eq!(engine_finds(&commands), [Command::FindEnd(tab)]);
    assert_eq!(script_runs(&commands)[0].options["action"], "end");
    assert!(test.update(|browser, window, _| browser.page_focus.is_focused(window)));

    test.keys("secondary-g");
    assert_eq!(test.find_text(), "bird");
    // The text is selected, so typing replaces it.
    test.type_text("egg");
    assert_eq!(test.find_text(), "egg");
}
