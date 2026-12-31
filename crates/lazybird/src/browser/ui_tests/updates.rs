use std::{sync::Arc, time::Duration};

use gpui::TestAppContext;

use super::BrowserTest;
use crate::{
    engine::Command,
    updates::{
        NIGHTLY_PAGE, SelfUpdate, UpdateState, Updates,
        test_support::FakeReleases,
        tests::{PUBLIC_KEY, signed_installer, signed_release},
    },
};

fn check_from_the_app_menu(test: &mut BrowserTest) {
    test.click("app-menu-button");
    test.choose_menu_item("Check for Updates…");
}

fn state(test: &mut BrowserTest) -> UpdateState {
    test.read(|_, cx| Updates::state(cx))
}

#[gpui::test]
fn a_build_without_updates_has_no_check(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.click("app-menu-button");
    assert!(
        !test
            .menu_labels()
            .contains(&"Check for Updates…".to_owned())
    );
    assert!(!test.shows("update-button"));
}

fn run_nightly_build_of_age(test: &mut BrowserTest, days: i64) {
    test.update(|_, _, cx| {
        let built_at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(days * 24);
        Updates::init_nightly(built_at, cx);
    });
    test.wait(Duration::from_secs(31));
}

#[gpui::test]
fn an_old_nightly_build_shows_where_the_latest_one_is(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    run_nightly_build_of_age(&mut test, 14);
    assert_eq!(state(&mut test), UpdateState::OldNightly { days: 14 });
    test.commands();

    test.click("update-button");
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::CreateTab { text, .. } if text == NIGHTLY_PAGE
    )));
    assert!(!test.shows("update-button"), "the user saw the notice");
    test.wait(Duration::from_secs(13 * 60 * 60));
    assert!(
        !test.shows("update-button"),
        "the next check doesn't bring the notice back"
    );
}

#[gpui::test]
fn a_recent_nightly_build_shows_no_notice_and_has_no_check(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    run_nightly_build_of_age(&mut test, 13);
    assert!(!test.shows("update-button"));
    test.click("app-menu-button");
    assert!(
        !test
            .menu_labels()
            .contains(&"Check for Updates…".to_owned())
    );
}

#[gpui::test]
fn a_newer_release_shows_its_downloads(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| {
        let source = Arc::new(FakeReleases::with_release("2099.1.0", &[]));
        Updates::init_for_test("deb", None, None, source, cx);
    });
    check_from_the_app_menu(&mut test);
    assert!(
        matches!(state(&mut test), UpdateState::Available(release) if release.version == "2099.1.0")
    );
    test.click("update-button");
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::CreateTab { text, .. } if text == "https://example.com/releases/v2099.1.0"
    )));
    assert!(!test.shows("update-button"), "the user saw the release");
    assert_eq!(
        test.read(|_, cx| crate::hub::Hub::global(cx)
            .ui_state()
            .borrow()
            .dismissed_update
            .clone()),
        Some("2099.1.0".to_owned())
    );
}

#[gpui::test]
fn a_check_without_a_newer_release_says_so_for_a_while(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| {
        let source = Arc::new(FakeReleases::with_release(env!("CARGO_PKG_VERSION"), &[]));
        Updates::init_for_test("tarball", None, None, source, cx);
    });
    check_from_the_app_menu(&mut test);
    assert_eq!(state(&mut test), UpdateState::UpToDate);
    assert!(test.shows("update-button"));
    test.wait(Duration::from_secs(6));
    assert!(!test.shows("update-button"));
}

#[gpui::test]
fn a_failed_check_says_so(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| {
        Updates::init_for_test("rpm", None, None, Arc::new(FakeReleases::default()), cx);
    });
    check_from_the_app_menu(&mut test);
    assert!(matches!(state(&mut test), UpdateState::Failed(_)));
    assert!(test.shows("update-button"));
}

#[gpui::test]
fn an_appimage_updates_itself_and_offers_to_restart(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let appimage = directory.path().join("Lazybird.AppImage");
    std::fs::write(&appimage, b"old").unwrap();
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| {
        Updates::init_for_test(
            "appimage",
            Some(SelfUpdate::AppImage(appimage.clone())),
            Some(PUBLIC_KEY.to_owned()),
            Arc::new(signed_release()),
            cx,
        );
    });
    check_from_the_app_menu(&mut test);
    assert!(
        matches!(state(&mut test), UpdateState::Ready(release) if release.version == "2099.1.0")
    );
    assert!(test.shows("update-button"));
    assert_eq!(std::fs::read(&appimage).unwrap(), b"new");
}

#[gpui::test]
fn an_appimage_without_a_key_only_shows_the_release(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let appimage = directory.path().join("Lazybird.AppImage");
    std::fs::write(&appimage, b"old").unwrap();
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| {
        Updates::init_for_test(
            "appimage",
            Some(SelfUpdate::AppImage(appimage.clone())),
            None,
            Arc::new(signed_release()),
            cx,
        );
    });
    check_from_the_app_menu(&mut test);
    assert!(matches!(state(&mut test), UpdateState::Available(_)));
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old");
}

#[gpui::test]
fn an_installed_copy_downloads_the_newer_installer_and_offers_to_restart(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let downloads = directory.path().join("Updates");
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| {
        Updates::init_for_test(
            "installer",
            Some(SelfUpdate::Installer(downloads.clone())),
            Some(PUBLIC_KEY.to_owned()),
            Arc::new(signed_installer()),
            cx,
        );
    });
    check_from_the_app_menu(&mut test);
    assert!(
        matches!(state(&mut test), UpdateState::Ready(release) if release.version == "2099.1.0")
    );
    assert!(test.shows("update-button"));
    assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 1);
}

#[gpui::test]
fn an_updated_copy_deletes_its_installer(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let downloads = directory.path().join("Updates");
    std::fs::create_dir(&downloads).unwrap();
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| {
        let source = Arc::new(FakeReleases::with_release(env!("CARGO_PKG_VERSION"), &[]));
        Updates::init_for_test(
            "installer",
            Some(SelfUpdate::Installer(downloads.clone())),
            Some(PUBLIC_KEY.to_owned()),
            source,
            cx,
        );
    });
    check_from_the_app_menu(&mut test);
    assert_eq!(state(&mut test), UpdateState::UpToDate);
    assert!(!downloads.exists());
}
