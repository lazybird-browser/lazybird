use gpui::TestAppContext;

use super::{super::TabLayout, BrowserTest};
use crate::{
    browser::Privacy,
    engine::{Command, EngineEvent, FilterList, SearchEngine, WelcomeSettings},
    hub::Hub,
};

fn new_profile() -> WelcomeSettings {
    let search_engine = |name: &str, has_suggestions| SearchEngine {
        name: name.into(),
        has_suggestions,
    };
    let filter_list = |identifier: &str, name: &str| FilterList {
        identifier: identifier.into(),
        name: name.into(),
        description: format!("Blocks what {name} lists."),
        enabled: false,
    };
    WelcomeSettings {
        first_run_complete: false,
        search_engines: vec![
            search_engine("Bing", true),
            search_engine("Kagi", true),
            search_engine("Mojeek", false),
        ],
        search_engine: None,
        search_suggestions: false,
        content_blocking: false,
        filter_lists: vec![
            filter_list("easyList", "EasyList"),
            filter_list("easyPrivacy", "EasyPrivacy"),
        ],
    }
}

/// The window is tall enough for the whole screen, which scrolls in a smaller window.
fn tall_window(cx: &mut TestAppContext) -> BrowserTest {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.resize(gpui::size(gpui::px(1000.), gpui::px(1400.)));
    test
}

/// The window shows the welcome screen, and the test forgets the defaults that it chose.
fn welcome(cx: &mut TestAppContext) -> BrowserTest {
    let mut test = tall_window(cx);
    test.send(EngineEvent::WelcomeSettings(new_profile()));
    assert!(test.shows("welcome"));
    test.commands();
    test
}

fn search_engine_command(name: Option<&str>, suggestions: bool) -> Command {
    Command::SetSearchEngine {
        name: name.map(str::to_owned),
        suggestions,
    }
}

#[gpui::test]
fn a_new_profile_starts_with_kagi_and_easylist(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::WelcomeSettings(new_profile()));
    assert!(test.shows("welcome"));
    assert_eq!(
        test.commands(),
        vec![
            search_engine_command(Some("Kagi"), true),
            Command::SetFilterListEnabled {
                identifier: "easyList".into(),
                enabled: true,
            },
            Command::SetContentBlocking(true),
        ]
    );
    assert!(test.shows("welcome-search-engine"));
    assert!(test.shows("welcome-search-suggestions"));
    assert!(test.shows("welcome-filter-list-easyList"));
}

#[gpui::test]
fn starting_to_browse_completes_the_first_run(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    test.click("welcome-start-browsing");
    assert!(!test.shows("welcome"));
    assert_eq!(test.commands(), vec![Command::CompleteFirstRun]);

    // The engine sends the settings again after it saved them.
    test.send(EngineEvent::WelcomeSettings(WelcomeSettings {
        first_run_complete: true,
        ..new_profile()
    }));
    assert!(!test.shows("welcome"));
}

#[gpui::test]
fn the_screen_scrolls_in_a_small_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.resize(gpui::size(gpui::px(900.), gpui::px(500.)));
    test.send(EngineEvent::WelcomeSettings(new_profile()));
    let bottom = gpui::px(500.);
    let button = test.find("welcome-start-browsing").unwrap();
    assert!(button.top() > bottom, "the button is below the window");
    let screen = test.find("welcome").unwrap();
    test.scroll(screen.center(), -3000.);
    let button = test.find("welcome-start-browsing").unwrap();
    assert!(
        button.bottom() <= bottom,
        "the button scrolled into the window"
    );
}

#[gpui::test]
fn the_window_keeps_the_user_on_the_screen(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    let tabs = test.tabs();
    test.keys("secondary-t");
    test.keys("secondary-l");
    test.type_text("example");
    assert_eq!(test.tabs(), tabs);
    assert_eq!(test.commands(), vec![], "nothing reached the engine");

    test.click("welcome-start-browsing");
    test.commands();
    test.keys("secondary-t");
    assert_eq!(test.tabs().len(), tabs.len() + 1);
}

/// A press on the layer moves the window, which the test's window can't do. So the test only checks that the layer
/// covers the controls.
#[gpui::test]
fn a_layer_covers_the_controls_of_the_chrome(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    for (control, part) in [
        ("sidebar-new-tab", "sidebar"),
        ("app-menu-button", "toolbar"),
        ("screenshot-button", "toolbar"),
    ] {
        let control_bounds = test.find(control).unwrap();
        let lock = test.find(&format!("welcome-lock-{part}")).unwrap();
        assert!(
            lock.contains(&control_bounds.center()),
            "{control} is under the layer"
        );
    }
    test.click("welcome-layout-top");
    let new_tab = test.find("strip-new-tab").unwrap();
    let lock = test.find("welcome-lock-tab-strip").unwrap();
    assert!(
        lock.contains(&new_tab.center()),
        "the tab strip's new tab button is under the layer"
    );
    test.click("welcome-start-browsing");
    assert!(!test.shows("welcome-lock-toolbar"));
}

#[gpui::test]
fn the_tab_is_the_welcome_screen(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    assert_eq!(test.window_title().as_deref(), Some("Welcome to Lazybird"));
    test.click("welcome-start-browsing");
    assert_eq!(test.window_title().as_deref(), Some("Page"));
}

#[gpui::test]
fn a_finished_first_run_shows_no_welcome(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(EngineEvent::WelcomeSettings(WelcomeSettings {
        first_run_complete: true,
        ..new_profile()
    }));
    assert!(!test.shows("welcome"));
    assert!(test.commands().is_empty());
}

#[gpui::test]
fn a_profile_from_before_the_welcome_screen_skips_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.update(|_, _, cx| Hub::global(cx).ui_state().borrow_mut().predates_welcome = true);
    test.send(EngineEvent::WelcomeSettings(new_profile()));
    assert!(!test.shows("welcome"));
    assert_eq!(test.commands(), vec![Command::CompleteFirstRun]);
}

#[gpui::test]
fn a_private_window_shows_no_welcome(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    test.send(EngineEvent::WelcomeSettings(new_profile()));
    assert!(!test.shows("welcome"));
    assert!(test.commands().is_empty());
}

#[gpui::test]
fn choosing_a_layout_changes_the_tabs(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    test.click("welcome-layout-top");
    let commands = test.commands();
    assert!(
        matches!(&commands[..], [Command::SetTabSettings(settings)] if !settings.vertical_tabs),
        "{commands:?}"
    );
    assert!(!test.shows("welcome-sidebar-position"));
    assert_eq!(
        test.read(|browser, _| browser.tab_layout()),
        TabLayout::Horizontal,
        "the window shows the choice before the engine sends it back"
    );

    test.click("welcome-layout-sidebar");
    let commands = test.commands();
    assert!(
        matches!(&commands[..], [Command::SetTabSettings(settings)]
            if settings.vertical_tabs && settings.everything_in_sidebar),
        "{commands:?}"
    );
    assert!(!test.shows("welcome-sidebar-position"));

    test.click("welcome-layout-side");
    test.commands();
    test.click("welcome-sidebar-position");
    assert_eq!(test.menu_labels(), ["Left", "Right"]);
    test.choose_menu_item("Right");
    let commands = test.commands();
    assert!(
        matches!(&commands[..], [Command::SetTabSettings(settings)]
            if settings.vertical_tabs && !settings.everything_in_sidebar && settings.vertical_tabs_on_right),
        "{commands:?}"
    );
}

#[gpui::test]
fn choosing_an_accent_color_tints_the_window(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    let accent = test.read(|browser, _| browser.theme.accent);
    test.click("welcome-accent-moss");
    assert_eq!(test.commands(), vec![Command::SetColorTheme("moss".into())]);
    assert_ne!(test.read(|browser, _| browser.theme.accent), accent);
}

#[gpui::test]
fn the_theme_button_opens_the_theme_picker(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    test.click("welcome-choose-theme");
    assert!(test.shows("theme-picker"));
    assert!(!test.shows("theme-browser"));
}

#[gpui::test]
fn the_zed_themes_button_opens_zed_themes(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    test.click("welcome-browse-zed-themes");
    assert!(test.shows("theme-browser"));
}

#[gpui::test]
fn choosing_a_search_engine(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    test.click("welcome-search-suggestions");
    assert_eq!(
        test.commands(),
        vec![search_engine_command(Some("Kagi"), false)]
    );

    test.click("welcome-search-engine");
    assert_eq!(test.menu_labels(), ["None", "Bing", "Kagi", "Mojeek"]);
    test.choose_menu_item("Mojeek");
    assert_eq!(
        test.commands(),
        vec![search_engine_command(Some("Mojeek"), true)]
    );
    assert!(
        !test.shows("welcome-search-suggestions"),
        "Mojeek has no suggestions"
    );

    test.click("welcome-search-engine");
    test.choose_menu_item("None");
    assert_eq!(test.commands(), vec![search_engine_command(None, true)]);
}

#[gpui::test]
fn choosing_what_to_block(cx: &mut TestAppContext) {
    let mut test = welcome(cx);
    test.click("welcome-filter-list-easyPrivacy");
    assert_eq!(
        test.commands(),
        vec![Command::SetFilterListEnabled {
            identifier: "easyPrivacy".into(),
            enabled: true,
        }]
    );

    test.click("welcome-content-blocking");
    assert_eq!(test.commands(), vec![Command::SetContentBlocking(false)]);
    assert!(!test.shows("welcome-filter-list-easyList"));
}

#[gpui::test]
fn turning_blocking_on_without_lists_turns_easylist_on(cx: &mut TestAppContext) {
    let mut test = tall_window(cx);
    // The user turned blocking off and every list too, then quit before they started browsing.
    test.send(EngineEvent::WelcomeSettings(WelcomeSettings {
        search_engine: Some("Kagi".into()),
        search_suggestions: true,
        ..new_profile()
    }));
    test.click("welcome-filter-list-easyList");
    test.click("welcome-content-blocking");
    test.commands();
    test.click("welcome-content-blocking");
    assert_eq!(
        test.commands(),
        vec![
            Command::SetFilterListEnabled {
                identifier: "easyList".into(),
                enabled: true,
            },
            Command::SetContentBlocking(true),
        ]
    );
}
