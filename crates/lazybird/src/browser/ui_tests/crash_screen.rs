use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{
    AuthenticationRequest, Command, Dialog, DialogKind, DialogSpeaker, EngineEvent,
    ExternalUrlRequest, PageCrash, PasskeyAnswer, PasskeyPrompt, PasskeyStep, TabId,
};

fn crashed(tab: TabId) -> EngineEvent {
    EngineEvent::PageCrashChanged(tab, Some(PageCrash::Crashed))
}

fn screen(tab: TabId) -> String {
    format!("crash-screen-{tab}")
}

fn reloads(commands: Vec<Command>) -> Vec<TabId> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::Reload(tab) => Some(tab),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_crashed_page_can_be_reloaded(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.frame(tab, 800, 600);
    test.send(crashed(tab));
    assert!(test.shows(&screen(tab)));
    test.commands();

    test.click(&format!("reload-crashed-{tab}"));
    assert_eq!(reloads(test.commands()), [tab]);
    assert!(
        test.shows(&screen(tab)),
        "the screen stays until the page is back"
    );

    test.send(EngineEvent::PageCrashChanged(tab, None));
    assert!(!test.shows(&screen(tab)));
}

#[gpui::test]
fn the_keyboard_reloads_a_crashed_page_and_types_nothing_in_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.frame(tab, 800, 600);
    test.click("page-area");
    test.keys("a");
    assert!(
        test.commands()
            .iter()
            .any(|command| matches!(command, Command::KeyEvent { .. })),
        "the page has the keyboard"
    );

    test.send(crashed(tab));
    test.keys("a enter");
    let commands = test.commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::KeyEvent { .. }))
    );
    assert_eq!(reloads(commands), [tab]);
}

#[gpui::test]
fn only_the_crashed_tab_shows_the_screen(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example", "https://b.example"]);
    let [a, b] = test.tabs()[..] else {
        panic!("two tabs are open");
    };
    test.send(crashed(a));
    assert!(!test.shows(&screen(a)) && !test.shows(&screen(b)));

    test.keys("secondary-\\");
    assert!(test.shows("split"));
    assert!(test.shows(&screen(a)));
    assert!(!test.shows(&screen(b)));
    test.commands();
    test.click(&format!("reload-crashed-{a}"));
    assert_eq!(reloads(test.commands()), [a]);
}

#[gpui::test]
fn what_the_page_asked_goes_away_with_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::Dialog(
        tab,
        Dialog {
            kind: DialogKind::Confirm,
            speaker: DialogSpeaker::Page,
            message: "Sure?".into(),
            default_text: String::new(),
        },
    ));
    test.send(EngineEvent::PasskeyPrompt(
        tab,
        PasskeyPrompt {
            request: 7,
            site: "example.com".into(),
            step: PasskeyStep::SecurityKey {
                creating: false,
                qr_code: None,
            },
        },
    ));
    test.commands();

    test.send(crashed(tab));
    assert!(test.read(|browser, _| browser.active_tab().unwrap().dialog.is_none()));
    assert!(!test.shows("passkey-prompt"));
    let commands = test.commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::DialogClosed { .. })),
        "the page that replaced the crashed one asked nothing"
    );
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::AnswerPasskeyPrompt {
            request: 7,
            answer: PasskeyAnswer::Nothing,
            ..
        }
    )));
}

#[gpui::test]
fn a_question_of_the_engine_is_answered(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::ExternalUrlConfirmation(
        tab,
        ExternalUrlRequest {
            request: 3,
            url: "mailto:a@example.com".into(),
            initiator: None,
            application: None,
        },
    ));
    test.commands();
    test.send(crashed(tab));
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::AnswerExternalUrl {
            request: 3,
            accepted: false,
            ..
        }
    )));
}

#[gpui::test]
fn a_sign_in_stays_when_the_page_crashes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::Authentication(
        tab,
        AuthenticationRequest {
            request: 9,
            origin: "https://example.com".into(),
            other_site: false,
            not_private: false,
        },
    ));
    test.send(crashed(tab));
    assert!(test.read(|browser, _| browser.active_tab().unwrap().dialog.is_some()));
}
