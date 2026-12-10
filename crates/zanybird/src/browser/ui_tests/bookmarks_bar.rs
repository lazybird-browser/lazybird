//! The bookmarks bar, which shows as Ladybird's settings say, and which ⌘⇧B shows and hides through them.

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{AppearanceSettings, Command, EngineEvent, ShowBookmarksBar};

impl BrowserTest {
    /// Has the engine say that the settings show the bookmarks bar so, as it does when they change.
    fn set_show_bookmarks_bar(&mut self, show: ShowBookmarksBar) {
        self.send(EngineEvent::AppearanceSettings(AppearanceSettings {
            show_bookmarks_bar: show,
            ..Default::default()
        }));
    }
}

#[gpui::test]
fn the_bar_shows_without_bookmarks_with_a_hint(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::Always);
    assert!(test.shows("bookmarks-bar"));
    assert!(test.shows("bookmarks-bar-hint"));

    test.set_show_bookmarks_bar(ShowBookmarksBar::Never);
    assert!(!test.shows("bookmarks-bar"));
}

#[gpui::test]
fn the_bar_shows_only_on_the_new_tab_page_when_the_settings_say_so(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::OnNewTabPage);
    assert!(!test.shows("bookmarks-bar"));
    test.keys("cmd-t");
    assert!(test.shows("bookmarks-bar"));
}

#[gpui::test]
fn the_bookmarks_bar_key_changes_the_setting(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::Never);
    test.keys("cmd-shift-b");
    assert!(
        test.commands()
            .contains(&Command::SetShowBookmarksBar(ShowBookmarksBar::Always))
    );
    // The bar shows once the settings say it does, which they tell the browser back.
    test.set_show_bookmarks_bar(ShowBookmarksBar::Always);
    assert!(test.shows("bookmarks-bar"));

    test.keys("cmd-shift-b");
    assert!(
        test.commands()
            .contains(&Command::SetShowBookmarksBar(ShowBookmarksBar::Never))
    );
}

#[gpui::test]
fn the_bar_spans_the_page_rather_than_the_sidebar(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::Always);
    let bar = test.find("bookmarks-bar").expect("the bar shows");
    let page = test.find("page-area").expect("the page shows");
    assert_eq!(bar.left(), page.left());
    assert_eq!(bar.bottom(), page.top());
}
