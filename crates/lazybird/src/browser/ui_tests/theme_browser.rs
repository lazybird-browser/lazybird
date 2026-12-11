use std::sync::Arc;

use gpui::{Hsla, Modifiers, TestAppContext, VisualTestContext};

use super::BrowserTest;
use crate::{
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
    window: VisualTestContext,
    store: ThemeStore,
    _profile: tempfile::TempDir,
}

impl ThemeBrowserTest {
    fn open(cx: &mut TestAppContext) -> Self {
        let browser = BrowserTest::new(cx, &["https://example.com"]);
        let profile = tempfile::tempdir().expect("a directory");
        let store = ThemeStore::new(profile.path().join("lazybird-themes"));
        browser.cx.cx.update(|cx| {
            Hub::set_themes_for_test(store.clone(), Arc::new(FakeExtensions), cx);
            Hub::open_theme_browser(cx);
        });
        browser.cx.run_until_parked();
        let handle = browser
            .cx
            .cx
            .read(|cx| Hub::global(cx).theme_browser())
            .expect("the theme browser opened");
        let window = VisualTestContext::from_window(handle.into(), &browser.cx.cx);
        Self {
            browser,
            window,
            store,
            _profile: profile,
        }
    }

    fn shows(&mut self, selector: &str) -> bool {
        let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
        self.window.update(|window, _| window.refresh());
        self.window.run_until_parked();
        self.window.debug_bounds(selector).is_some()
    }

    fn click(&mut self, selector: &str) {
        let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
        self.window.update(|window, _| window.refresh());
        self.window.run_until_parked();
        let position = self
            .window
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("nothing shows with the debug selector {selector:?}"))
            .center();
        self.window
            .simulate_mouse_move(position, None, Modifiers::none());
        self.window.simulate_click(position, Modifiers::none());
        self.window.run_until_parked();
    }

    fn browser_theme(&mut self) -> Theme {
        self.browser.read(|browser, _| browser.theme())
    }
}

#[gpui::test]
fn the_theme_browser_searches_zeds_theme_extensions(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    assert!(test.shows("extension-night"));
    assert!(test.shows("extension-paper"));

    test.window.simulate_input("pap");
    test.browser.wait(std::time::Duration::from_secs(1));
    assert!(!test.shows("extension-night"));
    assert!(test.shows("extension-paper"));
}

#[gpui::test]
fn every_window_tries_a_theme_until_the_theme_browser_closes(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    let before = test.browser_theme();
    test.click("extension-night");
    test.click("zed-theme-Night Owl Dark");
    assert_eq!(test.browser_theme().chrome, color(0x102030));
    assert!(
        test.store.installed().is_empty(),
        "trying a theme installs nothing"
    );

    test.window.update(|window, _| window.remove_window());
    test.browser.cx.run_until_parked();
    assert_eq!(test.browser_theme(), before);
}

#[gpui::test]
fn using_a_theme_installs_it_in_lazybirds_profile(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    test.click("extension-night");
    test.click("zed-theme-Night Owl Dark");
    test.click("use-theme");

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

    // The theme stays when the theme browser closes.
    test.window.update(|window, _| window.remove_window());
    test.browser.cx.run_until_parked();
    assert_eq!(test.browser_theme().chrome, color(0x102030));
}

#[gpui::test]
fn an_extension_installs_and_goes_away(cx: &mut TestAppContext) {
    let mut test = ThemeBrowserTest::open(cx);
    test.click("install-paper");
    assert_eq!(test.store.installed().len(), 1);
    assert!(
        test.shows("uninstall-paper"),
        "an installed extension can be removed"
    );

    test.click("uninstall-paper");
    assert!(test.store.installed().is_empty());
    assert!(test.shows("install-paper"));
    assert!(
        test.browser
            .read(|browser, _| browser.themes.find("Paper Dark").is_none())
    );
}
