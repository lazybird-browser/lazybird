use std::path::PathBuf;

use gpui::{TestAppContext, point, px};

use super::{BrowserTest, FileDragEnd};
use crate::engine::{Command, FileDragStep, TabId};

/// The steps of the file drags that the page got, with their tabs and positions.
fn file_drags(test: &BrowserTest) -> Vec<(TabId, FileDragStep, (f32, f32))> {
    test.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::FileDrag {
                tab,
                step,
                position,
                ..
            } => Some((tab, step, position)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn files_dropped_on_the_page_go_to_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example"]);
    let tab = test.active_tab();
    let page = test.find("page-area").expect("the page shows");
    let scale_factor = test.scale_factor();
    let enter = page.origin + point(px(30.), px(40.));
    let drop = page.origin + point(px(50.), px(60.));
    test.commands();

    test.drag_files(
        &["/tmp/a.txt", "/tmp/b.png"],
        &[enter, drop],
        FileDragEnd::Drop,
    );

    assert_eq!(
        file_drags(&test),
        vec![
            (
                tab,
                FileDragStep::Enter(vec![
                    PathBuf::from("/tmp/a.txt"),
                    PathBuf::from("/tmp/b.png")
                ]),
                (30. * scale_factor, 40. * scale_factor),
            ),
            (
                tab,
                FileDragStep::Move,
                (50. * scale_factor, 60. * scale_factor)
            ),
            (
                tab,
                FileDragStep::Drop,
                (50. * scale_factor, 60. * scale_factor)
            ),
        ]
    );
}

#[gpui::test]
fn files_dragged_off_the_page_leave_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example"]);
    let tab = test.active_tab();
    let page = test.find("page-area").expect("the page shows");
    let over_page = page.center();
    let above_page = point(page.center().x, page.origin.y - px(5.));
    test.commands();

    test.drag_files(&["/tmp/a.txt"], &[over_page, above_page], FileDragEnd::Drop);

    let steps: Vec<_> = file_drags(&test)
        .into_iter()
        .map(|(dragged_over, step, _)| (dragged_over, step))
        .collect();
    assert_eq!(
        steps,
        vec![
            (tab, FileDragStep::Enter(vec![PathBuf::from("/tmp/a.txt")])),
            (tab, FileDragStep::Leave),
        ]
    );
}

#[gpui::test]
fn files_dragged_out_of_the_window_leave_the_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example"]);
    let tab = test.active_tab();
    let over_page = test.find("page-area").expect("the page shows").center();
    test.commands();

    test.drag_files(&["/tmp/a.txt"], &[over_page], FileDragEnd::Exit);

    let steps: Vec<_> = file_drags(&test)
        .into_iter()
        .map(|(dragged_over, step, _)| (dragged_over, step))
        .collect();
    assert_eq!(
        steps,
        vec![
            (tab, FileDragStep::Enter(vec![PathBuf::from("/tmp/a.txt")])),
            (tab, FileDragStep::Leave),
        ]
    );
}

#[gpui::test]
fn files_dragged_across_a_split_move_between_its_panes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.keys("secondary-\\");
    let split = test.find("split").expect("the split shows");
    let left = point(split.origin.x + split.size.width * 0.25, split.center().y);
    let right = point(split.origin.x + split.size.width * 0.75, split.center().y);
    test.commands();

    test.drag_files(&["/tmp/a.txt"], &[left, right, left], FileDragEnd::Drop);

    let steps: Vec<_> = file_drags(&test)
        .into_iter()
        .map(|(dragged_over, step, _)| (dragged_over, step))
        .collect();
    let files = vec![PathBuf::from("/tmp/a.txt")];
    assert_eq!(
        steps,
        vec![
            (second, FileDragStep::Enter(files.clone())),
            (second, FileDragStep::Leave),
            (first, FileDragStep::Enter(files.clone())),
            (first, FileDragStep::Leave),
            (second, FileDragStep::Enter(files)),
            (second, FileDragStep::Drop),
        ]
    );
}

#[gpui::test]
fn files_dropped_on_the_new_tab_page_open_in_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["", "https://a.example"]);
    let [new_tab, other] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.update(|browser, window, cx| browser.activate_tab(new_tab, window, cx));
    let page = test.find("page-area").expect("the new tab page shows");
    test.commands();

    test.drag_files(
        &["/tmp/a.txt", "/tmp/b.png", "/tmp/c.pdf"],
        &[page.center()],
        FileDragEnd::Drop,
    );

    let commands = test.commands();
    let loads: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            Command::Load { tab, text, .. } => Some((*tab, text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(loads, vec![(new_tab, "/tmp/a.txt")]);
    let opened: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            Command::CreateTab {
                tab, text, active, ..
            } => Some((*tab, text.as_str(), *active)),
            _ => None,
        })
        .collect();
    let [(b, "/tmp/b.png", false), (c, "/tmp/c.pdf", false)] = opened[..] else {
        panic!("the other files open in tabs behind the new tab: {opened:?}");
    };
    assert_eq!(test.active_tab(), new_tab);
    assert_eq!(
        test.tabs(),
        vec![new_tab, b, c, other],
        "the files open in order, right after the new tab"
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::FileDrag { .. })),
        "the engine has no page to drag the files over"
    );
}

/// Drops two files at the center of the element, and checks that they open in new tabs after the open ones.
fn assert_dropped_files_open_in_new_tabs(test: &mut BrowserTest, dropped_on: &str) {
    let before = test.tabs();
    let position = test
        .find(dropped_on)
        .unwrap_or_else(|| panic!("{dropped_on} shows"))
        .center();
    test.commands();

    test.drag_files(
        &["/tmp/a.txt", "/tmp/b.png"],
        &[position],
        FileDragEnd::Drop,
    );

    let commands = test.commands();
    let opened: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            Command::CreateTab {
                tab, text, active, ..
            } => Some((*tab, text.as_str(), *active)),
            _ => None,
        })
        .collect();
    let [(a, "/tmp/a.txt", true), (b, "/tmp/b.png", false)] = opened[..] else {
        panic!("dropped on {dropped_on}, both files open in new tabs: {opened:?}");
    };
    assert_eq!(test.tabs(), [before, vec![a, b]].concat());
    assert_eq!(test.active_tab(), a, "the first file shows");
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::Load { .. } | Command::FileDrag { .. })),
        "no open page changes or gets the files"
    );
}

#[gpui::test]
fn files_dropped_on_the_sidebar_open_in_new_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let first = test.tabs()[0];
    assert_dropped_files_open_in_new_tabs(&mut test, &format!("tab-{first}"));
    assert_dropped_files_open_in_new_tabs(&mut test, "sidebar-end");
}

#[gpui::test]
fn files_dropped_on_the_tab_strip_open_in_new_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    test.change_tab_settings(|settings| settings.vertical_tabs = false);
    let first = test.tabs()[0];
    assert_dropped_files_open_in_new_tabs(&mut test, &format!("strip-tab-{first}"));
    assert_dropped_files_open_in_new_tabs(&mut test, "strip-new-tab");
}
