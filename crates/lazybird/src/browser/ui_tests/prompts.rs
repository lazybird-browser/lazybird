use std::time::Duration;

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{
    AuthenticationRequest, Command, Dialog, DialogKind, DialogSpeaker, EngineEvent,
    ExternalUrlRequest, PageQuestion, PasskeyAnswer, PasskeyChoiceKind, PasskeyMessage,
    PasskeyPrompt, PasskeyStep, Permission, PermissionOutcome, PermissionPrompt, PinReason, QrCode,
    TabId,
};

fn passkey(tab: TabId, request: u64, step: PasskeyStep) -> EngineEvent {
    EngineEvent::PasskeyPrompt(
        tab,
        PasskeyPrompt {
            request,
            site: "example.com".into(),
            step,
        },
    )
}

fn passkey_answers(commands: Vec<Command>) -> Vec<(u64, PasskeyAnswer)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::AnswerPasskeyPrompt {
                request, answer, ..
            } => Some((request, answer)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn choosing_an_account_answers_with_its_index(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(passkey(
        tab,
        7,
        PasskeyStep::Choice {
            kind: PasskeyChoiceKind::AccountOrSecurityKey,
            options: vec![
                "one@example.com".into(),
                "two@example.com".into(),
                "Security key".into(),
            ],
        },
    ));
    assert!(test.shows("passkey-option-2"));

    test.wait(Duration::from_secs(1));
    test.click("passkey-option-1");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![(7, PasskeyAnswer::Choice(1))]
    );
    assert!(!test.shows("passkey-prompt"), "an answered step goes away");
}

#[gpui::test]
fn a_click_meant_for_the_page_does_not_choose_a_passkey(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let first = test.tabs()[0];
    let choice = |request| {
        passkey(
            first,
            request,
            PasskeyStep::Choice {
                kind: PasskeyChoiceKind::Account,
                options: vec!["one@example.com".into()],
            },
        )
    };
    test.send(choice(1));
    test.wait(Duration::from_secs(1));
    test.update(|browser, window, cx| browser.activate_tab(first, window, cx));
    test.click("passkey-option-0");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![],
        "the delay starts when the tab shows"
    );

    test.wait(Duration::from_secs(1));
    test.send(choice(2));
    test.click("passkey-option-0");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![],
        "each step has a delay of its own"
    );

    test.wait(Duration::from_secs(1));
    test.click("passkey-option-0");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![(2, PasskeyAnswer::Choice(0))]
    );
}

#[gpui::test]
fn no_passkey_for_the_site_says_so_and_answers_nothing(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(passkey(
        tab,
        1,
        PasskeyStep::Choice {
            kind: PasskeyChoiceKind::Account,
            options: Vec::new(),
        },
    ));
    assert!(!test.shows("passkey-option-0"));
    test.click("passkey-cancel");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![(1, PasskeyAnswer::Nothing)]
    );
}

#[gpui::test]
fn a_security_key_pin_needs_four_characters(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(passkey(
        tab,
        3,
        PasskeyStep::Pin(PinReason::SecurityKeyRequired),
    ));

    test.type_text("123");
    test.keys("enter");
    test.click("passkey-continue");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![],
        "a short PIN isn't sent"
    );

    test.type_text("4");
    test.keys("enter");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![(3, PasskeyAnswer::Pin("1234".into()))]
    );
}

#[gpui::test]
fn a_new_browser_pin_is_typed_twice(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(passkey(tab, 4, PasskeyStep::Pin(PinReason::NewBrowserPin)));

    test.type_text("secret");
    test.click("passkey-continue");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![],
        "the PIN isn't confirmed yet"
    );

    test.keys("tab");
    test.type_text("secreT");
    test.click("passkey-continue");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![],
        "the two PINs differ"
    );

    test.keys("backspace");
    test.type_text("t");
    test.click("passkey-continue");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![(4, PasskeyAnswer::Pin("secret".into()))]
    );
}

#[gpui::test]
fn escape_cancels_the_step(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(passkey(
        tab,
        5,
        PasskeyStep::Pin(PinReason::BrowserPinRequired),
    ));
    test.keys("escape");
    assert_eq!(
        passkey_answers(test.commands()),
        vec![(5, PasskeyAnswer::Nothing)]
    );
    assert!(!test.shows("passkey-prompt"));
}

#[gpui::test]
fn the_engine_takes_a_step_away_but_not_a_message(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let qr_code = QrCode {
        size: 21,
        modules: vec![true; 21 * 21],
    };
    test.send(passkey(
        tab,
        6,
        PasskeyStep::SecurityKey {
            creating: false,
            qr_code: Some(qr_code),
        },
    ));
    assert!(test.shows("passkey-prompt"));
    test.send(EngineEvent::PasskeyPromptDismissed(tab));
    assert!(!test.shows("passkey-prompt"));
    assert_eq!(
        passkey_answers(test.commands()),
        vec![],
        "a dismissed step has no answer"
    );

    test.send(passkey(
        tab,
        7,
        PasskeyStep::Message(PasskeyMessage::SecurityKeyPinBlocked),
    ));
    test.send(EngineEvent::PasskeyPromptDismissed(tab));
    assert!(
        test.shows("passkey-prompt"),
        "a message stays until the user closes it"
    );
}

#[gpui::test]
fn a_tab_shows_its_own_passkey_step(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let [background, active] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    test.send(passkey(
        background,
        1,
        PasskeyStep::Pin(PinReason::SecurityKeyRequired),
    ));
    assert!(!test.shows("passkey-prompt"), "the step waits for its tab");
    test.update(|browser, window, cx| browser.activate_tab(background, window, cx));
    assert!(test.shows("passkey-prompt"));
    test.update(|browser, window, cx| browser.activate_tab(active, window, cx));
    assert!(!test.shows("passkey-prompt"));
}

fn external_url(tab: TabId, request: u64) -> EngineEvent {
    EngineEvent::ExternalUrlConfirmation(
        tab,
        ExternalUrlRequest {
            request,
            url: "zoommtg://example.com/join".into(),
            initiator: Some("https://example.com".into()),
            application: Some("zoom.us".into()),
        },
    )
}

fn external_url_answers(commands: Vec<Command>) -> Vec<(u64, bool)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::AnswerExternalUrl {
                request, accepted, ..
            } => Some((request, accepted)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_link_to_another_application_asks_first(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();

    test.send(external_url(tab, 1));
    assert!(test.shows("page-dialog"));
    test.click("external-url-cancel");
    assert_eq!(external_url_answers(test.commands()), vec![(1, false)]);
    assert!(!test.shows("page-dialog"));

    test.send(external_url(tab, 2));
    test.wait(Duration::from_secs(1));
    test.click("external-url-open");
    assert_eq!(external_url_answers(test.commands()), vec![(2, true)]);
}

#[gpui::test]
fn a_click_meant_for_the_page_does_not_open_another_application(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let first = test.tabs()[0];
    test.send(external_url(first, 1));
    test.wait(Duration::from_secs(1));
    test.update(|browser, window, cx| browser.activate_tab(first, window, cx));
    test.click("external-url-open");
    test.wait(Duration::from_millis(400));
    test.click("external-url-open");
    assert_eq!(external_url_answers(test.commands()), vec![]);
    assert!(test.shows("page-dialog"));

    test.wait(Duration::from_millis(200));
    test.click("external-url-open");
    assert_eq!(external_url_answers(test.commands()), vec![(1, true)]);
}

#[gpui::test]
fn enter_does_not_open_another_application(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(external_url(tab, 1));
    test.keys("enter tab enter tab enter");
    assert_eq!(external_url_answers(test.commands()), vec![]);
    assert!(test.shows("page-dialog"));
    test.keys("escape");
    assert_eq!(external_url_answers(test.commands()), vec![(1, false)]);
}

#[gpui::test]
fn a_page_dialog_goes_before_another_application(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::Dialog(
        tab,
        Dialog {
            kind: DialogKind::Alert,
            speaker: DialogSpeaker::Page,
            message: "Hello".into(),
            default_text: String::new(),
        },
    ));
    test.send(external_url(tab, 1));
    assert_eq!(external_url_answers(test.commands()), vec![(1, false)]);
    assert!(test.shows("dialog-accept"), "the alert still shows");
}

#[gpui::test]
fn a_dialog_names_the_frame_that_asks(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    for (speaker, title) in [
        (DialogSpeaker::Page, "This page says"),
        (
            DialogSpeaker::Frame("https://ads.example".into()),
            "An embedded page at https://ads.example says",
        ),
        (DialogSpeaker::OpaqueOrigin, "This document says"),
    ] {
        test.send(EngineEvent::Dialog(
            tab,
            Dialog {
                kind: DialogKind::Prompt,
                speaker,
                message: "Your password?".into(),
                default_text: String::new(),
            },
        ));
        assert!(test.shows(&format!("dialog-title: {title}")), "{title}");
    }
}

fn authentication(tab: TabId, request: u64) -> EngineEvent {
    EngineEvent::Authentication(
        tab,
        AuthenticationRequest {
            request,
            origin: "https://example.com".into(),
            other_site: false,
            not_private: false,
        },
    )
}

type Credentials = Option<(String, String)>;

fn authentication_answers(commands: Vec<Command>) -> Vec<(u64, Credentials)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::AnswerAuthentication {
                request,
                credentials,
                ..
            } => Some((request, credentials)),
            _ => None,
        })
        .collect()
}

fn alert(tab: TabId) -> EngineEvent {
    EngineEvent::Dialog(
        tab,
        Dialog {
            kind: DialogKind::Alert,
            speaker: DialogSpeaker::Page,
            message: "Hello".into(),
            default_text: String::new(),
        },
    )
}

#[gpui::test]
fn tab_moves_through_the_fields_and_buttons_of_the_sign_in(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(authentication(tab, 1));
    test.type_text("alice");
    test.keys("tab");
    test.type_text("secret");
    // Cancel, Sign In, and the user name again.
    test.keys("tab tab tab");
    test.type_text("bob");
    test.keys("shift-tab enter");
    assert_eq!(
        authentication_answers(test.commands()),
        vec![(1, Some(("bob".into(), "secret".into())))]
    );

    test.send(authentication(tab, 2));
    test.type_text("alice");
    test.keys("tab tab enter");
    assert_eq!(
        authentication_answers(test.commands()),
        vec![(2, None)],
        "Enter presses Cancel, and does not sign in"
    );
    assert!(!test.shows("page-dialog"));
}

#[gpui::test]
fn signing_in_gives_the_user_name_and_password(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(authentication(tab, 1));
    assert!(test.shows("authentication-sign-in"));

    test.type_text("alice");
    test.click("authentication-password");
    test.type_text("secret");
    test.click("authentication-sign-in");
    assert_eq!(
        authentication_answers(test.commands()),
        vec![(1, Some(("alice".into(), "secret".into())))]
    );
    assert!(!test.shows("page-dialog"));

    test.send(authentication(tab, 2));
    test.type_text("bob");
    test.keys("enter");
    assert_eq!(
        authentication_answers(test.commands()),
        vec![(2, Some(("bob".into(), String::new())))]
    );
}

#[gpui::test]
fn cancelling_a_sign_in_gives_no_credentials(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(authentication(tab, 1));
    test.type_text("alice");
    test.click("authentication-cancel");
    assert_eq!(authentication_answers(test.commands()), vec![(1, None)]);

    test.send(authentication(tab, 2));
    test.keys("escape");
    assert_eq!(authentication_answers(test.commands()), vec![(2, None)]);
    assert!(!test.shows("page-dialog"));
}

#[gpui::test]
fn a_sign_in_the_engine_cancels_goes_away(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(authentication(tab, 1));
    test.send(EngineEvent::AuthenticationCancelled { tab, request: 1 });
    assert!(!test.shows("page-dialog"));
    assert_eq!(authentication_answers(test.commands()), vec![]);
}

#[gpui::test]
fn a_sign_in_waits_for_the_dialog_of_the_page(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(alert(tab));
    test.send(authentication(tab, 1));
    assert!(test.shows("dialog-accept"), "the alert still shows");
    assert!(!test.shows("authentication-sign-in"));

    test.click("dialog-accept");
    assert!(test.shows("authentication-sign-in"));
    assert_eq!(authentication_answers(test.commands()), vec![]);
}

#[gpui::test]
fn a_dialog_goes_away_with_the_frame_that_asked(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(alert(tab));
    test.send(authentication(tab, 1));
    test.send(EngineEvent::QuestionWithdrawn(tab, PageQuestion::Dialog));
    assert!(!test.shows("dialog-accept"));
    assert!(
        test.shows("authentication-sign-in"),
        "the sign-in that waited for the dialog shows"
    );
    // The sign-in comes from the network, not from the frame.
    test.send(EngineEvent::QuestionWithdrawn(tab, PageQuestion::Dialog));
    assert!(test.shows("authentication-sign-in"));
    assert!(
        !test
            .commands()
            .iter()
            .any(|command| matches!(command, Command::DialogClosed { .. }))
    );
}

#[gpui::test]
fn the_page_cannot_show_an_alert_over_a_sign_in(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(authentication(tab, 1));
    test.send(alert(tab));
    assert!(test.shows("authentication-sign-in"));
    assert!(test.commands().iter().any(|command| matches!(
        command,
        Command::DialogClosed {
            accepted: false,
            ..
        }
    )));
}

fn paste_answers(commands: Vec<Command>) -> Vec<(u64, bool)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::AnswerPaste {
                request, accepted, ..
            } => Some((request, accepted)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn the_paste_button_waits_a_moment_before_it_can_be_pressed(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::PasteConfirmation {
        tab,
        request: 1,
        position: (100., 100.),
    });

    test.click("paste-prompt-paste");
    assert_eq!(
        paste_answers(test.commands()),
        vec![],
        "the button is still disabled"
    );

    test.wait(Duration::from_secs(1));
    test.click("paste-prompt-paste");
    assert_eq!(paste_answers(test.commands()), vec![(1, true)]);
    assert!(!test.shows("paste-prompt"));
}

#[gpui::test]
fn the_page_can_stop_asking_to_paste(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(EngineEvent::PasteConfirmation {
        tab,
        request: 1,
        position: (100., 100.),
    });
    assert!(test.shows("paste-prompt"));
    test.send(EngineEvent::PasteConfirmationCancelled { tab, request: 1 });
    assert!(!test.shows("paste-prompt"));
    assert_eq!(paste_answers(test.commands()), vec![]);
}

fn permission(tab: TabId, request: u64, permission: Permission) -> EngineEvent {
    EngineEvent::PermissionPrompt(
        tab,
        PermissionPrompt {
            request,
            permission,
            requester: "example.com".into(),
            system_denied_notice: false,
            show_os_hint: false,
            devices: Vec::new(),
        },
    )
}

fn permission_answers(commands: Vec<Command>) -> Vec<(u64, PermissionOutcome)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::AnswerPermissionPrompt {
                request, outcome, ..
            } => Some((request, outcome)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_permission_prompt_answers_with_the_users_choice(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(permission(tab, 9, Permission::Camera));
    test.wait(Duration::from_secs(1));
    test.click("permission-allow-once");
    assert_eq!(
        permission_answers(test.commands()),
        vec![(9, PermissionOutcome::AllowOnce)]
    );
    assert!(!test.shows("permission-prompt"));
}

#[gpui::test]
fn a_double_click_answers_only_the_first_permission_prompt(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(permission(tab, 1, Permission::Geolocation));
    test.send(permission(tab, 2, Permission::Camera));
    test.wait(Duration::from_secs(1));

    test.click("permission-allow");
    test.click("permission-allow");
    assert_eq!(
        permission_answers(test.commands()),
        vec![(1, PermissionOutcome::AllowAlways)]
    );

    test.wait(Duration::from_secs(1));
    test.click("permission-allow");
    assert_eq!(
        permission_answers(test.commands()),
        vec![(2, PermissionOutcome::AllowAlways)]
    );
}

#[gpui::test]
fn a_press_on_a_withdrawn_permission_prompt_does_not_answer_the_next(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    test.send(permission(tab, 1, Permission::Geolocation));
    test.send(permission(tab, 2, Permission::Camera));
    test.wait(Duration::from_secs(1));

    let allow = test
        .find("permission-allow")
        .expect("the Allow button")
        .center();
    test.start_drag(allow, allow);
    test.send(EngineEvent::PermissionPromptCancelled { tab, request: 1 });
    // The user can hold the button down for longer than the next prompt ignores clicks.
    test.wait(Duration::from_secs(1));
    test.end_drag(allow);
    assert_eq!(permission_answers(test.commands()), vec![]);
    assert!(test.shows("permission-prompt"), "the next prompt waits");
}

#[gpui::test]
fn a_permission_prompt_ignores_clicks_just_after_its_tab_shows(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let first = test.tabs()[0];
    test.send(permission(first, 1, Permission::Camera));
    test.wait(Duration::from_secs(1));
    test.update(|browser, window, cx| browser.activate_tab(first, window, cx));
    test.click("permission-allow");
    assert_eq!(permission_answers(test.commands()), vec![]);

    test.wait(Duration::from_secs(1));
    test.click("permission-allow");
    assert_eq!(
        permission_answers(test.commands()),
        vec![(1, PermissionOutcome::AllowAlways)]
    );
}

#[gpui::test]
fn a_press_on_a_passkey_step_does_not_answer_the_next_step(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let tab = test.active_tab();
    let accounts = || PasskeyStep::Choice {
        kind: PasskeyChoiceKind::AccountOrSecurityKey,
        options: vec!["one@example.com".into(), "Security key".into()],
    };
    test.send(passkey(tab, 1, accounts()));
    let option = test
        .find("passkey-option-0")
        .expect("the first account")
        .center();
    test.start_drag(option, option);
    test.send(passkey(tab, 2, accounts()));
    test.end_drag(option);
    assert_eq!(passkey_answers(test.commands()), vec![]);
}
