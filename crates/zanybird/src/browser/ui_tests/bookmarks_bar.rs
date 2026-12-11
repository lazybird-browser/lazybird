use std::time::Duration;

use gpui::{TestAppContext, px};

use super::BrowserTest;
use crate::{
    browser::bookmarks_bar::BOOKMARKS_BAR_HEIGHT,
    engine::{AppearanceSettings, Command, EngineEvent, ShowBookmarksBar},
};

impl BrowserTest {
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
fn the_bar_slides_in_and_out_when_the_setting_changes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::Never);

    test.set_show_bookmarks_bar(ShowBookmarksBar::Always);
    assert!(test.shows("bookmarks-bar"));
    let slide = test.find("bookmarks-bar-slide").expect("the bar slides");
    assert!(slide.size.height < px(BOOKMARKS_BAR_HEIGHT));
    test.wait(Duration::from_millis(400));
    assert!(!test.shows("bookmarks-bar-slide"));
    let bar = test.find("bookmarks-bar").expect("the bar shows");
    assert_eq!(bar.size.height, px(BOOKMARKS_BAR_HEIGHT));

    test.set_show_bookmarks_bar(ShowBookmarksBar::Never);
    assert!(!test.shows("bookmarks-bar"));
    assert!(test.shows("bookmarks-bar-sliding-out"));
    test.wait(Duration::from_millis(400));
    assert!(!test.shows("bookmarks-bar-sliding-out"));
}

#[gpui::test]
fn the_bar_does_not_slide_when_the_window_opens_or_the_tab_changes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    // The window shows the bar until the first settings come.
    test.set_show_bookmarks_bar(ShowBookmarksBar::OnNewTabPage);
    assert!(!test.shows("bookmarks-bar-sliding-out"));

    test.keys("secondary-t");
    assert!(test.shows("bookmarks-bar"));
    assert!(!test.shows("bookmarks-bar-slide"));
}

#[gpui::test]
fn the_bar_shows_only_on_the_new_tab_page_when_the_settings_say_so(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::OnNewTabPage);
    assert!(!test.shows("bookmarks-bar"));
    test.keys("secondary-t");
    assert!(test.shows("bookmarks-bar"));
}

#[gpui::test]
fn the_bookmarks_bar_key_changes_the_setting(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::Never);
    test.keys("secondary-shift-b");
    assert!(
        test.commands()
            .contains(&Command::SetShowBookmarksBar(ShowBookmarksBar::Always))
    );
    // The key only changes the setting. The browser shows the bar when the engine reports the changed setting.
    test.set_show_bookmarks_bar(ShowBookmarksBar::Always);
    assert!(test.shows("bookmarks-bar"));

    test.keys("secondary-shift-b");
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
