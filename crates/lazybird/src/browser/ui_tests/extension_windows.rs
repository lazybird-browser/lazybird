use gpui::{TestAppContext, WindowHandle};

use super::BrowserTest;
use crate::{
    browser::{Browser, Privacy, WindowContents},
    engine::{
        ClosedSession, ClosedSessionContents, ClosedSessionKind, Command, EngineEvent,
        ReopenedSession, TabId, TabMove, TabOfClosedWindow, WindowChange, WindowId, WindowRequest,
        WindowRequestKind,
    },
    hub::Hub,
};

impl BrowserTest {
    fn request(&mut self, id: u64, kind: WindowRequestKind) {
        self.send(EngineEvent::WindowRequest(WindowRequest { id, kind }));
    }

    pub(super) fn window_id(&mut self) -> WindowId {
        self.read(|browser, _| browser.window_id)
    }

    pub(super) fn windows(&mut self) -> Vec<(WindowId, WindowHandle<Browser>)> {
        self.cx.cx.read(|cx| {
            let hub = Hub::global(cx);
            hub.window_ids()
                .into_iter()
                .filter_map(|id| Some((id, hub.window(id)?)))
                .collect()
        })
    }

    pub(super) fn tabs_of(&mut self, window: WindowId) -> Vec<TabId> {
        let (_, handle) = self
            .windows()
            .into_iter()
            .find(|(id, _)| *id == window)
            .expect("the window is open");
        self.cx.cx.read(|cx| {
            let browser = handle.read(cx).expect("the window is open");
            browser.tabs.iter().map(|tab| tab.id).collect()
        })
    }

    pub(super) fn active_tab_of(&mut self, window: WindowId) -> Option<TabId> {
        let (_, handle) = self
            .windows()
            .into_iter()
            .find(|(id, _)| *id == window)
            .expect("the window is open");
        self.cx
            .cx
            .read(|cx| handle.read(cx).expect("the window is open").active_tab)
    }

    /// Opens another window with a loaded tab for the URL, and returns the window.
    pub(super) fn open_other_window(&mut self, url: &str, privacy: Privacy) -> WindowId {
        let before: Vec<WindowId> = self.windows().into_iter().map(|(id, _)| id).collect();
        let urls = vec![url.to_owned()];
        self.cx
            .cx
            .update(|cx| Hub::open_window_with_privacy(WindowContents::Urls(urls), privacy, cx));
        self.cx.run_until_parked_with_frame();
        let window = self
            .windows()
            .into_iter()
            .map(|(id, _)| id)
            .find(|id| !before.contains(id))
            .expect("the window opened");
        for tab in self.tabs_of(window) {
            self.load(tab, url, "Other");
        }
        self.commands();
        window
    }
}

type Answer = (u64, Result<Option<WindowId>, String>);

fn answers(commands: &[Command]) -> Vec<Answer> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::WindowRequestDone { request, result } => Some((*request, result.clone())),
            _ => None,
        })
        .collect()
}

/// The position of the last report of the window in the commands.
fn last_report_of(commands: &[Command], window: WindowId) -> Option<usize> {
    commands.iter().rposition(
        |command| matches!(command, Command::ReportWindow { window: reported, .. } if *reported == window),
    )
}

fn answer_position(commands: &[Command], request: u64) -> usize {
    commands
        .iter()
        .position(|command| matches!(command, Command::WindowRequestDone { request: answered, .. } if *answered == request))
        .expect("the request is answered")
}

#[gpui::test]
fn an_extension_moves_a_tab_within_the_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://example.com",
            "https://example.org",
            "https://example.net",
        ],
    );
    let window = test.window_id();
    let [first, second, third] = test.tabs()[..] else {
        panic!("three tabs opened");
    };
    test.request(
        1,
        WindowRequestKind::MoveTabs(vec![TabMove {
            tab: third,
            window,
            index: 0,
        }]),
    );
    assert_eq!(test.tabs(), [third, first, second]);
    let commands = test.commands();
    assert_eq!(answers(&commands), [(1, Ok(None))]);
    let report = last_report_of(&commands, window).expect("the window reports the move");
    assert!(
        report < answer_position(&commands, 1),
        "the answer comes after the report: {commands:#?}"
    );
    assert!(matches!(
        &commands[report],
        Command::ReportWindow { report, .. } if report.moved_tab == Some(third)
    ));
}

#[gpui::test]
fn an_unpinned_tab_stays_after_the_pinned_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let window = test.window_id();
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    test.request(
        1,
        WindowRequestKind::SetTabPinned {
            tab: first,
            pinned: true,
        },
    );
    test.request(
        2,
        WindowRequestKind::MoveTabs(vec![TabMove {
            tab: second,
            window,
            index: 0,
        }]),
    );
    assert_eq!(test.tabs(), [first, second]);
    assert!(test.read(|browser, _| browser.tab_is_pinned(first)));
    assert_eq!(answers(&test.commands()), [(1, Ok(None)), (2, Ok(None))]);
}

#[gpui::test]
fn a_tab_that_lands_inside_a_group_joins_it(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://example.com",
            "https://example.org",
            "https://example.net",
            "https://example.edu",
        ],
    );
    let window = test.window_id();
    let [first, second, third, fourth] = test.tabs()[..] else {
        panic!("four tabs opened");
    };
    let group = test.update(|browser, _, _| {
        let group = browser.create_group();
        for tab in [first, second] {
            browser.tab_mut(tab).expect("the tab is open").group = Some(group);
        }
        group
    });
    let group_of = |test: &mut BrowserTest, tab| {
        test.read(|browser, _| browser.tabs[browser.tab_index(tab).expect("open")].group)
    };
    test.request(
        1,
        WindowRequestKind::MoveTabs(vec![TabMove {
            tab: third,
            window,
            index: 1,
        }]),
    );
    assert_eq!(test.tabs(), [first, third, second, fourth]);
    assert_eq!(group_of(&mut test, third), Some(group));

    // At the edge of its group, a tab stays in it. Past another tab, it leaves the group.
    test.request(
        2,
        WindowRequestKind::MoveTabs(vec![TabMove {
            tab: second,
            window,
            index: 0,
        }]),
    );
    assert_eq!(group_of(&mut test, second), Some(group));
    test.request(
        3,
        WindowRequestKind::MoveTabs(vec![TabMove {
            tab: first,
            window,
            index: 3,
        }]),
    );
    assert_eq!(test.tabs(), [second, third, fourth, first]);
    assert_eq!(group_of(&mut test, first), None);
}

#[gpui::test]
fn an_extension_moves_a_tab_to_another_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let window = test.window_id();
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    let other = test.open_other_window("https://example.net", Privacy::Normal);
    let [other_tab] = test.tabs_of(other)[..] else {
        panic!("the other window has one tab");
    };
    test.request(
        1,
        WindowRequestKind::MoveTabs(vec![TabMove {
            tab: second,
            window: other,
            index: 0,
        }]),
    );
    assert_eq!(test.tabs(), [first]);
    assert_eq!(test.active_tab(), first);
    assert_eq!(test.tabs_of(other), [second, other_tab]);
    assert_eq!(
        test.active_tab_of(other),
        Some(other_tab),
        "as in other browsers, the moved tab does not show"
    );
    let commands = test.commands();
    assert!(commands.contains(&Command::MoveTabToWindow {
        tab: second,
        window: other
    }));
    let answer = answer_position(&commands, 1);
    for reported in [window, other] {
        assert!(
            last_report_of(&commands, reported).is_some_and(|report| report < answer),
            "window {reported} reports before the answer: {commands:#?}"
        );
    }
}

#[gpui::test]
fn a_request_that_cannot_be_done_moves_nothing(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let window = test.window_id();
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    let private = test.open_other_window("https://example.net", Privacy::Private);
    test.request(
        1,
        WindowRequestKind::MoveTabs(vec![
            TabMove {
                tab: second,
                window,
                index: 0,
            },
            TabMove {
                tab: first,
                window: private,
                index: 0,
            },
        ]),
    );
    assert_eq!(test.tabs(), [first, second]);
    assert_eq!(
        answers(&test.commands()),
        [(
            1,
            Err("Cannot move non-private tabs to private window".into())
        )]
    );
}

#[gpui::test]
fn an_extension_opens_a_window_with_a_tab_of_another(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let [first, second] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    test.request(
        1,
        WindowRequestKind::OpenWindow {
            tab: Some(second),
            urls: Vec::new(),
            change: WindowChange::default(),
            private: false,
            allow_scripts_to_close: false,
        },
    );
    assert_eq!(test.tabs(), [first]);
    let windows = test.windows();
    let [_, (opened, _)] = windows[..] else {
        panic!("a window opened");
    };
    assert_eq!(test.tabs_of(opened), [second]);
    let commands = test.commands();
    assert_eq!(answers(&commands), [(1, Ok(Some(opened)))]);
    assert!(
        last_report_of(&commands, opened)
            .is_some_and(|report| report < answer_position(&commands, 1)),
        "extensions can see the window before the answer: {commands:#?}"
    );
}

#[gpui::test]
fn a_window_that_gives_its_only_tab_to_a_new_window_closes(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let window = test.window_id();
    let tab = test.active_tab();
    test.request(
        1,
        WindowRequestKind::OpenWindow {
            tab: Some(tab),
            urls: Vec::new(),
            change: WindowChange::default(),
            private: false,
            allow_scripts_to_close: true,
        },
    );
    let windows = test.windows();
    let [(opened, _)] = windows[..] else {
        panic!("one window is open: {windows:?}");
    };
    assert_ne!(opened, window);
    assert_eq!(test.tabs_of(opened), [tab]);
    let commands = test.commands();
    assert!(!commands.contains(&Command::AllowScriptsToClose(tab)));
    assert_eq!(answers(&commands), [(1, Ok(Some(opened)))]);
}

#[gpui::test]
fn an_extension_opens_a_window_with_pages(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    test.request(
        1,
        WindowRequestKind::OpenWindow {
            tab: None,
            urls: vec!["https://example.org/".into(), "https://example.net/".into()],
            change: WindowChange {
                width: Some(700),
                height: Some(500),
                title_preface: Some("[Work] ".into()),
                ..Default::default()
            },
            private: false,
            allow_scripts_to_close: true,
        },
    );
    let windows = test.windows();
    let [_, (opened, _)] = windows[..] else {
        panic!("a window opened");
    };
    let commands = test.commands();
    let pages: Vec<&str> = commands
        .iter()
        .filter_map(|command| match command {
            Command::CreateTab { window, text, .. } if *window == opened => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(pages, ["https://example.org/", "https://example.net/"]);
    let closable: Vec<TabId> = commands
        .iter()
        .filter_map(|command| match command {
            Command::AllowScriptsToClose(tab) => Some(*tab),
            _ => None,
        })
        .collect();
    assert_eq!(closable, test.tabs_of(opened));
    let report = commands
        .iter()
        .find_map(|command| match command {
            Command::ReportWindow { window, report } if *window == opened => Some(report),
            _ => None,
        })
        .expect("the window reports");
    assert_eq!((report.bounds.2, report.bounds.3), (700, 500));
    assert_eq!(report.title_preface, "[Work] ");
    assert_eq!(answers(&commands), [(1, Ok(Some(opened)))]);
}

#[gpui::test]
fn an_extension_puts_text_before_the_title_of_a_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let (window, tab) = (test.window_id(), test.active_tab());
    test.load(tab, "https://example.com", "Example");
    test.commands();
    let change = |title_preface: Option<&str>| WindowRequestKind::ChangeWindow {
        window,
        change: WindowChange {
            title_preface: title_preface.map(Into::into),
            ..Default::default()
        },
        draw_attention: false,
    };
    test.request(1, change(Some("[Work] ")));
    assert_eq!(test.window_title().as_deref(), Some("[Work] Example"));
    let commands = test.commands();
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::ReportWindow { report, .. } if report.title_preface == "[Work] "
    )));
    assert!(last_report_of(&commands, window) < Some(answer_position(&commands, 1)));

    // A change of something else keeps the text, and an empty text takes it away.
    test.request(2, change(None));
    assert_eq!(test.window_title().as_deref(), Some("[Work] Example"));
    test.request(3, change(Some("")));
    assert_eq!(test.window_title().as_deref(), Some("Example"));
}

#[gpui::test]
fn an_extension_closes_a_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com"]);
    let other = test.open_other_window("https://example.net", Privacy::Normal);
    let [other_tab] = test.tabs_of(other)[..] else {
        panic!("the other window has one tab");
    };
    test.request(1, WindowRequestKind::RemoveWindow(other));
    assert_eq!(test.windows().len(), 1);
    let commands = test.commands();
    assert!(commands.contains(&Command::CloseTab {
        tab: other_tab,
        history: crate::engine::ClosedTabHistory::Keep
    }));
    let closing = commands
        .iter()
        .position(|command| {
            matches!(command, Command::ReportWindow { window, report } if *window == other && report.closing)
        })
        .expect("the window reports that it closes");
    assert!(closing < answer_position(&commands, 1));
    assert_eq!(answers(&commands), [(1, Ok(None))]);
}

#[gpui::test]
fn an_extension_shows_a_tab(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://example.com", "https://example.org"]);
    let [first, _] = test.tabs()[..] else {
        panic!("two tabs opened");
    };
    test.request(1, WindowRequestKind::ActivateTab(first));
    assert_eq!(test.active_tab(), first);
    test.request(2, WindowRequestKind::ActivateTab(12345));
    assert_eq!(
        answers(&test.commands()),
        [(1, Ok(None)), (2, Err("The tab is gone".into()))]
    );
}

fn last_closed_sessions(commands: &[Command]) -> Vec<ClosedSession> {
    commands
        .iter()
        .rev()
        .find_map(|command| match command {
            Command::SetClosedSessions(sessions) => Some(sessions.clone()),
            _ => None,
        })
        .expect("the engine hears of the closed tabs and windows")
}

#[gpui::test]
fn an_extension_sees_reopens_and_forgets_closed_tabs(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(
        cx,
        &[
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ],
    );
    let own = test.windows()[0].0;
    let tabs = test.tabs();
    test.commands();
    for tab in &tabs[..2] {
        test.right_click(&format!("tab-{tab}"));
        test.choose_menu_item("Close Tab");
    }
    let closed = last_closed_sessions(&test.commands());
    let [second, first] = &closed[..] else {
        panic!("two tabs closed: {closed:?}");
    };
    assert_ne!(first.id, second.id);
    let closed_first_tab = |url: &str, tab| ClosedSessionContents::Tab {
        tab: Some(tab),
        url: url.into(),
        window: own,
        index: 0,
        pinned: false,
    };
    assert_eq!(
        first.contents,
        closed_first_tab("https://a.example", tabs[0])
    );
    assert_eq!(
        second.contents,
        closed_first_tab("https://b.example", tabs[1])
    );

    test.send(EngineEvent::ReopenClosedSession {
        request: 1,
        session: Some(first.id),
    });
    let reopened = test.active_tab();
    assert_eq!(test.tabs(), [reopened, tabs[2]]);
    let commands = test.commands();
    let position = |wanted: &dyn Fn(&Command) -> bool| commands.iter().position(wanted);
    let created =
        position(&|command| matches!(command, Command::CreateTab { tab, .. } if *tab == reopened));
    let answered = position(&|command| {
        *command
            == Command::ClosedSessionReopened {
                request: 1,
                reopened: Some(ReopenedSession::Tab(reopened)),
            }
    });
    assert!(created.is_some() && created < answered, "{commands:?}");
    assert_eq!(
        last_closed_sessions(&commands),
        std::slice::from_ref(second)
    );

    test.send(EngineEvent::ReopenClosedSession {
        request: 2,
        session: Some(first.id),
    });
    assert!(test.commands().contains(&Command::ClosedSessionReopened {
        request: 2,
        reopened: None
    }));

    // The tab closed in this window, so it is in no window that is gone, and it is no window.
    for (request, kind, forgotten) in [
        (3, ClosedSessionKind::Tab { window: None }, false),
        (4, ClosedSessionKind::Window, false),
        (5, ClosedSessionKind::Tab { window: Some(own) }, true),
        (6, ClosedSessionKind::Tab { window: Some(own) }, false),
    ] {
        test.send(EngineEvent::ForgetClosedSession {
            request,
            session: second.id,
            kind,
        });
        let commands = test.commands();
        assert!(
            commands.contains(&Command::ClosedSessionForgotten { request, forgotten }),
            "{commands:?}"
        );
        assert_eq!(
            commands.contains(&Command::ForgetClosedTabHistory(tabs[1])),
            forgotten
        );
        if forgotten {
            assert_eq!(last_closed_sessions(&commands), []);
        }
    }
}

#[gpui::test]
fn an_extension_sees_and_reopens_a_closed_window(cx: &mut TestAppContext) {
    let mut test = BrowserTest::new(cx, &["https://a.example"]);
    let own = test.windows()[0].0;
    let other = test.open_other_window("https://b.example", Privacy::Normal);
    let tab = test.tabs_of(other)[0];
    test.commands();
    test.request(1, WindowRequestKind::RemoveWindow(other));
    let closed = last_closed_sessions(&test.commands());
    let [window] = &closed[..] else {
        panic!("one window closed: {closed:?}");
    };
    assert_eq!(
        window.contents,
        ClosedSessionContents::Window {
            maximized: false,
            tabs: vec![TabOfClosedWindow {
                tab: Some(tab),
                url: "https://b.example".into(),
                pinned: false,
                active: true,
            }],
        }
    );

    test.send(EngineEvent::ReopenClosedSession {
        request: 2,
        session: None,
    });
    let reopened = test
        .windows()
        .into_iter()
        .map(|(id, _)| id)
        .find(|id| *id != own)
        .expect("the window reopened");
    let commands = test.commands();
    let restored = commands.iter().position(|command| {
        *command
            == Command::RestoreClosedWindow {
                closed_window: other,
                window: reopened,
            }
    });
    let reported = commands.iter().position(
        |command| matches!(command, Command::ReportWindow { window, .. } if *window == reopened),
    );
    let answered = commands.iter().position(|command| {
        *command
            == Command::ClosedSessionReopened {
                request: 2,
                reopened: Some(ReopenedSession::Window(reopened)),
            }
    });
    assert!(
        reported.is_some() && reported < restored && restored < answered,
        "{commands:?}"
    );
    assert_eq!(last_closed_sessions(&commands), []);

    test.request(3, WindowRequestKind::RemoveWindow(reopened));
    let commands = test.commands();
    assert!(!commands.contains(&Command::ForgetClosedWindow(reopened)));
    let session = last_closed_sessions(&commands)[0].id;
    test.send(EngineEvent::ForgetClosedSession {
        request: 4,
        session,
        kind: ClosedSessionKind::Window,
    });
    assert!(
        test.commands()
            .contains(&Command::ForgetClosedWindow(reopened))
    );
}
