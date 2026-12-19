use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, TabId};

const ARTICLE: &str = "https://example.com/article";

impl BrowserTest {
    /// The scripts that the window asked the tab to evaluate, with their request IDs.
    fn evaluated_on(&mut self, tab: TabId) -> Vec<(u64, String)> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                Command::Evaluate {
                    tab: script_tab,
                    request,
                    script,
                } if script_tab == tab => Some((request, script)),
                _ => None,
            })
            .collect()
    }

    /// Loads the page, and answers the window's check of whether the page has an article.
    fn load_article(&mut self, tab: TabId, url: &str, readerable: bool) {
        self.load(tab, url, "Article");
        let check = self
            .evaluated_on(tab)
            .into_iter()
            .find(|(_, script)| script.contains("isProbablyReaderable(document)"))
            .expect("the window checks the page for an article");
        self.answer(tab, check.0, &format!(r#"{{"readerable":{readerable}}}"#));
    }

    fn answer(&mut self, tab: TabId, request: u64, text: &str) {
        self.send(EngineEvent::ScriptResult {
            tab,
            request_id: request,
            text: Some(text.into()),
        });
    }

    /// Answers the script that replaces the page with its article.
    fn open_reader_view(&mut self, tab: TabId) {
        let open = self
            .evaluated_on(tab)
            .into_iter()
            .find(|(_, script)| script.contains("new Readability("))
            .expect("the window asks the page for its article");
        self.answer(tab, open.0, r#"{"ok":true}"#);
    }

    fn reloaded(&mut self, tab: TabId) -> bool {
        self.commands()
            .iter()
            .any(|command| matches!(command, Command::Reload(reloaded) if *reloaded == tab))
    }
}

#[gpui::test]
fn the_button_shows_only_for_a_page_with_an_article(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load_article(tab, ARTICLE, false);
    assert!(!test.shows("reader-view-button"));

    test.load_article(tab, ARTICLE, true);
    assert!(test.shows("reader-view-button"));
}

#[gpui::test]
fn the_button_opens_reader_view_and_reloading_closes_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load_article(tab, ARTICLE, true);

    test.click("reader-view-button");
    test.open_reader_view(tab);
    assert!(test.shows("reader-view-button"));

    test.click("reader-view-button");
    assert!(test.reloaded(tab));
}

#[gpui::test]
fn the_shortcut_opens_and_closes_reader_view(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load_article(tab, ARTICLE, true);

    test.keys("secondary-alt-r");
    test.open_reader_view(tab);
    test.keys("secondary-alt-r");
    assert!(test.reloaded(tab));
}

#[gpui::test]
fn the_shortcut_does_nothing_on_a_page_without_an_article(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load_article(tab, ARTICLE, false);

    test.keys("secondary-alt-r");
    assert!(test.evaluated_on(tab).is_empty());
    assert!(!test.reloaded(tab));
}

#[gpui::test]
fn a_page_that_finds_no_article_hides_the_button(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load_article(tab, ARTICLE, true);

    test.click("reader-view-button");
    let open = test
        .evaluated_on(tab)
        .into_iter()
        .find(|(_, script)| script.contains("new Readability("))
        .expect("the window asks the page for its article");
    test.answer(tab, open.0, r#"{"ok":false}"#);
    assert!(!test.shows("reader-view-button"));
}

#[gpui::test]
fn another_page_hides_the_button_but_a_link_within_the_page_does_not(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load_article(tab, ARTICLE, true);

    test.send(EngineEvent::UrlChanged(tab, format!("{ARTICLE}#comments")));
    assert!(test.shows("reader-view-button"));

    test.send(EngineEvent::UrlChanged(
        tab,
        "https://example.com/other".into(),
    ));
    assert!(!test.shows("reader-view-button"));
}

#[gpui::test]
fn pages_of_the_browser_are_not_checked_for_an_article(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.load(tab, "about:settings", "Settings");
    assert!(
        test.evaluated_on(tab)
            .iter()
            .all(|(_, script)| !script.contains("isProbablyReaderable"))
    );
}
