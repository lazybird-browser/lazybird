use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{
    AutoplayPolicy, BlockedResource, Command, EngineEvent, Permission, PermissionDecision,
    SitePermission, SiteSettings,
};

const ORIGIN: &str = "https://www.example.com";

fn settings() -> SiteSettings {
    SiteSettings {
        host: "www.example.com".into(),
        origin: ORIGIN.into(),
        insecure: false,
        autoplay: AutoplayPolicy::BlockAudio,
        default_autoplay: AutoplayPolicy::BlockAudio,
        autoplay_is_site_choice: false,
        force_dark: false,
        can_force_dark: true,
        content_blocking: true,
        can_toggle_content_blocking: true,
        blocked_resources: vec![BlockedResource {
            host: "ads.example.net".into(),
            kind: "script".into(),
        }],
        permissions: vec![SitePermission {
            permission: Permission::Camera,
            decision: Some(PermissionDecision::Block),
            one_time_grant_is_live: false,
        }],
        can_reset: true,
    }
}

impl BrowserTest {
    /// `None` means that the page has no site.
    fn open_site_settings(&mut self, settings: Option<SiteSettings>) {
        let tab = self.active_tab();
        self.click("site-settings-button");
        assert!(
            self.commands()
                .contains(&Command::WatchSiteSettings { tab, watch: true })
        );
        self.send(EngineEvent::SiteSettings(tab, settings));
    }
}

#[gpui::test]
fn the_panel_shows_the_sites_settings_and_changes_them(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let tab = test.active_tab();
    test.open_site_settings(Some(settings()));
    assert!(test.shows("site-settings-panel"));
    assert!(test.shows("site-settings-host"));

    test.click("site-settings-force-dark");
    assert!(test.commands().contains(&Command::SetSiteForceDark {
        tab,
        origin: ORIGIN.into(),
        enabled: true
    }));

    test.click("site-settings-autoplay");
    assert_eq!(
        test.menu_labels(),
        ["Allow", "Block audio", "Block", "Default (Block audio)"]
    );
    // The menu is outside the panel. A press outside the panel usually closes the panel. This click checks that a click
    // on the menu does not.
    test.click_across("page-popup", 0.5);
    assert!(
        test.shows("site-settings-panel"),
        "picking from the panel's menu leaves the panel open"
    );
    test.click("site-settings-autoplay");
    test.choose_menu_item("Block");
    assert!(test.commands().contains(&Command::SetSiteAutoplay {
        tab,
        origin: ORIGIN.into(),
        policy: Some(AutoplayPolicy::Block)
    }));

    test.click("site-settings-content-blocking");
    assert!(test.commands().contains(&Command::SetSiteContentBlocking {
        tab,
        origin: ORIGIN.into(),
        enabled: false
    }));

    test.click("site-settings-reset");
    assert!(test.commands().contains(&Command::ResetSiteSettings {
        tab,
        origin: ORIGIN.into()
    }));
}

#[gpui::test]
fn a_menu_of_settings_opens_with_nothing_highlighted(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    test.open_site_settings(Some(settings()));
    test.click("site-settings-autoplay");
    test.commands();
    test.keys("enter");
    assert_eq!(
        test.commands(),
        [],
        "Enter does not choose the checked item"
    );
}

#[gpui::test]
fn a_menu_changes_the_site_that_it_opened_for(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let tab = test.active_tab();
    let other_site = SiteSettings {
        host: "other.example".into(),
        origin: "https://other.example".into(),
        ..settings()
    };
    for (menu, choice, command) in [
        (
            "site-settings-autoplay",
            "Allow",
            Command::SetSiteAutoplay {
                tab,
                origin: ORIGIN.into(),
                policy: Some(AutoplayPolicy::Allow),
            },
        ),
        (
            "site-settings-permission-0",
            "Allow",
            Command::SetSitePermission {
                tab,
                origin: ORIGIN.into(),
                permission: Permission::Camera,
                decision: Some(PermissionDecision::Allow),
            },
        ),
    ] {
        test.open_site_settings(Some(settings()));
        test.click(menu);
        test.send(EngineEvent::SiteSettings(tab, Some(other_site.clone())));
        test.choose_menu_item(choice);
        assert!(test.commands().contains(&command), "{command:?}");
        test.keys("escape");
    }
}

#[gpui::test]
fn the_panel_lists_what_was_blocked(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    test.open_site_settings(Some(settings()));
    assert!(!test.shows("site-settings-blocked-list"));
    test.click("site-settings-blocked");
    assert!(test.shows("site-settings-blocked-list"));

    // The settings still have blocked resources. The panel hides them because content blocking is off.
    let tab = test.active_tab();
    test.send(EngineEvent::SiteSettings(
        tab,
        Some(SiteSettings {
            content_blocking: false,
            ..settings()
        }),
    ));
    assert!(!test.shows("site-settings-blocked-list"));
    assert!(!test.shows("site-settings-blocked"));
}

#[gpui::test]
fn the_panel_closes_on_escape_and_stops_watching(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://www.example.com"]);
    let tab = test.active_tab();
    test.open_site_settings(Some(settings()));
    test.keys("escape");
    assert!(!test.shows("site-settings-panel"));
    assert!(
        test.commands()
            .contains(&Command::WatchSiteSettings { tab, watch: false })
    );
}

#[gpui::test]
fn the_panel_closes_with_its_tab_switched_away(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://www.example.com"]);
    let tab = test.active_tab();
    test.open_site_settings(Some(settings()));
    test.keys("secondary-1");
    assert!(!test.shows("site-settings-panel"));
    assert!(
        test.commands()
            .contains(&Command::WatchSiteSettings { tab, watch: false })
    );
}

#[gpui::test]
fn a_page_without_a_site_says_so(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["file:///tmp/page.html"]);
    test.open_site_settings(None);
    assert!(test.shows("site-settings-panel"));
    assert!(!test.shows("site-settings-autoplay"));
    assert!(test.shows("site-settings-all"));
}
