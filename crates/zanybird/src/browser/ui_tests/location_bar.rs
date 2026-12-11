use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, Suggestion, SuggestionKind};

fn reddit(can_be_inline_completed: bool) -> Suggestion {
    Suggestion {
        kind: SuggestionKind::History,
        text: "https://www.reddit.com/".into(),
        display_text: "reddit.com".into(),
        title: Some("Reddit".into()),
        subtitle: None,
        can_be_inline_completed,
    }
}

fn search(text: &str) -> Suggestion {
    Suggestion {
        kind: SuggestionKind::Search,
        text: text.into(),
        display_text: text.into(),
        title: None,
        subtitle: None,
        can_be_inline_completed: false,
    }
}

impl BrowserTest {
    fn location_text(&mut self) -> (String, String) {
        self.read(|browser, cx| {
            let location_bar = browser.location_bar.read(cx);
            (location_bar.text(cx), location_bar.selected_text(cx))
        })
    }

    /// Answers the newest query for suggestions, as the engine does. Returns the query.
    fn answer_suggestions(&mut self, suggestions: Vec<Suggestion>) -> u64 {
        let query = self
            .commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::QuerySuggestions { query, .. } => Some(query),
                _ => None,
            })
            .next_back()
            .expect("the location bar asked for suggestions");
        self.send(EngineEvent::Suggestions { query, suggestions });
        query
    }

    fn loads(&self) -> Vec<(String, bool)> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::Load {
                    text,
                    from_location_bar,
                    ..
                } => Some((text, from_location_bar)),
                _ => None,
            })
            .collect()
    }
}

#[gpui::test]
fn typing_completes_to_a_site_the_user_goes_to(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true), search("redd")]);
    assert_eq!(test.location_text(), ("reddit.com".into(), "it.com".into()));

    test.keys("enter");
    assert_eq!(test.loads(), [("https://www.reddit.com/".into(), true)]);
}

#[gpui::test]
fn a_suggestion_that_ladybird_does_not_complete_leaves_the_text_as_typed(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(false), search("redd")]);
    assert_eq!(test.location_text(), ("redd".into(), "".into()));

    test.keys("enter");
    assert_eq!(test.loads(), [("redd".into(), true)]);
}

#[gpui::test]
fn typing_on_into_the_completion_keeps_it_before_new_suggestions_come(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true)]);

    test.type_text("i");
    assert_eq!(test.location_text(), ("reddit.com".into(), "t.com".into()));

    test.type_text("x");
    assert_eq!(test.location_text(), ("reddix".into(), "".into()));
}

#[gpui::test]
fn deleting_the_completion_keeps_it_away_until_the_user_types_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true)]);

    test.keys("backspace");
    assert_eq!(test.location_text(), ("redd".into(), "".into()));
    test.answer_suggestions(vec![reddit(true)]);
    assert_eq!(test.location_text(), ("redd".into(), "".into()));

    test.type_text("i");
    assert_eq!(test.location_text(), ("reddit.com".into(), "t.com".into()));
}

#[gpui::test]
fn new_suggestions_keep_a_completion_the_user_accepted(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    // The engine sends the local suggestions first, then all of them.
    let query = test.answer_suggestions(vec![reddit(true)]);
    test.keys("right");

    test.send(EngineEvent::Suggestions {
        query,
        suggestions: vec![search("redd")],
    });
    assert_eq!(test.location_text(), ("reddit.com".into(), "".into()));
}

#[gpui::test]
fn escape_takes_the_completion_back(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-l");
    test.type_text("redd");
    test.answer_suggestions(vec![reddit(true)]);

    test.keys("escape");
    assert_eq!(test.location_text(), ("redd".into(), "".into()));
}
