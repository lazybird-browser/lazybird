use gpui::{Modifiers, MouseButton, TestAppContext};

use super::BrowserTest;
use crate::browser::Privacy;
use crate::engine::{
    Command, EngineEvent, ExtensionAction, ExtensionButton, ExtensionClick, ExtensionMenuItem,
    ExtensionMenuItemKind, ExtensionMenuOwner, ExtensionPopupChange, ExtensionPopupEvent, MediaKey,
    TabId, TabSettings, WindowId, WindowReport,
};
use crate::extension_colors::{BarThemes, ExtensionColors};
use crate::page::modifier_bits;
use crate::theme::Theme;

fn extension(id: &str, name: &str, title: &str, pinned: bool) -> ExtensionAction {
    ExtensionAction {
        id: id.into(),
        button: Some(ExtensionButton::Action),
        name: name.into(),
        title: title.into(),
        badge_text: String::new(),
        badge_background_color: None,
        badge_text_color: None,
        enabled: true,
        pinned,
        has_options_page: false,
        icon: None,
    }
}

impl BrowserTest {
    fn send_extensions(&mut self) {
        self.send_extensions_for(None);
    }

    fn send_extensions_for(&mut self, window: Option<WindowId>) {
        self.send(EngineEvent::ExtensionActions {
            window,
            actions: vec![
                extension("readeck@readeck.com", "readeck", "Readeck", true),
                extension("imagus@example", "Imagus", "", false),
            ],
            has_extensions: true,
        });
    }

    /// The engine shows the popup of an extension for the tab. Returns the popup's own tab.
    fn open_popup(&mut self, owner_tab: TabId) -> TabId {
        let popup_tab = 99;
        self.send(EngineEvent::ExtensionPopup(ExtensionPopupChange {
            event: ExtensionPopupEvent::Open,
            popup_tab,
            owner_tab,
            extension_id: "readeck@readeck.com".into(),
            width: 300,
            height: 200,
        }));
        popup_tab
    }

    fn panel_names(&mut self) -> Vec<String> {
        self.read(|browser, _| {
            browser
                .extension_buttons
                .extensions
                .iter()
                .map(|extension| extension.name.to_string())
                .collect()
        })
    }
}

#[gpui::test]
fn the_panel_opens_an_extension_that_is_not_pinned(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    assert_eq!(test.panel_names(), ["Readeck", "Imagus"]);
    assert!(!test.shows("extensions-panel"));

    test.click("extensions-button");
    assert!(test.shows("extensions-panel"));
    assert!(test.shows("extensions-panel-row-1"));

    let tab = test.active_tab();
    test.click("extensions-panel-row-1");
    assert!(test.commands().contains(&Command::ClickExtensionAction {
        tab,
        extension_id: "imagus@example".into(),
        click: plain_click(ExtensionButton::Action),
    }));
    assert!(!test.shows("extensions-panel"));
}

fn plain_click(button: ExtensionButton) -> ExtensionClick {
    ExtensionClick {
        button,
        is_middle_click: false,
        modifiers: 0,
    }
}

#[gpui::test]
fn an_extension_hears_of_the_keys_and_the_middle_button(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    let tab = test.active_tab();
    let clicks = |test: &mut BrowserTest| -> Vec<Command> {
        test.commands()
            .into_iter()
            .filter(|command| matches!(command, Command::ClickExtensionAction { .. }))
            .collect()
    };
    clicks(&mut test);
    let shift = Modifiers::shift();
    let command = |extension_id: &str, is_middle_click| Command::ClickExtensionAction {
        tab,
        extension_id: extension_id.into(),
        click: ExtensionClick {
            button: ExtensionButton::Action,
            is_middle_click,
            modifiers: modifier_bits(&shift),
        },
    };
    for (button, is_middle_click) in [(MouseButton::Left, false), (MouseButton::Middle, true)] {
        test.click_with("extension-0", button, shift);
        assert_eq!(
            clicks(&mut test),
            [command("readeck@readeck.com", is_middle_click)]
        );

        test.click("extensions-button");
        test.click_with("extensions-panel-row-1", button, shift);
        assert_eq!(
            clicks(&mut test),
            [command("imagus@example", is_middle_click)]
        );
        assert!(!test.shows("extensions-panel"));
    }

    test.click("extensions-button");
    for selector in ["extensions-panel-pin-1", "extensions-panel-more-1"] {
        test.click_with(selector, MouseButton::Middle, Modifiers::none());
        assert_eq!(clicks(&mut test), []);
    }
}

#[gpui::test]
fn each_button_of_an_extension_is_clicked_as_itself(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let stash = extension("stash@example", "Stash", "", true);
    test.send(EngineEvent::ExtensionActions {
        window: None,
        actions: vec![
            stash.clone(),
            ExtensionAction {
                button: Some(ExtensionButton::PageAction),
                ..stash
            },
        ],
        has_extensions: true,
    });
    let tab = test.active_tab();
    let click = |button| Command::ClickExtensionAction {
        tab,
        extension_id: "stash@example".into(),
        click: plain_click(button),
    };
    test.commands();

    test.click("extension-0");
    let commands = test.commands();
    assert!(commands.contains(&click(ExtensionButton::Action)));
    assert!(!commands.contains(&click(ExtensionButton::PageAction)));

    test.click("extension-1");
    assert!(
        test.commands()
            .contains(&click(ExtensionButton::PageAction))
    );

    test.click("extensions-button");
    test.click("extensions-panel-row-1");
    assert!(
        test.commands()
            .contains(&click(ExtensionButton::PageAction))
    );

    test.right_click("extension-1");
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::OpenExtensionMenu {
            owner: ExtensionMenuOwner::Button(_, ExtensionButton::PageAction),
            ..
        }
    )));
}

#[gpui::test]
fn the_panel_opens_the_firefox_add_ons_site(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    test.click("extensions-button");
    test.commands();
    test.click("extensions-panel-get-more");
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::CreateTab { text, .. } if text == "https://addons.mozilla.org/en-US/firefox/"
    )));
    assert!(!test.shows("extensions-panel"));
}

#[gpui::test]
fn only_the_firefox_add_ons_site_gets_the_script_that_offers_its_extensions(
    cx: &mut TestAppContext,
) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let mut gets_script = |url: &str| {
        test.commands();
        test.load(tab, url, "Page");
        test.commands().iter().any(|command| {
            matches!(command, Command::RunScript { script, .. } if script.contains("Add to Lazybird"))
        })
    };
    assert!(gets_script(
        "https://addons.mozilla.org/en-US/firefox/addon/bird/"
    ));
    assert!(!gets_script("https://example.com/addons.mozilla.org/"));
    assert!(!gets_script("https://addons.mozilla.org.example.com/"));
}

#[gpui::test]
fn the_panel_pins_and_unpins(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    test.click("extensions-button");
    test.click("extensions-panel-pin-1");
    assert!(test.commands().contains(&Command::SetExtensionPinned {
        extension_id: "imagus@example".into(),
        pinned: true
    }));
    test.click("extensions-panel-pin-0");
    assert!(test.commands().contains(&Command::SetExtensionPinned {
        extension_id: "readeck@readeck.com".into(),
        pinned: false
    }));
    assert!(
        test.shows("extensions-panel"),
        "pinning leaves the panel open"
    );
}

#[gpui::test]
fn the_panel_closes_on_escape_and_on_its_button(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    test.click("extensions-button");
    test.keys("escape");
    assert!(!test.shows("extensions-panel"));
    test.click("extensions-button");
    test.click("extensions-button");
    assert!(!test.shows("extensions-panel"));
}

#[gpui::test]
fn a_private_window_shows_the_buttons_of_extensions_that_may_run_there(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    let own = test.read(|browser, _| browser.window_id);
    test.send_extensions_for(Some(own));
    assert!(test.shows("extensions-button"));

    let tab = test.active_tab();
    test.click("extension-0");
    assert!(test.commands().contains(&Command::ClickExtensionAction {
        tab,
        extension_id: "readeck@readeck.com".into(),
        click: plain_click(ExtensionButton::Action),
    }));
}

#[gpui::test]
fn a_private_window_shows_the_buttons_of_extensions_in_the_sidebar(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    test.send(EngineEvent::TabSettings(TabSettings {
        vertical_tabs: true,
        vertical_tabs_expanded: true,
        everything_in_sidebar: true,
        ..TabSettings::default()
    }));
    let own = test.read(|browser, _| browser.window_id);
    test.send_extensions_for(Some(own));
    assert!(test.shows("extension-0"));
}

#[gpui::test]
fn each_window_shows_the_buttons_for_its_own_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let own = test.read(|browser, _| browser.window_id);
    test.send_extensions_for(Some(own + 1));
    assert!(
        test.panel_names().is_empty(),
        "the buttons are for another window's tab"
    );
    test.send_extensions_for(Some(own));
    assert_eq!(test.panel_names().len(), 2);
}

fn window_reports(commands: Vec<Command>) -> Vec<WindowReport> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::ReportWindow { report, .. } => Some(report),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn extensions_hear_of_the_tabs_of_the_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tabs = test.tabs();
    test.keys("secondary-t");
    let new_tab = test.active_tab();
    let report = window_reports(test.commands())
        .pop()
        .expect("the window reports its new tab");
    assert_eq!(report.tabs, [tabs[0], tabs[1], new_tab]);
    assert_eq!(report.current_tab, Some(2));
    assert!(!report.closing);
    assert_eq!(report.moved_tab, None);

    // Nothing that extensions see changed.
    test.update(|_, _, cx| cx.notify());
    assert_eq!(window_reports(test.commands()), []);
}

#[gpui::test]
fn extensions_hear_which_tab_the_user_moved(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    // The sidebar lists the tabs from the top.
    let from = test.center_of(&format!("tab-{second}"));
    let first_bounds = test
        .find(&format!("tab-{first}"))
        .expect("the first tab shows");
    let to = first_bounds.center() - gpui::point(gpui::px(0.), first_bounds.size.height / 3.);
    test.drag(from, to);
    let reports = window_reports(test.commands());
    let report = reports.last().expect("the move makes a report");
    assert_eq!(report.tabs, [second, first]);
    assert_eq!(report.moved_tab, Some(second));
}

#[gpui::test]
fn extensions_hear_that_the_window_closes_before_its_tabs_do(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.update(|_, window, _| window.remove_window());
    let commands: Vec<_> = test
        .commands()
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                Command::ReportWindow { .. } | Command::CloseTab { .. }
            )
        })
        .collect();
    assert!(
        matches!(
            &commands[..],
            [Command::ReportWindow { report, .. }, Command::CloseTab { tab: closed, .. }]
                if report.closing && *closed == tab
        ),
        "{commands:#?}"
    );
}

#[gpui::test]
fn extensions_hear_of_a_tab_that_gets_its_page_again(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    // The engine discarded the tab that shows, so the window opens it again at once.
    test.send(EngineEvent::TabDiscarded(tab));
    let commands = test.commands();
    let created = commands
        .iter()
        .position(
            |command| matches!(command, Command::CreateTab { tab: created, .. } if *created == tab),
        )
        .expect("the window opens the tab again");
    assert!(
        commands[created..]
            .iter()
            .any(|command| matches!(command, Command::ReportWindow { .. })),
        "extensions hear of the tab's new page: {commands:#?}"
    );
}

#[gpui::test]
fn extensions_hear_the_new_size_of_the_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    let report = window_reports(test.commands())
        .pop()
        .expect("the window reports its new size");
    assert_eq!((report.bounds.2, report.bounds.3), (900, 700));
}

#[gpui::test]
fn a_click_outside_the_popup_hides_it_before_the_engine_closes_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.open_popup(tab);
    assert!(test.shows("extension-popup"));
    test.commands();

    test.click_across("page-area", 0.1);
    assert!(test.commands().contains(&Command::CloseExtensionPopup(tab)));
    assert!(!test.shows("extension-popup"));
}

#[gpui::test]
fn the_popup_takes_the_color_of_its_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let tab_color = test.read(|browser, _| browser.page_background(tab));
    let popup_tab = test.open_popup(tab);
    let dark: gpui::Hsla = gpui::rgb(0x202020).into();
    test.send(EngineEvent::PageBackgroundChanged(popup_tab, dark));

    assert_eq!(
        test.read(|browser, _| browser.page_background(popup_tab)),
        dark
    );
    assert_eq!(
        test.read(|browser, _| browser.page_background(tab)),
        tab_color
    );
}

#[gpui::test]
fn the_menu_of_a_button_shows_the_items_of_its_extension(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send_extensions();
    test.commands();
    test.right_click("extension-0");
    let id = "readeck@readeck.com";
    let menu = test
        .commands()
        .into_iter()
        .find_map(|command| match command {
            Command::OpenExtensionMenu { menu, owner, .. } => {
                assert_eq!(
                    owner,
                    ExtensionMenuOwner::Button(id.into(), ExtensionButton::Action)
                );
                Some(menu)
            }
            _ => None,
        })
        .expect("the engine hears of the menu");
    let item = |item, title: &str| ExtensionMenuItem {
        extension_id: id.into(),
        extension_name: "readeck".into(),
        id: item,
        parent: None,
        kind: ExtensionMenuItemKind::Normal,
        title: title.into(),
        enabled: true,
        checked: false,
        icon: None,
    };
    test.send(EngineEvent::ExtensionMenuChanged {
        tab,
        menu,
        extension_id: id.into(),
        items: vec![item(1, "Save"), item(2, "Open List")],
    });
    let labels = test.menu_labels();
    assert_eq!(
        labels[labels.len() - 3..],
        ["Manage Extensions", "Save", "Open List"],
        "the button's own menu needs no submenu for the extension"
    );
}

#[gpui::test]
fn a_media_key_goes_to_the_active_tab_wherever_the_keyboard_is(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tab = test.active_tab();
    test.update(|browser, window, cx| browser.focus_location_bar(window, cx));
    test.commands();
    let pressed = |test: &mut BrowserTest, keys: &str| -> Vec<Command> {
        test.keys(keys);
        test.commands()
            .into_iter()
            .filter(|command| matches!(command, Command::MediaKey { .. }))
            .collect()
    };
    for (name, key) in [
        ("xf86audioplay", MediaKey::PlayPause),
        ("xf86audionext", MediaKey::NextTrack),
        ("xf86audioprev", MediaKey::PreviousTrack),
        ("xf86audiostop", MediaKey::Stop),
    ] {
        assert_eq!(pressed(&mut test, name), [Command::MediaKey { tab, key }]);
    }
    assert_eq!(pressed(&mut test, "shift-xf86audioplay"), []);
}

impl BrowserTest {
    fn send_colors(&mut self, json: &str) {
        let window = self.read(|browser, _| browser.window_id);
        self.send(EngineEvent::ExtensionColors {
            window,
            colors: ExtensionColors::parse(json).unwrap(),
        });
    }

    fn themes(&mut self) -> (Theme, BarThemes) {
        self.read(|browser, _| (browser.theme, browser.bars))
    }
}

#[gpui::test]
fn an_extension_colors_the_bars_and_leaves_the_menus_alone(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let (own, bars) = test.themes();
    assert_eq!(bars, own.into());

    test.send_colors(r#"{"frame":[0,0,128,255],"toolbar":[128,0,0,255]}"#);
    let (theme, bars) = test.themes();
    assert_eq!(theme, own);
    assert_eq!(bars.tabs.sidebar, gpui::rgb(0x000080).into());
    assert_eq!(bars.toolbar.chrome, gpui::rgb(0x800000).into());

    // The colors stay when the user changes the window's own theme.
    test.update(|browser, window, cx| browser.update_theme(window, cx));
    assert_eq!(test.themes().1, bars);

    test.send_colors("{}");
    assert_eq!(test.themes(), (own, own.into()));
}

#[gpui::test]
fn an_extension_does_not_color_a_private_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    let before = test.themes();
    test.send_colors(r#"{"frame":[255,255,255,255],"color_scheme":"light"}"#);
    assert_eq!(test.themes(), before);
}

#[gpui::test]
fn an_extension_with_only_tools_has_a_row_that_opens_its_menu(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send_extensions();
    test.commands();
    test.click("extensions-button");
    assert!(test.commands().contains(&Command::SendExtensionActions));

    let id = "tools@example";
    test.send(EngineEvent::ExtensionActions {
        window: None,
        actions: vec![ExtensionAction {
            button: None,
            ..extension(id, "Tools", "", false)
        }],
        has_extensions: true,
    });
    assert!(!test.shows("extensions-panel-pin-0"));
    test.click("extensions-panel-row-0");
    let commands = test.commands();
    let owner = ExtensionMenuOwner::Tools(id.into());
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::OpenExtensionMenu { owner: opened, .. } if *opened == owner
    )));
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::ClickExtensionAction { .. }))
    );
    assert_eq!(test.menu_labels(), ["Options\u{2026}", "Manage Extensions"]);
}
