use gpui::{Hsla, TestAppContext};

use super::BrowserTest;
use crate::engine::{AppearanceSettings, EngineEvent, TabId, ThemePreference};

fn color(hex: u32) -> Hsla {
    gpui::rgb(hex).into()
}

impl BrowserTest {
    fn set_interface_theme(&mut self, theme: ThemePreference) {
        self.send(EngineEvent::AppearanceSettings(AppearanceSettings {
            interface_theme: theme,
            ..Default::default()
        }));
    }

    fn page_background(&mut self, tab: TabId) -> Hsla {
        self.read(|browser, _| browser.page_background(tab))
    }
}

#[gpui::test]
fn the_page_area_shows_the_pages_background_where_the_page_has_no_frame(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();

    // Before the engine reports the page's color, the area is as dark or light as the theme.
    test.set_interface_theme(ThemePreference::Dark);
    assert_eq!(test.page_background(tab), color(0x1c1c1e));
    test.set_interface_theme(ThemePreference::Light);
    assert_eq!(test.page_background(tab), gpui::white());

    test.send(EngineEvent::PageBackgroundChanged(tab, color(0x0a141e)));
    assert_eq!(test.page_background(tab), color(0x0a141e));
    test.set_interface_theme(ThemePreference::Dark);
    assert_eq!(
        test.page_background(tab),
        color(0x0a141e),
        "the page's own color wins over the theme"
    );
}

#[gpui::test]
fn each_tab_keeps_its_own_pages_background(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tabs = test.tabs();
    test.send(EngineEvent::PageBackgroundChanged(tabs[1], color(0x102030)));
    assert_eq!(test.page_background(tabs[0]), gpui::white());
    assert_eq!(test.page_background(tabs[1]), color(0x102030));
}
