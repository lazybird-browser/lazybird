use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, Download, DownloadAction, DownloadStatus, EngineEvent, TabSettings};

fn download(id: u64, status: DownloadStatus) -> EngineEvent {
    EngineEvent::DownloadChanged(Download {
        id,
        url: format!("https://example.com/file-{id}.zip"),
        path: format!("/tmp/file-{id}.zip").into(),
        status,
        status_text: "100 bytes".into(),
        downloaded_size: 100,
        total_size: Some(100),
        bytes_per_second: None,
        can_resume: false,
        can_retry: false,
        created_time: 0,
    })
}

/// A download that the user starts now, in this run of the browser.
fn new_download(id: u64, status: DownloadStatus) -> EngineEvent {
    let EngineEvent::DownloadChanged(mut download) = download(id, status) else {
        unreachable!()
    };
    download.created_time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    EngineEvent::DownloadChanged(download)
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
fn the_panel_hangs_from_the_button_in_its_first_frame(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-shift-j");
    let button = test.find_as_drawn("downloads-button").unwrap();
    let panel = test.find_as_drawn("downloads-panel").unwrap();
    assert_eq!(panel.right(), button.right());
    assert!(panel.top() > button.bottom());
}

#[gpui::test]
fn the_panel_stands_above_the_button_in_the_sidebar_in_its_first_frame(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::TabSettings(TabSettings {
        vertical_tabs: true,
        vertical_tabs_expanded: true,
        everything_in_sidebar: true,
        ..TabSettings::default()
    }));
    test.keys("secondary-shift-j");
    let button = test.find_as_drawn("downloads-button").unwrap();
    let panel = test.find_as_drawn("downloads-panel").unwrap();
    assert_eq!(panel.left(), button.left());
    assert!(panel.bottom() < button.top());
}

#[gpui::test]
fn the_downloads_button_shows_the_downloads(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download(1, DownloadStatus::Completed));
    test.send(download(2, DownloadStatus::InProgress));
    test.click("downloads-button");
    assert!(test.shows("download-1"));
    assert!(test.shows("download-2"));
    assert!(test.shows("download-2-status: 100 bytes"));

    test.click("downloads-button");
    assert!(!test.shows("downloads-panel"));
}

fn running_download(id: u64, downloaded_size: u64, total_size: Option<u64>) -> EngineEvent {
    let EngineEvent::DownloadChanged(mut download) = new_download(id, DownloadStatus::InProgress)
    else {
        unreachable!()
    };
    download.downloaded_size = downloaded_size;
    download.total_size = total_size;
    EngineEvent::DownloadChanged(download)
}

#[gpui::test]
fn a_download_of_unknown_size_leaves_the_progress_of_the_others(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(running_download(1, 70, None));
    assert!(test.shows("downloads-button"));
    assert!(!test.shows("downloads-progress"));

    test.send(running_download(2, 50, Some(100)));
    let bar = test.find("downloads-progress").unwrap();
    let done = test.find("downloads-progress-done").unwrap();
    assert_eq!(done.size.width, bar.size.width / 2.);
}

#[gpui::test]
fn a_running_download_shows_its_speed(cx: &mut TestAppContext) {
    let at_speed = |status, bytes_per_second| {
        let EngineEvent::DownloadChanged(mut download) = new_download(1, status) else {
            unreachable!()
        };
        download.bytes_per_second = bytes_per_second;
        EngineEvent::DownloadChanged(download)
    };
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(at_speed(DownloadStatus::InProgress, Some(3_240_000)));
    assert!(test.shows("download-1-status: 100 bytes"));
    assert!(test.shows("download-1-speed: 3.2 MB/s"));

    test.send(at_speed(DownloadStatus::InProgress, Some(45_600)));
    assert!(test.shows("download-1-speed: 45.6 KB/s"));

    test.send(at_speed(DownloadStatus::Paused, Some(45_600)));
    assert!(test.shows("download-1-status: 100 bytes"));
    assert!(!test.shows("download-1-speed: 45.6 KB/s"));
}

#[gpui::test]
fn the_browser_menu_opens_the_downloads_panel(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.click("app-menu-button");
    test.choose_menu_item("Downloads");
    assert!(test.shows("downloads-panel"));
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

/// A completed download whose file is on disk.
fn download_with_file(id: u64, directory: &tempfile::TempDir) -> EngineEvent {
    let EngineEvent::DownloadChanged(mut download) = download(id, DownloadStatus::Completed) else {
        unreachable!()
    };
    download.path = directory.path().join(format!("file-{id}.zip"));
    std::fs::write(&download.path, "").unwrap();
    EngineEvent::DownloadChanged(download)
}

#[gpui::test]
fn clicking_a_finished_download_opens_the_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download_with_file(1, &directory));
    test.send(download(2, DownloadStatus::InProgress));
    test.keys("secondary-shift-j");

    test.click_across("download-2", 0.3);
    assert_eq!(test.opened_file(), None, "an unfinished file does not open");

    test.click_across("download-1", 0.3);
    assert_eq!(
        test.opened_file(),
        Some(directory.path().join("file-1.zip"))
    );
}

#[gpui::test]
fn a_download_whose_file_is_gone_does_not_open(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download_with_file(1, &directory));
    std::fs::remove_file(directory.path().join("file-1.zip")).unwrap();
    test.keys("secondary-shift-j");

    test.click_across("download-1", 0.3);
    assert_eq!(test.opened_file(), None);
    assert!(!test.shows("reveal-1"));
    assert!(test.shows("remove-1"), "it can still leave the list");
    assert!(test.shows("download-1-status: Moved or deleted"));
}

#[gpui::test]
fn a_download_button_does_not_also_open_the_file(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download(1, DownloadStatus::Completed));
    test.keys("secondary-shift-j");
    test.commands();

    test.click("remove-1");
    assert_eq!(
        test.commands(),
        [Command::DownloadAction {
            id: 1,
            action: DownloadAction::Remove
        }]
    );
    assert_eq!(test.opened_file(), None);
}

#[gpui::test]
fn show_all_downloads_opens_ladybirds_downloads_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-shift-j");
    test.click("show-all-downloads");
    assert_eq!(created_tabs(test.commands()), ["about:downloads"]);
    assert!(!test.shows("downloads-panel"));
}

#[gpui::test]
fn a_new_download_opens_the_panel(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download(1, DownloadStatus::InProgress));
    assert!(
        !test.shows("downloads-panel"),
        "a download from an earlier run does not open the panel"
    );

    test.send(new_download(2, DownloadStatus::InProgress));
    assert!(test.shows("downloads-panel"));
    assert!(test.shows("download-2"));

    test.keys("escape");
    test.send(new_download(2, DownloadStatus::InProgress));
    assert!(
        !test.shows("downloads-panel"),
        "news of a download the panel showed does not open it again"
    );
}

#[gpui::test]
fn an_extension_from_the_firefox_add_ons_site_installs_once_downloaded(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let with_url = |event, url: &str| {
        let EngineEvent::DownloadChanged(mut download) = event else {
            unreachable!()
        };
        download.url = url.into();
        EngineEvent::DownloadChanged(download)
    };
    let installs = |test: &mut BrowserTest| {
        test.commands()
            .into_iter()
            .filter(|command| matches!(command, Command::InstallExtension(_)))
            .collect::<Vec<_>>()
    };
    let url = "https://addons.mozilla.org/firefox/downloads/file/1/bird-1.0.xpi";

    test.send(with_url(new_download(1, DownloadStatus::InProgress), url));
    assert_eq!(installs(&mut test), []);
    test.send(with_url(new_download(1, DownloadStatus::Completed), url));
    assert_eq!(
        installs(&mut test),
        [Command::InstallExtension("/tmp/file-1.zip".into())]
    );
    test.send(with_url(new_download(1, DownloadStatus::Completed), url));
    assert_eq!(installs(&mut test), [], "the engine can report it again");

    test.send(with_url(download(2, DownloadStatus::Completed), url));
    assert_eq!(installs(&mut test), [], "it is from an earlier run");

    for (id, url) in [
        "https://example.com/downloads/bird.xpi",
        "https://addons.mozilla.org.example.com/downloads/bird.xpi",
        "https://addons.mozilla.org/firefox/downloads/bird.pdf",
    ]
    .into_iter()
    .enumerate()
    {
        test.send(with_url(
            new_download(3 + id as u64, DownloadStatus::Completed),
            url,
        ));
        assert_eq!(installs(&mut test), [], "{url}");
    }
}

#[gpui::test]
fn a_finished_download_marks_the_button_until_the_panel_opens(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(new_download(1, DownloadStatus::InProgress));
    test.keys("escape");
    assert!(!test.shows("downloads-finished-dot"));

    test.send(new_download(1, DownloadStatus::Completed));
    assert!(test.shows("downloads-finished-dot"));
    test.send(download(2, DownloadStatus::Completed));
    assert!(test.shows("downloads-finished-dot"));

    test.click("downloads-button");
    assert!(!test.shows("downloads-finished-dot"));
    test.click("downloads-button");
    assert!(
        !test.shows("downloads-finished-dot"),
        "the dot stays away after the panel showed the download"
    );
}

#[gpui::test]
fn a_download_that_finishes_with_the_panel_open_leaves_no_dot(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(new_download(1, DownloadStatus::InProgress));
    test.send(new_download(1, DownloadStatus::Completed));
    test.keys("escape");
    assert!(!test.shows("downloads-finished-dot"));
}

#[gpui::test]
fn the_menu_of_a_download_copies_its_link_and_acts_on_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(download(1, DownloadStatus::Canceled));
    test.send(download(2, DownloadStatus::InProgress));
    test.keys("secondary-shift-j");

    test.right_click("download-1");
    assert!(test.shows("downloads-panel"), "the panel stays");
    assert_eq!(
        test.menu_labels(),
        ["Copy Download Link", "Remove from List"]
    );
    test.choose_menu_item("Copy Download Link");
    let copied = test.cx.update(|_, cx| {
        cx.read_clipboard(gpui::ClipboardKind::Standard)
            .and_then(|item| item.text())
    });
    assert_eq!(copied.as_deref(), Some("https://example.com/file-1.zip"));

    test.right_click("download-2");
    assert_eq!(test.menu_labels(), ["Cancel", "Copy Download Link"]);
    test.commands();
    // A real press on the item, which is outside the panel.
    test.keys("down enter");
    assert!(test.commands().contains(&Command::DownloadAction {
        id: 2,
        action: DownloadAction::Cancel,
    }));
}
