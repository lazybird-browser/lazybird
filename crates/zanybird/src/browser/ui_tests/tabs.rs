//! What tabs show of their pages, and what the user does to them.

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, TabId, TabIndicators};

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

    // A muted tab keeps its speaker after the sound stops, as that is where it is unmuted.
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
