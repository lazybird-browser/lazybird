use std::{sync::Arc, time::Duration};

use gpui::{Hsla, TestAppContext};

use super::BrowserTest;
use crate::{
    browser::BrowseThemes,
    hub::Hub,
    theme::Theme,
    zed_themes::{ThemeExtension, ThemeFile, ThemeSource, ThemeStore},
};

/// Zed's extensions as a test has them: each with one dark theme whose background is `color`.
struct FakeExtensions;

const EXTENSIONS: &[(&str, &str, &str)] = &[
    ("night", "Night Owl", "#102030"),
    ("paper", "Paper", "#405060"),
];

impl ThemeSource for FakeExtensions {
    fn search(&self, query: &str) -> anyhow::Result<Vec<ThemeExtension>> {
        Ok(EXTENSIONS
            .iter()
            .filter(|(_, name, _)| name.to_lowercase().contains(&query.to_lowercase()))
            .map(|(id, name, _)| ThemeExtension {
                id: (*id).into(),
                name: (*name).into(),
                version: "1.0.0".into(),
                description: Some(format!("{name} for Zed")),
                authors: vec!["Someone <someone@example.com>".into()],
                repository: None,
                download_count: 1234,
            })
            .collect())
    }

    fn download(&self, id: &str) -> anyhow::Result<Vec<ThemeFile>> {
        let (_, name, color) = EXTENSIONS
            .iter()
            .find(|(candidate, _, _)| *candidate == id)
            .ok_or_else(|| anyhow::anyhow!("no extension {id}"))?;
        Ok(vec![ThemeFile {
            name: format!("{id}.json"),
            contents: format!(
                r#"{{"name": "{name}", "themes": [{{"name": "{name} Dark", "appearance": "dark",
                    "style": {{"background": "{color}"}}}}]}}"#
            ),
        }])
    }
}

fn color(hex: u32) -> Hsla {
    gpui::rgb(hex).into()
}

struct ThemeBrowserTest {
    browser: BrowserTest,
    store: ThemeStore,
    _profile: tempfile::TempDir,
}

impl ThemeBrowserTest {
    fn new(cx: &mut TestAppContext) -> Self {
        let browser = BrowserTest::new(cx, &["https://example.com"]);
        let profile = tempfile::tempdir().expect("a directory");
        let store = ThemeStore::new(profile.path().join("lazybird-themes"));
        browser
            .cx
            .cx
            .update(|cx| Hub::set_themes_for_test(store.clone(), Arc::new(FakeExtensions), cx));
        Self {
            browser,
            store,
            _profile: profile,
        }
    }

    /// Opens the theme picker and turns to its page of Zed's themes.
    fn open(cx: &mut TestAppContext) -> Self {
        let mut test = Self::new(cx);
        test.browser.keys("secondary-k secondary-t");
        assert!(test.browser.shows("theme-list"));
        test.browser.click("browse-zed-themes");
        test
    }

    fn theme(&mut self) -> Theme {
        self.browser.read(|browser, _| browser.theme)
    }
}

#[gpui::test]
fn the_theme_picker_turns_to_zeds_themes_and_back(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    assert!(!test.browser.shows("theme-list"));
    assert!(test.browser.shows("extension-night"));
    assert!(test.browser.shows("extension-paper"));

    test.browser.type_text("pap");
    test.browser.wait(Duration::from_secs(1));
    assert!(!test.browser.shows("extension-night"));
    assert!(test.browser.shows("extension-paper"));

    test.browser.click("theme-browser-back");
    assert!(test.browser.shows("theme-list"));
    assert!(!test.browser.shows("theme-browser"));

    // The page keeps its search while the picker is open.
    test.browser.click("browse-zed-themes");
    assert!(!test.browser.shows("extension-night"));
    assert!(test.browser.shows("extension-paper"));
}

#[gpui::test]
fn the_window_tries_a_zed_theme_until_the_user_leaves_it(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    let before = test.theme();
    test.browser.click("extension-night");
    test.browser.click("zed-theme-Night Owl Dark");
    assert_eq!(test.theme().chrome, color(0x102030));
    assert!(
        test.store.installed().is_empty(),
        "trying a theme installs nothing"
    );

    test.browser.click("theme-browser-back");
    assert_eq!(test.theme(), before, "the list shows the window's theme");

    test.browser.click("browse-zed-themes");
    test.browser.click("zed-theme-Night Owl Dark");
    assert_eq!(test.theme().chrome, color(0x102030));
    test.browser.keys("escape");
    assert!(!test.browser.shows("theme-picker"));
    assert_eq!(test.theme(), before);
}

#[gpui::test]
fn using_a_zed_theme_installs_it_in_lazybirds_profile(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    test.browser.click("extension-night");
    test.browser.click("zed-theme-Night Owl Dark");
    test.browser.click("use-theme");

    let installed: Vec<String> = test
        .store
        .installed()
        .into_iter()
        .map(|extension| extension.id)
        .collect();
    assert_eq!(installed, ["night"]);
    let kept = test.browser.read(|browser, _| {
        let ui_state = browser.ui_state.borrow();
        (ui_state.light_theme.clone(), ui_state.dark_theme.clone())
    });
    assert!(
        [kept.0, kept.1].contains(&Some("Night Owl Dark".into())),
        "the theme is the one for the window's appearance"
    );
    assert!(
        test.browser
            .read(|browser, _| browser.themes.find("Night Owl Dark").is_some()),
        "the picker lists the installed theme"
    );

    // The theme stays when the picker closes.
    test.browser.keys("escape");
    assert!(!test.browser.shows("theme-picker"));
    assert_eq!(test.theme().chrome, color(0x102030));
}

#[gpui::test]
fn an_extension_installs_and_goes_away(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    test.browser.click("install-paper");
    assert_eq!(test.store.installed().len(), 1);
    assert!(
        test.browser.shows("uninstall-paper"),
        "an installed extension can be removed"
    );

    test.browser.click("uninstall-paper");
    assert!(test.store.installed().is_empty());
    assert!(test.browser.shows("install-paper"));
    assert!(
        test.browser
            .read(|browser, _| browser.themes.find("Paper Dark").is_none())
    );
}

#[gpui::test]
fn browse_zed_themes_opens_the_picker_at_zeds_themes(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::new(cx);
    test.browser
        .cx
        .update(|window, cx| window.dispatch_action(Box::new(BrowseThemes), cx));
    test.browser.cx.run_until_parked_with_frame();
    assert!(test.browser.shows("extension-night"));

    // The picker's own shortcut goes to its list from there.
    test.browser.keys("secondary-k secondary-t");
    assert!(test.browser.shows("theme-list"));
    test.browser.keys("secondary-k secondary-t");
    assert!(!test.browser.shows("theme-picker"));
}
