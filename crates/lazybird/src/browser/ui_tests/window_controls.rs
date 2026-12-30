//! The buttons that the browser draws on Windows. Windows itself acts on a click on one, which no test here can show.

use gpui::{TestAppContext, px};

use super::BrowserTest;

const BUTTONS: [&str; 3] = ["window-minimize", "window-maximize", "window-close"];

impl BrowserTest {
    fn with_window_controls(cx: &mut TestAppContext) -> Self {
        let mut test = Self::new(cx, &["https://example.com"]);
        test.update(|browser, _, cx| {
            browser.draws_window_controls = true;
            cx.notify();
        });
        test
    }

    /// The buttons are next to each other, in the top right corner of the window and nowhere else.
    fn assert_controls_in_corner(&mut self) {
        let width = self.update(|_, window, _| window.viewport_size().width);
        let [minimize, maximize, close] =
            BUTTONS.map(|button| self.find(button).expect("the button shows"));
        assert_eq!(close.right(), width);
        assert_eq!(close.left(), maximize.right());
        assert_eq!(maximize.left(), minimize.right());
        for button in [minimize, maximize, close] {
            assert!(button.top() <= px(1.));
            assert!(button.size.height >= px(30.));
        }
    }
}

#[gpui::test]
fn the_buttons_end_the_top_row_in_every_tab_layout(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_window_controls(cx);

    test.change_tab_settings(|settings| settings.vertical_tabs = false);
    test.assert_controls_in_corner();
    let strip = test.find("tab-strip").unwrap();
    assert!(strip.contains(&test.find("window-close").unwrap().center()));

    for on_right in [false, true] {
        test.change_tab_settings(|settings| {
            settings.vertical_tabs = true;
            settings.everything_in_sidebar = false;
            settings.vertical_tabs_on_right = on_right;
        });
        test.assert_controls_in_corner();
        let menu = test.find("app-menu-button").expect("the app menu shows");
        assert!(menu.right() <= test.find("window-minimize").unwrap().left());
    }
}

#[gpui::test]
fn a_thin_bar_over_the_page_has_the_buttons_while_the_sidebar_holds_the_toolbar(
    cx: &mut TestAppContext,
) {
    let mut test = BrowserTest::with_window_controls(cx);
    test.change_tab_settings(|settings| {
        settings.vertical_tabs = true;
        settings.everything_in_sidebar = true;
        settings.vertical_tabs_expanded = true;
    });
    test.assert_controls_in_corner();
    let bar = test.find("title-bar-over-page").expect("the bar shows");
    assert_eq!(test.find("page-area").unwrap().top(), bar.bottom());

    test.change_tab_settings(|settings| settings.vertical_tabs_expanded = false);
    assert!(!test.shows("title-bar-over-page"));
    test.assert_controls_in_corner();
}

#[gpui::test]
fn a_full_screen_window_has_no_buttons(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_window_controls(cx);
    test.update(|_, window, _| window.toggle_fullscreen());
    assert!(BUTTONS.iter().all(|button| !test.shows(button)));
    test.update(|_, window, _| window.toggle_fullscreen());
    test.assert_controls_in_corner();
}

#[gpui::test]
fn the_welcome_screen_leaves_the_buttons_to_the_user(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_window_controls(cx);
    test.send(crate::engine::EngineEvent::WelcomeSettings(
        super::welcome::new_profile(),
    ));
    assert!(test.shows("welcome-lock-toolbar") || test.shows("welcome-lock-tab-strip"));
    test.assert_controls_in_corner();
}

#[gpui::test]
fn a_press_moves_the_window_beside_the_buttons_but_not_on_them(cx: &mut TestAppContext) {
    let mut test = BrowserTest::with_window_controls(cx);
    test.change_tab_settings(|settings| {
        settings.vertical_tabs = true;
        settings.everything_in_sidebar = true;
        settings.vertical_tabs_expanded = true;
    });
    for button in BUTTONS {
        test.click(button);
    }
    assert_eq!(test.window_moves(), 0);
    test.click("title-bar-over-page");
    assert_eq!(test.window_moves(), 1);
}
