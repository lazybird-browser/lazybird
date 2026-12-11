use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, Download, DownloadAction, DownloadStatus, EngineEvent};

fn download(id: u64, status: DownloadStatus) -> EngineEvent {
    EngineEvent::DownloadChanged(Download {
        id,
        url: format!("https://example.com/file-{id}.zip"),
        path: format!("/tmp/file-{id}.zip").into(),
        status,
        downloaded_size: 100,
        total_size: Some(100),
        bytes_per_second: None,
        error: None,
        can_resume: false,
        can_retry: false,
        is_waiting_to_retry: false,
        created_time: 0,
    })
}

fn created_tabs(commands: Vec<Command>) -> Vec<String> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::CreateTab { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn the_downloads_key_opens_and_closes_the_panel_in_the_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-shift-j");
    assert!(test.shows("downloads-panel"));
    assert!(
        test.shows("downloads-button"),
        "the panel hangs from the downloads button, also with nothing downloaded"
    );

    test.keys("secondary-shift-j");
    assert!(!test.shows("downloads-panel"));

    test.keys("secondary-shift-j");
    test.keys("escape");
    assert!(!test.shows("downloads-panel"));
}

#[gpui::test]
fn the_downloads_button_shows_the_downloads(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download(1, DownloadStatus::Completed));
    test.send(download(2, DownloadStatus::InProgress));
    test.click("downloads-button");
    assert!(test.shows("download-1"));
    assert!(test.shows("download-2"));

    test.click("downloads-button");
    assert!(!test.shows("downloads-panel"));
}

#[gpui::test]
fn the_browser_menu_leaves_the_downloads_to_the_button(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download(1, DownloadStatus::Completed));
    test.click("app-menu-button");
    let labels = test.menu_labels();
    assert!(!labels.contains(&"Downloads".to_owned()), "{labels:?}");
}

#[gpui::test]
fn clear_finished_removes_the_downloads_that_ended(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download(1, DownloadStatus::Completed));
    test.send(download(2, DownloadStatus::InProgress));
    test.keys("secondary-shift-j");
    test.commands();

    test.click("clear-downloads");
    assert_eq!(
        test.commands(),
        [Command::DownloadAction {
            id: 1,
            action: DownloadAction::Remove
        }]
    );
}

#[gpui::test]
fn show_all_downloads_opens_ladybirds_downloads_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-shift-j");
    test.click("show-all-downloads");
    assert_eq!(created_tabs(test.commands()), ["about:downloads"]);
    assert!(!test.shows("downloads-panel"));
}
