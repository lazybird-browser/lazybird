use gpui::{Modifiers, MouseButton, TestAppContext};

use super::BrowserTest;
use crate::browser::Privacy;
use crate::engine::{ClosedTabHistory, Command, EngineEvent, TabId, TabIndicators};

fn playing(tab: TabId, muted: bool) -> EngineEvent {
    EngineEvent::TabIndicators {
        tab,
        indicators: TabIndicators {
            playing_audio: true,
            ..Default::default()
        },
        muted,
    }
}

fn silent(tab: TabId, muted: bool) -> EngineEvent {
    EngineEvent::TabIndicators {
        tab,
        indicators: TabIndicators::default(),
        muted,
    }
}

fn mute_commands(commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .filter(|command| matches!(command, Command::SetMuted { .. }))
        .collect()
}

#[gpui::test]
fn a_tab_playing_sound_shows_a_speaker_that_mutes_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let speaker = format!("tab-audio-{tab}");
    assert!(!test.shows(&speaker), "a silent tab shows no speaker");

    test.send(playing(tab, false));
    test.click(&speaker);
    assert_eq!(
        mute_commands(test.commands()),
        vec![Command::SetMuted { tab, muted: true }]
    );

    // The user unmutes a tab with its speaker. So a muted tab keeps its speaker after the sound stops.
    test.send(silent(tab, true));
    assert!(test.shows(&speaker));
    test.click(&speaker);
    assert_eq!(
        mute_commands(test.commands()),
        vec![Command::SetMuted { tab, muted: false }]
    );
    test.send(silent(tab, false));
    assert!(!test.shows(&speaker));
}

#[gpui::test]
fn clicking_the_speaker_leaves_the_active_tab_as_it_is(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let [background, active] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    test.send(playing(background, false));
    test.click(&format!("tab-audio-{background}"));
    assert_eq!(test.active_tab(), active);
    assert_eq!(
        mute_commands(test.commands()),
        vec![Command::SetMuted {
            tab: background,
            muted: true
        }]
    );
}

#[gpui::test]
fn a_pinned_tab_shows_its_sound_on_its_icon(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tab = test.tabs()[0];
    test.update(|browser, _, cx| browser.set_tab_pinned(tab, true, cx));
    assert!(test.shows(&format!("pinned-tab-{tab}")));
    assert!(!test.shows(&format!("tab-icon-audio-{tab}")));

    test.send(playing(tab, false));
    test.click(&format!("tab-icon-audio-{tab}"));
    assert_eq!(
        mute_commands(test.commands()),
        vec![Command::SetMuted { tab, muted: true }]
    );
}

#[gpui::test]
fn the_tab_menu_mutes_and_unmutes_the_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();

    test.right_click(&format!("tab-{tab}"));
    test.choose_menu_item("Mute Tab");
    assert_eq!(
        mute_commands(test.commands()),
        vec![Command::SetMuted { tab, muted: true }]
    );

    test.right_click(&format!("tab-{tab}"));
    assert!(test.menu_labels().contains(&"Unmute Tab".to_owned()));
    test.choose_menu_item("Unmute Tab");
    assert_eq!(
        mute_commands(test.commands()),
        vec![Command::SetMuted { tab, muted: false }]
    );
}

#[gpui::test]
fn urls_from_another_application_open_as_tabs_and_show_the_first(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let before = test.tabs();
    test.open_urls(&["https://ladybird.org", "https://zed.dev"]);

    let created: Vec<(String, bool)> = test
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::CreateTab { text, active, .. } => Some((text, active)),
            _ => None,
        })
        .collect();
    assert_eq!(
        created,
        [
            ("https://ladybird.org".to_owned(), true),
            ("https://zed.dev".to_owned(), false),
        ]
    );
    let tabs = test.tabs();
    assert_eq!(tabs.len(), before.len() + 2);
    assert_eq!(test.active_tab(), tabs[before.len()]);
}

fn history_commands(commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                Command::CloseTab { .. }
                    | Command::RestoreClosedTabHistory { .. }
                    | Command::CreateTab { .. }
            )
        })
        .collect()
}

#[gpui::test]
fn a_reopened_tab_comes_back_with_the_history_that_the_engine_kept(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let closed = test.active_tab();
    test.keys("secondary-w");
    assert_eq!(
        history_commands(test.commands()),
        vec![Command::CloseTab {
            tab: closed,
            history: ClosedTabHistory::Keep
        }]
    );

    test.keys("secondary-shift-t");
    let reopened = test.active_tab();
    assert_ne!(
        reopened, closed,
        "the engine may not have closed the old tab yet"
    );
    let commands = history_commands(test.commands());
    assert_eq!(
        commands[0],
        Command::RestoreClosedTabHistory {
            closed_tab: closed,
            tab: reopened
        }
    );
    assert!(
        matches!(&commands[1..], [Command::CreateTab { tab, .. }] if *tab == reopened),
        "the engine opens the tab after it moved the history: {commands:?}"
    );
}

#[gpui::test]
fn the_engine_forgets_the_history_of_a_new_tab_page_that_closes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-t");
    let new_tab = test.active_tab();
    test.commands();
    test.keys("secondary-w");
    assert_eq!(
        history_commands(test.commands()),
        vec![Command::CloseTab {
            tab: new_tab,
            history: ClosedTabHistory::Forget
        }]
    );
}

fn history_keys(commands: &[Command]) -> Vec<(TabId, u64)> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::SetTabHistoryKey { tab, key } => Some((*tab, *key)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_tab_gets_the_key_of_its_kept_history_before_it_opens(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.keys("secondary-t");
    let tab = test.active_tab();
    let commands = test.commands();
    let keyed = commands.iter().position(
        |command| matches!(command, Command::SetTabHistoryKey { tab: keyed, .. } if *keyed == tab),
    );
    let created = commands.iter().position(
        |command| matches!(command, Command::CreateTab { tab: created, .. } if *created == tab),
    );
    assert!(
        matches!((keyed, created), (Some(keyed), Some(created)) if keyed < created),
        "{commands:#?}"
    );
}

#[gpui::test]
fn a_private_tab_keeps_no_history(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new_with_privacy(cx, &["https://example.com"], Privacy::Private);
    test.keys("secondary-t");
    assert_eq!(history_keys(&test.commands()), []);
}

#[gpui::test]
fn a_reopened_tab_keeps_the_key_of_its_history(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let closed = test.active_tab();
    let key = test.read(|browser, _| {
        browser
            .tabs
            .iter()
            .find(|tab| tab.id == closed)
            .and_then(|tab| tab.history_key)
    });
    assert!(key.is_some(), "a tab of a normal window has a key");
    test.keys("secondary-w");
    test.keys("secondary-shift-t");
    let reopened = test.active_tab();
    assert_eq!(history_keys(&test.commands()), [(reopened, key.unwrap())]);
}

#[gpui::test]
fn a_new_tab_shows_a_spinner_until_it_has_an_icon_or_has_loaded(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    assert!(!test.shows("tab-spinner"), "the page has loaded");

    test.keys("secondary-t");
    let tab = test.active_tab();
    assert!(test.shows("tab-spinner"));
    test.send(EngineEvent::LoadingChanged(tab, false));
    assert!(!test.shows("tab-spinner"));

    test.send(EngineEvent::LoadingChanged(tab, true));
    assert!(test.shows("tab-spinner"));
    test.send(EngineEvent::FaviconChanged(
        tab,
        Some(crate::engine::Frame {
            width: 16,
            height: 16,
            device_pixel_ratio: 1.,
            bgra: vec![0xff; 16 * 16 * 4],
        }),
    ));
    assert!(!test.shows("tab-spinner"));
}

#[gpui::test]
fn a_large_favicon_is_shrunk_to_the_size_it_shows_at(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::FaviconChanged(
        tab,
        Some(crate::engine::Frame {
            width: 128,
            height: 128,
            device_pixel_ratio: 1.,
            bgra: vec![0xff; 128 * 128 * 4],
        }),
    ));
    let size = test.read(|browser, _| {
        let shown = browser.tabs.iter().find(|shown| shown.id == tab).unwrap();
        shown.favicon.as_ref().map(|favicon| favicon.size(0))
    });
    assert_eq!(
        size,
        Some(gpui::size(gpui::DevicePixels(32), gpui::DevicePixels(32)))
    );
}

#[gpui::test]
fn pinned_tabs_share_the_sidebar_s_width_evenly(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let tabs = test.tabs();
    for &tab in &tabs {
        test.update(|browser, _, cx| browser.set_tab_pinned(tab, true, cx));
    }
    let first = test.find(&format!("pinned-tab-{}", tabs[0])).unwrap();
    let second = test.find(&format!("pinned-tab-{}", tabs[1])).unwrap();
    let list_width = test.read(|browser, _| browser.sidebar.width) - 16.;

    assert_eq!(first.size.width, second.size.width);
    assert_eq!(first.top(), second.top(), "the two pinned tabs share a row");
    assert_eq!(
        second.right() - first.left(),
        gpui::px(list_width),
        "the pinned tabs fill the sidebar's width"
    );
}

#[gpui::test]
fn dragging_the_sidebar_s_edge_resizes_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let edge = test.find("sidebar-edge").unwrap().center();
    let to = edge + gpui::point(gpui::px(60.), gpui::px(0.));

    test.drag(edge, to);

    // The sidebar starts at the left side of the window, so its new width is where the pointer stopped.
    assert_eq!(
        test.read(|browser, _| browser.sidebar.width),
        f32::from(to.x).round()
    );
}

#[gpui::test]
fn a_click_on_a_notification_shows_its_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let [background, active] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    assert_eq!(test.active_tab(), active);

    test.send(EngineEvent::ShowTab(background));
    assert_eq!(test.active_tab(), background);
}

#[gpui::test]
fn hovering_a_tab_shows_its_preview_except_on_the_new_tab_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "about:newtab"]);
    let tabs = test.tabs();
    let (page, new_tab_page) = (tabs[0], tabs[1]);
    test.click(&format!("tab-{new_tab_page}"));

    test.hover(&format!("tab-{page}"));
    test.wait(std::time::Duration::from_secs(1));
    assert!(test.shows("tab-preview"));

    test.click(&format!("tab-{page}"));
    test.commands();
    test.hover(&format!("tab-{new_tab_page}"));
    test.wait(std::time::Duration::from_secs(1));
    assert!(!test.shows("tab-preview"));
    assert!(
        !test
            .commands()
            .contains(&Command::RequestPreview(new_tab_page))
    );
}

#[gpui::test]
fn an_extension_makes_a_tab_current(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let tabs = test.tabs();
    assert_eq!(test.active_tab(), tabs[1]);

    test.send(EngineEvent::ActivateTab(tabs[0]));
    assert_eq!(test.active_tab(), tabs[0]);
    assert!(
        test.commands().contains(&Command::SetTabActive {
            tab: tabs[0],
            active: true
        }),
        "the engine hears that the tab shows"
    );
}

#[gpui::test]
fn the_tab_that_an_extension_chose_follows_the_closed_tab(cx: &mut TestAppContext) {
    let urls = [
        "https://a.example",
        "https://b.example",
        "https://c.example",
        "https://d.example",
    ];
    let mut test = BrowserTest::new(cx, &urls);
    let tabs = test.tabs();
    let successor = |tab, successor| EngineEvent::TabSuccessor { tab, successor };
    test.send(successor(tabs[3], Some(tabs[0])));
    test.send(EngineEvent::TabClosed(tabs[3]));
    assert_eq!(test.active_tab(), tabs[0]);

    // The extension takes its choice back.
    test.send(successor(tabs[0], Some(tabs[2])));
    test.send(successor(tabs[0], None));
    test.send(EngineEvent::TabClosed(tabs[0]));
    assert_eq!(test.active_tab(), tabs[1]);

    // The chosen tab is in no window anymore.
    test.send(successor(tabs[1], Some(tabs[0])));
    test.send(EngineEvent::TabClosed(tabs[1]));
    assert_eq!(test.active_tab(), tabs[2]);
}

impl BrowserTest {
    fn location_bar_has_keyboard(&mut self) -> bool {
        self.update(|browser, window, cx| browser.location_bar.read(cx).is_focused(window, cx))
    }
}

#[gpui::test]
fn going_back_to_a_new_tab_page_gives_the_location_bar_the_keyboard(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let page = test.active_tab();
    test.keys("secondary-t");
    let new_tab = test.active_tab();
    assert!(test.location_bar_has_keyboard());

    test.click(&format!("tab-{page}"));
    assert!(!test.location_bar_has_keyboard());

    test.click(&format!("tab-{new_tab}"));
    assert!(test.location_bar_has_keyboard());

    test.keys("ctrl-tab");
    assert!(!test.location_bar_has_keyboard());
    test.keys("ctrl-tab");
    assert!(test.location_bar_has_keyboard());
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn f5_reloads(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.commands();
    test.keys("f5");
    assert!(test.commands().contains(&Command::Reload(tab)));
}

#[gpui::test]
fn a_key_fills_the_screen_and_leaves_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let key = if cfg!(target_os = "macos") {
        "ctrl-cmd-f"
    } else {
        "f11"
    };
    test.keys(key);
    assert!(test.cx.update(|window, _| window.is_fullscreen()));
    test.keys(key);
    assert!(!test.cx.update(|window, _| window.is_fullscreen()));
}

#[gpui::test]
fn a_tab_reloads_without_the_cache(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::LoadingChanged(tab, false));
    test.commands();
    test.keys("secondary-shift-r");
    assert_eq!(test.commands(), [Command::ReloadWithoutCache(tab)]);
    test.click_with("reload-button", MouseButton::Left, Modifiers::shift());
    assert_eq!(test.commands(), [Command::ReloadWithoutCache(tab)]);
}

#[gpui::test]
fn a_duplicated_tab_starts_as_a_copy_of_the_original(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let original = test.active_tab();
    test.commands();
    test.right_click(&format!("tab-{original}"));
    test.choose_menu_item("Duplicate");

    let copy = test.active_tab();
    assert_ne!(copy, original);
    let commands: Vec<Command> = test
        .commands()
        .into_iter()
        .filter(|command| matches!(command, Command::CopyTab { .. } | Command::CreateTab { .. }))
        .collect();
    assert_eq!(
        commands[0],
        Command::CopyTab {
            source: original,
            tab: copy
        }
    );
    assert!(
        matches!(&commands[1..], [Command::CreateTab { tab, .. }] if *tab == copy),
        "the engine knows what to copy before it opens the tab: {commands:?}"
    );
}
