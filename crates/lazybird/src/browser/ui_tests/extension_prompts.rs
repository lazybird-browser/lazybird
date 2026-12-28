use std::{path::PathBuf, time::Duration};

use gpui::TestAppContext;

use super::BrowserTest;
use crate::engine::{Command, EngineEvent, ExtensionPrompt, ExtensionPromptKind};

/// A way to answer the prompt.
type Answer = fn(&mut BrowserTest);

fn prompt(kind: ExtensionPromptKind, request: u64) -> EngineEvent {
    EngineEvent::ExtensionPrompt(ExtensionPrompt {
        kind,
        request,
        title: "Add Bird Watcher?".into(),
        subtitle: Some("Version 1.0".into()),
        intro: "It can:".into(),
        lines: vec![(true, "Sites".into()), (false, "Read example.com".into())],
        notice: Some("This extension is not signed.".into()),
        accept_label: "Add".into(),
    })
}

fn answers(commands: Vec<Command>) -> Vec<(ExtensionPromptKind, u64, bool)> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::AnswerExtensionPrompt {
                kind,
                request,
                accepted,
            } => Some((kind, request, accepted)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn the_prompt_answers_with_its_buttons_and_keys(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    for kind in [
        ExtensionPromptKind::Install,
        ExtensionPromptKind::Permissions,
    ] {
        let ways: [(&str, Answer, bool); 3] = [
            (
                "the accept button",
                |test| {
                    test.wait(Duration::from_secs(1));
                    test.click("extension-accept")
                },
                true,
            ),
            (
                "the cancel button",
                |test| test.click("extension-cancel"),
                false,
            ),
            ("escape", |test| test.keys("escape"), false),
        ];
        for (request, (way, answer, accepted)) in ways.into_iter().enumerate() {
            let request = request as u64;
            test.send(prompt(kind, request));
            assert!(test.shows("extension-prompt"));
            assert_eq!(answers(test.commands()), []);
            answer(&mut test);
            assert_eq!(
                answers(test.commands()),
                [(kind, request, accepted)],
                "{way}"
            );
            assert!(!test.shows("extension-prompt"));
            assert!(
                test.update(|browser, window, _| browser.page_focus.is_focused(window)),
                "the page has the keyboard again after {way}"
            );
        }
    }
}

#[gpui::test]
fn a_new_prompt_declines_the_one_before(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(prompt(ExtensionPromptKind::Install, 1));
    test.send(prompt(ExtensionPromptKind::Permissions, 2));
    assert_eq!(
        answers(test.commands()),
        [(ExtensionPromptKind::Install, 1, false)]
    );
    test.wait(Duration::from_secs(1));
    test.click("extension-accept");
    assert_eq!(
        answers(test.commands()),
        [(ExtensionPromptKind::Permissions, 2, true)]
    );
}

#[gpui::test]
fn input_meant_for_the_page_does_not_accept_the_prompt(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(prompt(ExtensionPromptKind::Permissions, 1));
    test.keys("enter");
    test.wait(Duration::from_millis(400));
    test.click("extension-accept");
    assert_eq!(answers(test.commands()), []);

    test.wait(Duration::from_millis(200));
    test.keys("enter");
    assert_eq!(answers(test.commands()), []);
    test.click("extension-accept");
    assert_eq!(
        answers(test.commands()),
        [(ExtensionPromptKind::Permissions, 1, true)]
    );
}

#[gpui::test]
fn the_file_that_the_user_chooses_is_installed(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let installed = |commands: Vec<Command>| -> Vec<PathBuf> {
        commands
            .into_iter()
            .filter_map(|command| match command {
                Command::InstallExtension(path) => Some(path),
                _ => None,
            })
            .collect()
    };
    test.send(EngineEvent::ChooseExtensionFile);
    test.choose_files(None);
    assert!(installed(test.commands()).is_empty());

    test.send(EngineEvent::ChooseExtensionFile);
    test.choose_files(Some(&["/tmp/bird.xpi"]));
    assert_eq!(installed(test.commands()), [PathBuf::from("/tmp/bird.xpi")]);
}

#[gpui::test]
fn a_withdrawn_prompt_closes_without_an_answer(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(prompt(ExtensionPromptKind::Permissions, 1));
    test.send(EngineEvent::ExtensionPermissionPromptWithdrawn(1));
    assert!(!test.shows("extension-prompt"));
    assert_eq!(answers(test.commands()), []);
    assert!(
        test.update(|browser, window, _| browser.page_focus.is_focused(window)),
        "the page has the keyboard again"
    );
}

#[gpui::test]
fn only_the_withdrawn_prompt_closes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.send(prompt(ExtensionPromptKind::Permissions, 2));
    test.send(EngineEvent::ExtensionPermissionPromptWithdrawn(1));
    assert!(test.shows("extension-prompt"));

    test.send(prompt(ExtensionPromptKind::Install, 1));
    test.send(EngineEvent::ExtensionPermissionPromptWithdrawn(1));
    assert!(
        test.shows("extension-prompt"),
        "an install has the same ID as the permissions"
    );
}
