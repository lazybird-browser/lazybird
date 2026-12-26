use gpui::{TestAppContext, px};

use super::BrowserTest;
use crate::engine::{
    BookmarksPageId, BookmarksPageMenu, BookmarksPageMessage, Command, EngineEvent,
};

const PAGE: BookmarksPageId = BookmarksPageId(7);

fn with_bookmarks_page(cx: &mut TestAppContext) -> BrowserTest {
    let mut test = BrowserTest::new(cx, &["about:bookmarks"]);
    let tab = test.active_tab();
    test.frame(tab, 800, 600);
    test.send_bookmarks();
    test
}

impl BrowserTest {
    fn page_asks(&mut self, message: BookmarksPageMessage) {
        self.send(EngineEvent::BookmarksPage(PAGE, message));
    }

    fn page_shows_menu(&mut self, menu: BookmarksPageMenu) {
        self.page_asks(BookmarksPageMessage::ShowMenu {
            position: (20, 30),
            menu,
        });
    }
}

#[gpui::test]
fn the_page_makes_a_folder_in_the_one_it_shows(cx: &mut TestAppContext) {
    let mut test = with_bookmarks_page(cx);
    let added = [Command::AddBookmarkFolder {
        parent: Some("f".into()),
        title: "inner".into(),
    }];
    test.page_asks(BookmarksPageMessage::NewFolder {
        parent: Some("f".into()),
    });
    test.type_text("inner");
    test.keys("enter");
    assert_eq!(test.bookmark_commands(), added);

    test.page_shows_menu(BookmarksPageMenu::Folder(Some("f".into())));
    test.choose_menu_item("New Folder…");
    test.type_text("inner");
    test.keys("enter");
    assert_eq!(test.bookmark_commands(), added);
}

#[gpui::test]
fn the_menu_of_an_item_changes_it(cx: &mut TestAppContext) {
    let mut test = with_bookmarks_page(cx);
    test.page_shows_menu(BookmarksPageMenu::Item("b".into()));
    let labels = test.menu_labels();
    assert!(
        !labels
            .iter()
            .any(|label| label.starts_with("Show Bookmarks Bar")),
        "{labels:?}"
    );
    test.choose_menu_item("Delete");
    assert_eq!(
        test.bookmark_commands(),
        [Command::RemoveBookmark("b".into())]
    );
}

#[gpui::test]
fn the_menu_of_a_selection_asks_the_page_to_move_or_delete_it(cx: &mut TestAppContext) {
    let mut test = with_bookmarks_page(cx);
    let selection = || BookmarksPageMenu::Selection(vec!["a".into(), "f".into()]);
    test.page_shows_menu(selection());
    test.choose_menu_item("Move…");
    assert!(
        test.commands()
            .contains(&Command::MoveSelectionOfBookmarksPage(PAGE))
    );
    test.page_shows_menu(selection());
    test.choose_menu_item("Delete");
    let commands = test.commands();
    assert!(commands.contains(&Command::DeleteSelectionOfBookmarksPage(PAGE)));
    assert!(!commands.contains(&Command::RemoveBookmark("a".into())));

    test.page_shows_menu(selection());
    test.choose_menu_item("Open All in Tabs (2)");
    assert_eq!(test.tabs().len(), 3);
}

#[gpui::test]
fn the_menu_opens_where_the_user_clicked_in_a_zoomed_page(cx: &mut TestAppContext) {
    let mut test = with_bookmarks_page(cx);
    let position = |test: &mut BrowserTest| {
        test.page_shows_menu(BookmarksPageMenu::Item("a".into()));
        let position = test.find("page-popup").expect("the menu shows").origin;
        test.keys("escape");
        position
    };
    let normal = position(&mut test);
    let tab = test.active_tab();
    test.send(EngineEvent::ZoomChanged(tab, 2.));
    let zoomed = position(&mut test);
    assert_eq!(zoomed - normal, gpui::point(px(20.), px(30.)));
}

#[gpui::test]
fn the_file_that_the_page_exports_is_saved_where_the_user_says(cx: &mut TestAppContext) {
    let mut test = with_bookmarks_page(cx);
    test.page_asks(BookmarksPageMessage::Export("<DL></DL>".into()));
    test.choose_save_path(None);
    assert_eq!(test.notice(), None);

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("exported.html");
    test.page_asks(BookmarksPageMessage::Export("<DL></DL>".into()));
    test.choose_save_path(Some(&path));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "<DL></DL>");
    assert_eq!(test.notice().as_deref(), Some("Exported the bookmarks"));
}
