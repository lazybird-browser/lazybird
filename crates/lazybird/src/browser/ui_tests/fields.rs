//! The text in the fields of the browser stays while the user looks at another application. GPUI tells a field that it
//! lost the keyboard also when its window becomes inactive.

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, Dialog, DialogKind, DialogSpeaker, EngineEvent};

impl BrowserTest {
    fn type_across_applications(&mut self, before: &str, after: &str) {
        self.type_text(before);
        self.deactivate_window();
        self.activate_window();
        self.type_text(after);
    }
}

#[gpui::test]
fn the_name_of_a_tab_group_stays(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    test.activate_window();
    let [a, b] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    let group = test.group_tabs(b, a);
    test.right_click(&format!("group-{}", group.0));
    test.type_across_applications("Bird", "s");
    assert!(test.shows("group-editor"));
    let name = test.read(|browser, _| browser.groups[0].name.to_string());
    assert_eq!(name, "Birds");
}

#[gpui::test]
fn the_text_of_the_find_bar_stays(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.activate_window();
    test.keys("secondary-f");
    test.type_across_applications("Bird", "s");
    let text = test.read(|browser, cx| {
        let bar = browser.find_bar.as_ref().expect("the find bar is open");
        bar.text(cx).to_string()
    });
    assert_eq!(text, "Birds");
}

#[gpui::test]
fn the_answer_to_a_page_stays(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.activate_window();
    let tab = test.active_tab();
    test.send(EngineEvent::Dialog(
        tab,
        Dialog {
            kind: DialogKind::Prompt,
            speaker: DialogSpeaker::Page,
            message: "Which bird?".into(),
            default_text: "none".into(),
        },
    ));
    test.type_across_applications("Rob", "in");
    test.keys("enter");
    assert!(test.commands().contains(&Command::DialogClosed {
        tab,
        accepted: true,
        text: Some("Robin".into())
    }));
}

#[gpui::test]
fn the_name_of_a_bookmark_folder_stays(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.activate_window();
    test.right_click("bookmarks-bar");
    test.choose_menu_item("New Folder…");
    test.type_across_applications("Bird", "s");
    test.keys("enter");
    assert!(test.commands().contains(&Command::AddBookmarkFolder {
        parent: None,
        title: "Birds".into(),
    }));
}
