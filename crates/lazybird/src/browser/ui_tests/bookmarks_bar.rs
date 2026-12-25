use std::time::Duration;

use gpui::{TestAppContext, px};

use super::BrowserTest;
use crate::{
    bookmarks::BookmarkNode,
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

    /// The bookmarks as an outline. A folder's items follow it, further in.
    fn outline(&mut self) -> Vec<String> {
        fn add(items: &[BookmarkNode], depth: usize, outline: &mut Vec<String>) {
            for item in items {
                let indent = "  ".repeat(depth);
                match item {
                    BookmarkNode::Bookmark { url, title, .. } => {
                        outline.push(format!("{indent}{title}: {url}"))
                    }
                    BookmarkNode::Folder {
                        title, children, ..
                    } => {
                        outline.push(format!("{indent}{title}/"));
                        add(children, depth + 1, outline);
                    }
                }
            }
        }
        self.read(|browser, _| {
            let mut outline = Vec::new();
            add(browser.bookmarks.borrow().items(), 0, &mut outline);
            outline
        })
    }

    fn add_folder(&mut self, name: &str) {
        self.right_click("bookmarks-bar");
        self.choose_menu_item("New Folder…");
        self.type_text(name);
        self.keys("enter");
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

#[gpui::test]
fn the_key_adds_the_page_and_takes_it_away(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-d");
    assert_eq!(test.outline(), ["Page: https://example.com"]);
    assert!(test.shows("bookmark-0"));
    assert!(!test.shows("bookmarks-bar-hint"));

    test.keys("secondary-d");
    assert_eq!(test.outline(), [""; 0]);
    assert!(!test.shows("bookmark-0"));
}

#[gpui::test]
fn a_new_bookmark_starts_from_the_page_and_can_change(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.right_click("bookmarks-bar");
    test.choose_menu_item("Add Bookmark…");
    // The name is selected, so typing replaces it.
    test.type_text("Example");
    test.click("bookmark-save");
    assert!(!test.shows("bookmark-editor"));
    assert_eq!(test.outline(), ["Example: https://example.com"]);

    test.right_click("bookmark-0");
    test.choose_menu_item("Edit…");
    test.click("bookmark-url");
    test.keys("secondary-a");
    test.type_text("https://ladybird.org");
    test.keys("enter");
    assert_eq!(test.outline(), ["Example: https://ladybird.org"]);
}

#[gpui::test]
fn the_editor_stays_open_until_the_bookmark_has_a_url(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-d");
    test.right_click("bookmark-0");
    test.choose_menu_item("Edit…");
    test.click("bookmark-url");
    test.keys("secondary-a backspace enter");
    assert!(test.shows("bookmark-error"));
    assert_eq!(test.outline(), ["Page: https://example.com"]);

    test.keys("escape");
    assert!(!test.shows("bookmark-editor"));
    assert_eq!(test.outline(), ["Page: https://example.com"]);
}

#[gpui::test]
fn a_folder_needs_a_name(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.right_click("bookmarks-bar");
    test.choose_menu_item("New Folder…");
    test.keys("enter");
    assert!(test.shows("bookmark-error"));
    test.click("bookmark-cancel");
    assert_eq!(test.outline(), [""; 0]);
}

#[gpui::test]
fn bookmarks_go_into_folders_and_out_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-d");
    test.add_folder("Birds");
    assert_eq!(test.outline(), ["Page: https://example.com", "Birds/"]);

    let from = test.find("bookmark-0").unwrap().center();
    let to = test.find("bookmark-1").unwrap().center();
    test.drag(from, to);
    assert_eq!(test.outline(), ["Birds/", "  Page: https://example.com"]);

    // A folder made from the menu of a folder goes into it.
    test.right_click("bookmark-0");
    test.choose_menu_item("New Folder…");
    test.type_text("Herons");
    test.keys("enter");
    assert_eq!(
        test.outline(),
        ["Birds/", "  Page: https://example.com", "  Herons/"]
    );
    test.right_click("bookmark-0");
    let labels = test.menu_labels();
    assert!(
        !labels
            .iter()
            .any(|label| label.starts_with("Move To > ") && label.contains("Herons")),
        "a folder can't go into itself: {labels:?}"
    );
    test.choose_menu_item("Rename…");
    test.type_text("Water birds");
    test.keys("enter");
    assert_eq!(test.outline()[0], "Water birds/");
}

#[gpui::test]
fn the_menu_of_a_bookmark_moves_and_deletes_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-d");
    test.add_folder("Birds");
    test.right_click("bookmark-0");
    test.choose_menu_item("Move To > Birds");
    assert_eq!(test.outline(), ["Birds/", "  Page: https://example.com"]);

    test.right_click("bookmark-0");
    test.choose_menu_item("Delete");
    assert_eq!(test.outline(), [""; 0], "the folder takes its items along");
}

#[gpui::test]
fn a_click_opens_the_bookmark_in_the_tab_or_in_a_new_one(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-d");
    let tab = test.active_tab();
    test.change_url(tab, "https://elsewhere.example");
    test.commands();

    test.click("bookmark-0");
    assert!(test.commands().iter().any(
        |command| matches!(command, Command::Load { tab: loaded, text, .. }
            if *loaded == tab && text == "https://example.com")
    ));

    test.right_click("bookmark-0");
    test.choose_menu_item("Open in New Tab");
    assert_eq!(test.tabs().len(), 2);
}
