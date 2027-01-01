use std::{sync::Arc, time::Duration};

use gpui::{Image, ImageFormat, Modifiers, MouseButton, TestAppContext, point, px};

use super::BrowserTest;
use crate::{
    bookmarks::{BookmarkId, BookmarkNode},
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

    /// The engine reports the bookmarks: the page `a`, and the folder `f` with the page `b` and the folder `g`.
    pub(super) fn send_bookmarks(&mut self) {
        let bookmark = |id: &'static str| BookmarkNode::Bookmark {
            id: id.into(),
            url: format!("https://{id}.example/").into(),
            title: id.to_uppercase().into(),
            icon_hash: Some(format!("icon of {id}").into()),
        };
        let folder = |id: &'static str, title: &'static str, children| BookmarkNode::Folder {
            id: id.into(),
            title: title.into(),
            children,
        };
        self.send(EngineEvent::BookmarksChanged(vec![
            bookmark("a"),
            folder(
                "f",
                "Birds",
                vec![bookmark("b"), folder("g", "Herons", Vec::new())],
            ),
        ]));
        self.commands();
    }

    /// The commands since the last call that change the bookmarks.
    pub(super) fn bookmark_commands(&mut self) -> Vec<Command> {
        let mut commands = self.commands();
        commands.retain(|command| {
            matches!(
                command,
                Command::AddBookmark { .. }
                    | Command::AddBookmarkFolder { .. }
                    | Command::EditBookmark { .. }
                    | Command::RenameBookmarkFolder { .. }
                    | Command::MoveBookmark { .. }
                    | Command::RemoveBookmark(_)
            )
        });
        commands
    }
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
fn the_bar_shows_on_the_new_tab_page_of_an_extension(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::OnNewTabPage);
    let page = "extension://new-tab-extension/tab.html";
    test.send(EngineEvent::NewTabPage(page.into()));
    assert!(!test.shows("bookmarks-bar"));
    test.keys("secondary-t");
    assert!(test.shows("bookmarks-bar"));

    let tab = test.active_tab();
    test.load(tab, &format!("{page}#weather"), "New Tab");
    assert!(
        test.shows("bookmarks-bar"),
        "it is the same page at another fragment"
    );
    test.load(tab, "extension://new-tab-extension/options.html", "Options");
    assert!(!test.shows("bookmarks-bar"));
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

/// The tab shows `a.example`, which the bar has.
fn with_bookmarks(cx: &mut TestAppContext) -> BrowserTest {
    let mut test = BrowserTest::new(cx, &["https://a.example/"]);
    test.send_bookmarks();
    test
}

#[gpui::test]
fn the_hint_waits_until_the_engine_reports_no_bookmarks(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com/"]);
    test.set_show_bookmarks_bar(ShowBookmarksBar::Always);
    assert!(test.shows("bookmarks-bar"));
    assert!(!test.shows("bookmarks-bar-hint"));
    test.send(EngineEvent::BookmarksChanged(Vec::new()));
    assert!(test.shows("bookmarks-bar-hint"));
    test.send_bookmarks();
    assert!(!test.shows("bookmarks-bar-hint"));
    assert!(test.shows("bookmark-0"));

    test.set_show_bookmarks_bar(ShowBookmarksBar::Never);
    assert!(!test.shows("bookmarks-bar"));
}

#[gpui::test]
fn the_key_adds_the_page_and_takes_it_away(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://b.example/"]);
    let tab = test.active_tab();
    test.keys("secondary-d");
    assert_eq!(
        test.bookmark_commands(),
        [Command::AddBookmark {
            tab: Some(tab),
            folder: None,
            url: "https://b.example/".into(),
            title: "Page".into(),
            index: usize::MAX,
        }]
    );

    let is_bookmarked =
        |test: &mut BrowserTest| test.read(|browser, _| browser.active_tab_is_bookmarked());
    assert!(!is_bookmarked(&mut test));
    test.send_bookmarks();
    assert!(is_bookmarked(&mut test), "a folder has it");
    test.keys("secondary-d");
    assert_eq!(
        test.bookmark_commands(),
        [Command::RemoveBookmark("b".into())]
    );
}

#[gpui::test]
fn a_new_bookmark_starts_from_the_page_and_can_change(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let tab = test.active_tab();
    test.right_click("bookmark-1");
    test.choose_menu_item("Add Bookmark…");
    // The name is selected, so typing replaces it.
    test.type_text("Example");
    test.click("bookmark-save");
    assert!(!test.shows("bookmark-editor"));
    assert_eq!(
        test.bookmark_commands(),
        [Command::AddBookmark {
            tab: Some(tab),
            folder: Some("f".into()),
            url: "https://a.example/".into(),
            title: "Example".into(),
            index: usize::MAX,
        }]
    );

    test.right_click("bookmark-0");
    test.choose_menu_item("Edit…");
    test.click("bookmark-url");
    test.keys("secondary-a");
    test.type_text("https://ladybird.org");
    test.keys("enter");
    assert_eq!(
        test.bookmark_commands(),
        [Command::EditBookmark {
            id: "a".into(),
            url: "https://ladybird.org".into(),
            title: "A".into(),
        }]
    );
}

#[gpui::test]
fn the_editor_stays_open_until_the_bookmark_has_a_url(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.right_click("bookmark-0");
    test.choose_menu_item("Edit…");
    test.click("bookmark-url");
    test.keys("secondary-a backspace enter");
    assert!(test.shows("bookmark-error"));

    test.keys("escape");
    assert!(!test.shows("bookmark-editor"));
    assert_eq!(test.bookmark_commands(), []);
}

#[gpui::test]
fn tab_moves_through_the_fields_and_buttons_of_the_editor(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let edited = |url: &str, title: &str| {
        [Command::EditBookmark {
            id: "a".into(),
            url: url.into(),
            title: title.into(),
        }]
    };
    let open = |test: &mut BrowserTest| {
        test.right_click("bookmark-0");
        test.choose_menu_item("Edit…");
    };
    // The text of the field that Tab goes to is selected, so typing replaces it.
    open(&mut test);
    test.keys("tab");
    test.type_text("https://b.example/");
    test.keys("shift-tab");
    test.type_text("B");
    test.keys("enter");
    assert_eq!(test.bookmark_commands(), edited("https://b.example/", "B"));

    // Name, URL, Cancel, Save, and the name again.
    open(&mut test);
    test.keys("tab tab tab tab");
    test.type_text("C");
    test.keys("shift-tab enter");
    assert!(!test.shows("bookmark-editor"), "Enter presses Save");
    assert_eq!(test.bookmark_commands(), edited("https://a.example/", "C"));

    open(&mut test);
    test.keys("tab tab escape");
    assert!(
        !test.shows("bookmark-editor"),
        "Escape closes it from a button"
    );
    assert_eq!(test.bookmark_commands(), []);
}

#[gpui::test]
fn a_folder_needs_a_name(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.right_click("bookmark-1");
    test.choose_menu_item("New Folder…");
    test.keys("enter");
    assert!(test.shows("bookmark-error"));
    assert_eq!(test.bookmark_commands(), []);

    test.type_text("Swans");
    test.keys("enter");
    assert_eq!(
        test.bookmark_commands(),
        [Command::AddBookmarkFolder {
            parent: Some("f".into()),
            title: "Swans".into(),
        }]
    );

    test.right_click("bookmark-1");
    test.choose_menu_item("Rename…");
    test.type_text("Water birds");
    test.keys("enter");
    assert_eq!(
        test.bookmark_commands(),
        [Command::RenameBookmarkFolder {
            id: "f".into(),
            title: "Water birds".into(),
        }]
    );
}

/// Drags the bookmark to the place that is `fraction` of the width of `target` from its left edge.
fn drag_across(test: &mut BrowserTest, bookmark: &str, target: &str, fraction: f32) {
    let from = test.find(bookmark).unwrap().center();
    let target = test.find(target).unwrap();
    let x = target.left() + target.size.width * fraction;
    test.drag(from, point(x, target.center().y));
}

fn moved(id: &'static str, folder: Option<&'static str>, index: usize) -> [Command; 1] {
    [Command::MoveBookmark {
        id: id.into(),
        folder: folder.map(Into::into),
        index,
    }]
}

#[gpui::test]
fn a_drag_moves_a_bookmark_beside_an_item_or_into_a_folder(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    drag_across(&mut test, "bookmark-0", "bookmark-1", 0.5);
    assert_eq!(test.bookmark_commands(), moved("a", Some("f"), usize::MAX));
    drag_across(&mut test, "bookmark-0", "bookmark-1", 0.9);
    assert_eq!(test.bookmark_commands(), moved("a", None, 2));
    drag_across(&mut test, "bookmark-1", "bookmark-0", 0.1);
    assert_eq!(test.bookmark_commands(), moved("f", None, 0));
    // The empty rest of the bar is its end.
    drag_across(&mut test, "bookmark-0", "bookmarks-bar", 0.9);
    assert_eq!(test.bookmark_commands(), moved("a", None, 2));
}

#[gpui::test]
fn a_drag_that_changes_nothing_moves_nothing(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    drag_across(&mut test, "bookmark-0", "bookmark-1", 0.1);
    drag_across(&mut test, "bookmark-1", "bookmark-0", 0.9);
    drag_across(&mut test, "bookmark-1", "bookmark-1", 0.6);
    drag_across(&mut test, "bookmark-1", "bookmarks-bar", 0.9);
    drag_across(&mut test, "bookmark-0", "page-area", 0.5);
    assert_eq!(test.bookmark_commands(), []);
}

#[gpui::test]
fn a_drag_takes_a_bookmark_out_of_its_folder(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.click("bookmark-1");
    let row = test.find("bookmark-row-b").unwrap().center();
    let first = test.find("bookmark-0").unwrap();
    let start = point(first.left() + px(1.), first.center().y);
    test.start_drag(row, start);
    assert!(test.shows("page-popup"), "the menu stays during the drag");
    assert!(test.shows("bookmark-drop-line-0"));
    test.end_drag(start);
    assert!(!test.shows("page-popup"), "the menu closes after the move");
    let commands = test.commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::Load { .. })),
        "a drag is no click: {commands:?}"
    );
    assert!(commands.contains(&moved("b", None, 0)[0]));

    // The drag can start at either edge of the menu's row.
    for from_right in [false, true] {
        test.click("bookmark-1");
        let menu = test.find("page-popup").unwrap();
        let y = test.find("bookmark-row-b").unwrap().center().y;
        // The menu has a border of 1 and a padding of 4.
        let x = if from_right {
            menu.right() - px(6.)
        } else {
            menu.left() + px(6.)
        };
        test.drag(point(x, y), start);
        assert_eq!(test.bookmark_commands(), moved("b", None, 0));
    }

    test.click("bookmark-1");
    drag_across(&mut test, "bookmark-row-b", "bookmark-1", 0.5);
    assert_eq!(test.bookmark_commands(), [], "the folder has it already");
    assert!(test.shows("page-popup"), "nothing moved, so the menu stays");

    let row = test.find("bookmark-row-b").unwrap().center();
    test.drag(row, row + point(px(20.), px(0.)));
    assert!(test.shows("page-popup"));
    let commands = test.commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::Load { .. })),
        "a drop on the row itself is no click: {commands:?}"
    );
}

/// The folder `f` with the page `b`, the folder `g` with the pages `c` and `d`, and the page `e`, in the order of `items`.
fn send_nested_bookmarks(test: &mut BrowserTest, items: &[&'static str], in_g: &[&'static str]) {
    let bookmark = |id: &'static str| BookmarkNode::Bookmark {
        id: id.into(),
        url: format!("https://{id}.example/").into(),
        title: id.to_uppercase().into(),
        icon_hash: None,
    };
    let folder = |id: &'static str, children| BookmarkNode::Folder {
        id: id.into(),
        title: id.to_uppercase().into(),
        children,
    };
    let children = items
        .iter()
        .map(|id| match *id {
            "g" => folder("g", in_g.iter().map(|id| bookmark(id)).collect()),
            id => bookmark(id),
        })
        .collect();
    test.send(EngineEvent::BookmarksChanged(vec![folder("f", children)]));
}

/// Drags the row to the place that is `fraction` of the height of the row `target` from its top.
fn drag_row(test: &mut BrowserTest, row: &str, target: &str, fraction: f32) {
    let from = test.find(row).unwrap().center();
    let target = test.find(target).unwrap();
    let y = target.top() + target.size.height * fraction;
    test.drag(from, point(target.center().x, y));
}

#[gpui::test]
fn a_drag_changes_the_order_in_a_folder_s_menu(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    send_nested_bookmarks(&mut test, &["b", "g", "e"], &["c", "d"]);
    test.click("bookmark-0");
    test.commands();

    let from = test.find("bookmark-row-b").unwrap().center();
    let last = test.find("bookmark-row-e").unwrap();
    let end = point(last.center().x, last.bottom() - px(2.));
    test.start_drag(from, end);
    assert!(test.shows("bookmark-row-drop-line-3"));
    test.end_drag(end);
    assert!(!test.shows("bookmark-row-drop-line-3"));
    assert_eq!(test.commands(), moved("b", Some("f"), 3));

    // The open menu shows the order that the engine sends.
    send_nested_bookmarks(&mut test, &["g", "e", "b"], &["c", "d"]);
    let top = |test: &mut BrowserTest, row: &str| test.find(row).unwrap().top();
    assert!(top(&mut test, "bookmark-row-e") < top(&mut test, "bookmark-row-b"));
    drag_row(&mut test, "bookmark-row-b", "bookmark-row-e", 0.1);
    assert_eq!(test.bookmark_commands(), moved("b", Some("f"), 1));

    // Beside a folder, into it, and the folder itself.
    drag_row(&mut test, "bookmark-row-b", "bookmark-row-g", 0.1);
    assert_eq!(test.bookmark_commands(), moved("b", Some("f"), 0));
    drag_row(&mut test, "bookmark-row-b", "bookmark-row-g", 0.5);
    assert_eq!(test.bookmark_commands(), moved("b", Some("g"), usize::MAX));
    drag_row(&mut test, "bookmark-row-g", "bookmark-row-b", 0.9);
    assert_eq!(test.bookmark_commands(), moved("g", Some("f"), 3));

    // These change nothing.
    drag_row(&mut test, "bookmark-row-e", "bookmark-row-b", 0.1);
    drag_row(&mut test, "bookmark-row-g", "bookmark-row-g", 0.6);
    assert_eq!(test.bookmark_commands(), []);
    assert!(test.shows("page-popup"));

    test.send(EngineEvent::BookmarksChanged(Vec::new()));
    assert!(!test.shows("page-popup"), "the folder is gone");
}

#[gpui::test]
fn a_drag_changes_the_order_in_an_open_submenu(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    send_nested_bookmarks(&mut test, &["b", "g", "e"], &["c", "d"]);
    test.click("bookmark-0");
    test.keys("down down right");
    drag_row(&mut test, "bookmark-row-c", "bookmark-row-d", 0.9);
    assert_eq!(test.bookmark_commands(), moved("c", Some("g"), 2));
    send_nested_bookmarks(&mut test, &["b", "g", "e"], &["d", "c"]);
    let first = test.find("bookmark-row-d").expect("the submenu stays open");
    assert!(first.top() < test.find("bookmark-row-c").unwrap().top());

    // A folder cannot go into itself.
    drag_row(&mut test, "bookmark-row-g", "bookmark-row-c", 0.9);
    assert_eq!(test.bookmark_commands(), []);
    // Out of the submenu, into the menu that it opened from.
    drag_row(&mut test, "bookmark-row-c", "bookmark-row-b", 0.1);
    assert_eq!(test.bookmark_commands(), moved("c", Some("f"), 0));
}

#[gpui::test]
fn a_folder_s_menu_over_the_bar_closes_when_the_drag_leaves_it(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let bookmarks = (0..15).map(|index| BookmarkNode::Bookmark {
        id: BookmarkId(format!("b{index}").into()),
        url: format!("https://b{index}.example/").into(),
        title: format!("B{index}").into(),
        icon_hash: None,
    });
    test.send(EngineEvent::BookmarksChanged(vec![BookmarkNode::Folder {
        id: "f".into(),
        title: "Birds".into(),
        children: bookmarks.collect(),
    }]));
    test.cx.simulate_resize(gpui::size(px(1000.), px(400.)));
    test.click("bookmark-0");
    let bar = test.find("bookmarks-bar").unwrap();
    let menu = test.find("page-popup").unwrap();
    assert!(menu.intersects(&bar), "{menu:?} over {bar:?}");
    let row = test.find("bookmark-row-b9").unwrap().center();
    let beside = point(menu.right() + px(20.), row.y);
    let end = point(menu.center().x, bar.center().y);
    test.start_drag(row, row + point(px(0.), px(-40.)));
    assert!(test.shows("page-popup"), "the order can change");
    test.continue_drag(row, beside);
    assert!(!test.shows("page-popup"));
    test.continue_drag(beside, end);
    test.end_drag(end);
    assert_eq!(test.bookmark_commands(), moved("b9", None, 1));
}

#[gpui::test]
fn a_hovered_bar_stays_for_a_drag_out_of_a_folder(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.set_show_bookmarks_bar(ShowBookmarksBar::OnHover);
    test.wait(Duration::from_millis(400));
    test.hover("page-area");
    // A button keeps the hover from the toolbar, so the pointer goes beside it.
    let button = test.find("app-menu-button").unwrap();
    let toolbar = point(button.right() + px(4.), button.center().y);
    test.cx
        .simulate_mouse_move(toolbar, None, Modifiers::none());
    test.wait(Duration::from_millis(400));
    test.click("bookmark-1");
    let row = test.find("bookmark-row-b").unwrap().center();
    let page = test.find("page-area").unwrap().center();
    test.start_drag(row, page);
    assert!(test.shows("bookmarks-bar"));
    let end = test.find("bookmarks-bar").unwrap();
    let end = point(end.right() - px(20.), end.center().y);
    test.continue_drag(page, end);
    test.end_drag(end);
    assert_eq!(test.bookmark_commands(), moved("b", None, 2));

    test.hover("page-area");
    assert!(!test.shows("bookmarks-bar"));
}

#[gpui::test]
fn escape_cancels_the_drag_of_a_bookmark(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let bar = test.find("bookmarks-bar").unwrap();
    let end = point(bar.right() - px(20.), bar.center().y);
    let escape_reached_the_page = |commands: &[Command]| {
        commands
            .iter()
            .any(|command| matches!(command, Command::KeyEvent { key, .. } if key == "escape"))
    };
    for source in ["bookmark-0", "bookmark-row-b"] {
        if source == "bookmark-row-b" {
            test.click("bookmark-1");
        }
        let from = test.find(source).unwrap().center();
        test.start_drag(from, end);
        assert!(test.shows("bookmark-drop-line-2"), "{source}");
        test.commands();
        test.keys("escape");
        assert!(!test.shows("bookmark-drop-line-2"), "{source}");
        test.continue_drag(end, from);
        test.continue_drag(from, end);
        assert!(!test.shows("bookmark-drop-line-2"), "{source}");
        test.end_drag(end);
        let commands = test.commands();
        assert!(!escape_reached_the_page(&commands), "{source}");
        assert!(
            !commands
                .iter()
                .any(|command| matches!(command, Command::MoveBookmark { .. })),
            "{source}"
        );
    }

    // The first key only cancelled the drag. The next one closes the folder's menu, and then the page gets the key.
    assert!(test.shows("page-popup"));
    test.keys("escape");
    assert!(!test.shows("page-popup"));
    assert!(!escape_reached_the_page(&test.commands()));
    test.keys("escape");
    assert!(escape_reached_the_page(&test.commands()));
}

#[gpui::test]
fn a_line_shows_where_the_dragged_bookmark_goes(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let from = test.find("bookmark-0").unwrap().center();
    let folder = test.find("bookmark-1").unwrap();
    let after_folder = point(folder.right() + px(1.), folder.center().y);
    let page = test.find("page-area").unwrap().center();

    test.start_drag(from, after_folder);
    let line = test.find("bookmark-drop-line-2").expect("the line shows");
    assert!(line.left() >= folder.right());
    test.continue_drag(after_folder, page);
    assert!(!test.shows("bookmark-drop-line-2"));
    test.continue_drag(page, after_folder);
    test.end_drag(after_folder);
    assert!(!test.shows("bookmark-drop-line-2"));
    assert_eq!(test.bookmark_commands(), moved("a", None, 2));
}

#[gpui::test]
fn the_menu_of_a_bookmark_moves_and_deletes_it(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.right_click("bookmark-0");
    test.choose_menu_item("Move To > Birds");
    test.right_click("bookmark-0");
    test.choose_menu_item("Delete");
    assert_eq!(
        test.bookmark_commands(),
        [
            Command::MoveBookmark {
                id: "a".into(),
                folder: Some("f".into()),
                index: usize::MAX,
            },
            Command::RemoveBookmark("a".into()),
        ]
    );

    test.right_click("bookmark-1");
    let labels = test.menu_labels();
    assert!(
        !labels
            .iter()
            .any(|label| label.starts_with("Move To > ") && label != "Move To > Bookmarks Bar"),
        "a folder can't go into itself: {labels:?}"
    );
}

#[gpui::test]
fn the_pointer_opens_another_folder_while_one_is_open(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let bookmark = |id: &'static str| BookmarkNode::Bookmark {
        id: id.into(),
        url: format!("https://{id}.example/").into(),
        title: id.to_uppercase().into(),
        icon_hash: None,
    };
    let folder = |id: &'static str, child| BookmarkNode::Folder {
        id: id.into(),
        title: id.to_uppercase().into(),
        children: vec![bookmark(child)],
    };
    test.send(EngineEvent::BookmarksChanged(vec![
        folder("f", "b"),
        folder("g", "c"),
        bookmark("a"),
    ]));
    test.hover("bookmark-1");
    assert!(!test.shows("page-popup"), "no folder is open yet");

    test.click("bookmark-0");
    assert!(test.shows("bookmark-row-b"));
    test.hover("bookmark-1");
    assert!(test.shows("bookmark-row-c"));
    assert!(!test.shows("bookmark-row-b"));
    let left = test.find("bookmark-1").unwrap().left();
    let menu_left = test.find("page-popup").unwrap().left();
    assert!((menu_left - left).abs() < px(1.), "{menu_left} at {left}");
    test.hover("bookmark-2");
    assert!(test.shows("bookmark-row-c"), "a page has no menu to open");

    // A drag over the other folder goes into it.
    let row = test.find("bookmark-row-c").unwrap().center();
    let other = test.find("bookmark-0").unwrap().center();
    test.start_drag(row, other);
    assert!(test.shows("bookmark-row-c"));
    test.end_drag(other);
    assert_eq!(test.bookmark_commands(), moved("c", Some("f"), usize::MAX));

    // The new menu has the keyboard, and gives it back to the page.
    test.click("bookmark-0");
    test.hover("bookmark-1");
    test.keys("escape");
    assert!(!test.shows("page-popup"));
    test.hover("bookmark-0");
    assert!(!test.shows("page-popup"));
    test.commands();
    test.keys("x");
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::KeyEvent { .. }))
    );

    // The menu of a bookmark is no folder's menu.
    test.right_click("bookmark-2");
    let labels = test.menu_labels();
    test.hover("bookmark-0");
    assert_eq!(test.menu_labels(), labels);
}

#[gpui::test]
fn typing_finds_a_bookmark_in_a_folder_s_menu(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.click("bookmark-1");
    test.commands();
    test.type_text("b");
    test.keys("enter");
    assert!(test.commands().iter().any(
        |command| matches!(command, Command::Load { text, .. } if text == "https://b.example/")
    ));
}

#[gpui::test]
fn a_bookmark_in_a_folder_s_menu_opens_in_a_new_tab(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let secondary = test.secondary_key();
    for (button, modifiers) in [
        (MouseButton::Left, secondary),
        (MouseButton::Middle, Modifiers::none()),
    ] {
        test.click("bookmark-1");
        test.commands();
        test.click_with("bookmark-row-b", button, modifiers);
        assert_eq!(test.opened_tabs(), ["https://b.example/"], "{button:?}");
        assert!(!test.shows("page-popup"), "{button:?}");
    }
}

#[gpui::test]
fn a_bookmark_in_a_folder_s_menu_has_its_own_menu(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let tab = test.active_tab();
    test.click("bookmark-1");
    test.right_click("bookmark-row-b");
    assert!(test.shows("page-popup"));
    assert!(test.shows("bookmark-row-b"), "the folder's menu stays");
    let commands = test.commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::Load { .. })),
        "a right click opens no bookmark: {commands:?}"
    );
    test.choose_menu_item("Delete");
    assert_eq!(
        test.bookmark_commands(),
        [Command::RemoveBookmark("b".into())]
    );

    test.click("bookmark-1");
    test.right_click("bookmark-row-b");
    test.choose_menu_item("Add Bookmark…");
    test.type_text("Example");
    test.click("bookmark-save");
    assert_eq!(
        test.bookmark_commands(),
        [Command::AddBookmark {
            tab: Some(tab),
            folder: Some("f".into()),
            url: "https://a.example/".into(),
            title: "Example".into(),
            index: usize::MAX,
        }],
        "the new bookmark goes beside the one with the menu"
    );
}

#[gpui::test]
fn the_folder_s_menu_is_open_again_after_the_bookmark_s_menu(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.click("bookmark-1");
    let folder_menu = test.menu_labels();
    let outside = test.find("page-area").unwrap();
    let outside = point(outside.right() - px(20.), outside.bottom() - px(20.));
    for by_key in [true, false] {
        test.right_click("bookmark-row-b");
        assert!(test.shows("page-popup-under"));
        assert_ne!(test.menu_labels(), folder_menu);
        if by_key {
            test.keys("escape");
        } else {
            test.cx.simulate_click(outside, Modifiers::none());
            test.wait(Duration::ZERO);
        }
        assert!(!test.shows("page-popup-under"), "by key: {by_key}");
        assert!(test.shows("bookmark-row-b"), "by key: {by_key}");
        assert_eq!(test.menu_labels(), folder_menu, "by key: {by_key}");
    }

    // A click on the folder's menu also only closes the bookmark's menu.
    test.right_click("bookmark-row-b");
    test.commands();
    test.click_across("bookmark-row-b", 0.1);
    assert!(!test.shows("page-popup-under"));
    assert!(test.shows("bookmark-row-b"));
    let commands = test.commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::Load { .. })),
        "{commands:?}"
    );

    // The folder's menu has the keyboard again. The pointer leaves its row, so no row is selected.
    test.hover("page-area");
    test.commands();
    test.keys("down enter");
    assert!(!test.shows("page-popup"));
    assert!(test.commands().iter().any(
        |command| matches!(command, Command::Load { text, .. } if text == "https://b.example/")
    ));
}

#[gpui::test]
fn the_bookmark_s_menu_is_above_the_open_submenus_of_the_folder(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let bookmark = |id: &'static str| BookmarkNode::Bookmark {
        id: id.into(),
        url: format!("https://{id}.example/").into(),
        title: id.to_uppercase().into(),
        icon_hash: None,
    };
    let folder = |id: &'static str, children| BookmarkNode::Folder {
        id: id.into(),
        title: id.to_uppercase().into(),
        children,
    };
    let nested = folder("h", vec![bookmark("c"), bookmark("d"), bookmark("e")]);
    test.send(EngineEvent::BookmarksChanged(vec![folder(
        "f",
        vec![nested],
    )]));
    let open_menu_of_c = |test: &mut BrowserTest| {
        test.click("bookmark-0");
        test.keys("down right");
        test.right_click("bookmark-row-c");
        test.commands();
        test.find("page-popup").unwrap()
    };

    // The first item, "Open", covers the row of `d`.
    let menu = open_menu_of_c(&mut test);
    let open = point(menu.left() + px(20.), menu.top() + px(18.));
    assert!(test.find("bookmark-row-d").unwrap().contains(&open));
    test.cx.simulate_mouse_move(open, None, Modifiers::none());
    test.cx.simulate_click(open, Modifiers::none());
    test.wait(Duration::ZERO);
    assert!(test.commands().iter().any(
        |command| matches!(command, Command::Load { text, .. } if text == "https://c.example/")
    ));

    // "Move To" is the sixth item, after a separator. The first item of its submenu is "Bookmarks Bar".
    let menu = open_menu_of_c(&mut test);
    test.keys("down down down down down down right");
    let bar = point(menu.right() + px(20.), menu.top() + px(163.));
    test.cx.simulate_mouse_move(bar, None, Modifiers::none());
    test.cx.simulate_click(bar, Modifiers::none());
    test.wait(Duration::ZERO);
    assert_eq!(test.bookmark_commands(), moved("c", None, usize::MAX));
}

#[gpui::test]
fn a_choice_in_the_bookmark_s_menu_closes_the_folder_s_menu(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.click("bookmark-1");
    test.right_click("bookmark-row-b");
    test.commands();
    test.keys("down enter");
    assert!(!test.shows("page-popup"));
    assert!(!test.shows("bookmark-row-b"));
    assert!(test.commands().iter().any(
        |command| matches!(command, Command::Load { text, .. } if text == "https://b.example/")
    ));
    test.keys("a");
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::KeyEvent { .. })),
        "the page has the keyboard"
    );
}

#[gpui::test]
fn a_folder_in_a_folder_s_menu_has_its_own_menu(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    // The first right click hits the row's middle, the second its padding.
    for at_edge in [false, true] {
        test.click("bookmark-1");
        let menu = test.find("page-popup").unwrap();
        let bookmark = test.find("bookmark-row-b").unwrap();
        // The rows are 2 apart.
        let y = bookmark.center().y + bookmark.size.height + px(2.);
        let x = if at_edge {
            menu.left() + px(6.)
        } else {
            menu.center().x
        };
        test.right_click_at(point(x, y));
        assert!(test.shows("bookmark-row-b"), "the folder's menu stays");
        test.choose_menu_item("Delete");
        assert_eq!(
            test.bookmark_commands(),
            [Command::RemoveBookmark("g".into())]
        );
    }
}

#[gpui::test]
fn a_click_opens_the_bookmark_in_the_tab_or_in_a_new_one(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let tab = test.active_tab();
    test.change_url(tab, "https://elsewhere.example");

    test.click("bookmark-0");
    assert!(test.commands().iter().any(
        |command| matches!(command, Command::Load { tab: loaded, text, .. }
            if *loaded == tab && text == "https://a.example/")
    ));

    test.right_click("bookmark-0");
    test.choose_menu_item("Open in New Tab");
    assert_eq!(test.tabs().len(), 2);
}

#[gpui::test]
fn a_bookmark_shows_its_icon_once_the_engine_sent_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::BookmarkIcon {
        hash: "icon of a".into(),
        icon: Arc::new(Image::from_bytes(ImageFormat::PNG, Vec::new())),
    });
    test.send_bookmarks();
    assert!(test.shows("bookmark-icon-0"));

    test.send(EngineEvent::BookmarksChanged(vec![
        BookmarkNode::Bookmark {
            id: "c".into(),
            url: "https://c.example/".into(),
            title: "C".into(),
            icon_hash: Some("not sent".into()),
        },
    ]));
    assert!(test.shows("bookmark-0"));
    assert!(!test.shows("bookmark-icon-0"));
}

#[gpui::test]
fn a_folder_s_menu_shows_the_icons_of_its_bookmarks(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.click("bookmark-1");
    assert!(test.shows("bookmark-row-b"));
    assert!(!test.shows("bookmark-row-icon-b"));
    test.keys("escape");

    test.send(EngineEvent::BookmarkIcon {
        hash: "icon of b".into(),
        icon: Arc::new(Image::from_bytes(ImageFormat::PNG, Vec::new())),
    });
    test.click("bookmark-1");
    let row = test.find("bookmark-row-b").unwrap();
    let icon = test.find("bookmark-row-icon-b").expect("the icon shows");
    assert!(row.contains(&icon.origin));
    assert_eq!(icon.center().y, row.center().y);
}

#[gpui::test]
fn a_long_title_stays_inside_the_folder_s_menu(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::BookmarksChanged(vec![BookmarkNode::Folder {
        id: "f".into(),
        title: "Birds".into(),
        children: vec![BookmarkNode::Bookmark {
            id: "b".into(),
            url: "https://b.example/".into(),
            title: "A very long title ".repeat(20).into(),
            icon_hash: None,
        }],
    }]));
    test.click("bookmark-0");
    let menu = test.find("page-popup").unwrap();
    let row = test.find("bookmark-row-b").unwrap();
    assert!(row.right() <= menu.right(), "{row:?} in {menu:?}");
}

#[gpui::test]
fn a_click_on_a_bookmark_in_a_folder_opens_it(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    test.click("bookmark-1");
    test.click("bookmark-row-b");
    assert!(test.commands().iter().any(
        |command| matches!(command, Command::Load { text, .. } if text == "https://b.example/")
    ));
    assert!(!test.shows("page-popup"));
}

#[gpui::test]
fn the_page_becomes_a_bookmark_when_its_address_is_dragged_to_the_bar(cx: &mut TestAppContext) {
    let mut test = with_bookmarks(cx);
    let tab = test.active_tab();
    let added = |folder: Option<&'static str>, index| {
        [Command::AddBookmark {
            tab: Some(tab),
            folder: folder.map(Into::into),
            url: "https://a.example/".into(),
            title: "Page".into(),
            index,
        }]
    };
    drag_across(&mut test, "site-settings-button", "bookmark-0", 0.1);
    assert_eq!(test.bookmark_commands(), added(None, 0));
    drag_across(&mut test, "site-settings-button", "bookmark-1", 0.5);
    assert_eq!(test.bookmark_commands(), added(Some("f"), usize::MAX));
    drag_across(&mut test, "site-settings-button", "page-area", 0.5);
    assert_eq!(test.bookmark_commands(), []);

    let from = test.find("site-settings-button").unwrap().center();
    let to = test.find("bookmark-0").unwrap();
    let to = point(to.left() + px(1.), to.center().y);
    test.start_drag(from, to);
    assert!(test.shows("bookmark-drop-line-0"));
    test.keys("escape");
    assert!(!test.shows("bookmark-drop-line-0"));
    test.end_drag(to);
    assert_eq!(test.bookmark_commands(), []);
}

#[gpui::test]
fn the_star_is_filled_while_the_page_is_bookmarked(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example/"]);
    assert!(test.shows("bookmark-star-outlined"));

    test.send_bookmarks();
    assert!(test.shows("bookmark-star-filled"));
    assert!(!test.shows("bookmark-star-outlined"));

    test.send(EngineEvent::BookmarksChanged(Vec::new()));
    assert!(test.shows("bookmark-star-outlined"));
    assert!(!test.shows("bookmark-star-filled"));
}
