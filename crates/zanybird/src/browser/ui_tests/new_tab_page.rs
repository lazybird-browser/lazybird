//! The new tab page, which the window's blur shows through as far as the user sets.

use gpui::{TestAppContext, WindowBackgroundAppearance};

use super::BrowserTest;

impl BrowserTest {
    fn background(&mut self) -> WindowBackgroundAppearance {
        self.read(|browser, _| browser.background_appearance)
    }

    fn new_tab_page_opacity(&mut self) -> f32 {
        self.read(|browser, _| browser.ui_state.borrow().new_tab_page_opacity())
    }
}

#[gpui::test]
fn the_new_tab_page_shows_the_windows_blur_and_a_page_does_not(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    assert!(test.shows("new-tab-page-date"));
    assert_eq!(test.background(), WindowBackgroundAppearance::Blurred);

    let tab = test.active_tab();
    test.load(tab, "https://example.com", "Example");
    assert!(!test.shows("new-tab-page-date"));
    assert_eq!(test.background(), WindowBackgroundAppearance::Opaque);

    test.keys("cmd-t");
    assert!(test.shows("new-tab-page-date"));
    assert_eq!(test.background(), WindowBackgroundAppearance::Blurred);
}

#[gpui::test]
fn the_slider_in_the_new_tab_pages_menu_sets_its_opacity(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &[""]);
    test.click("new-tab-page-settings");
    assert!(test.shows("new-tab-page-opacity-slider"));

    test.click_across("new-tab-page-opacity-slider", 0.25);
    assert_eq!(test.new_tab_page_opacity(), 0.25);
    assert_eq!(test.background(), WindowBackgroundAppearance::Blurred);
    assert!(
        test.shows("new-tab-page-opacity-slider"),
        "the menu stays open, to move the slider again"
    );

    // A page that is wholly opaque has nothing to show through, so the window draws no blur.
    test.click_across("new-tab-page-opacity-slider", 0.99);
    assert_eq!(test.new_tab_page_opacity(), 1.);
    assert_eq!(test.background(), WindowBackgroundAppearance::Opaque);
}
