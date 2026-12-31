use gpui::TestAppContext;

use super::BrowserTest;
use crate::{
    browser::{Privacy, WindowContents},
    engine::{Command, EngineEvent, TabId, TabSettings},
    hub::Hub,
    session::{Session, SessionGroup, SessionTab, SessionWindow},
};

fn tab(url: &str, history_key: u64) -> SessionTab {
    SessionTab {
        url: url.into(),
        title: format!("Title of {url}"),
        history_key: Some(history_key),
        ..Default::default()
    }
}

fn pinned(url: &str, history_key: u64) -> SessionTab {
    SessionTab {
        pinned: true,
        ..tab(url, history_key)
    }
}

fn window(tabs: Vec<SessionTab>, active: usize) -> SessionWindow {
    SessionWindow {
        tabs,
        groups: Vec::new(),
        active: Some(active),
        engine_window: None,
    }
}

/// The browser starts with the session of the last time. The engine is not ready yet.
fn starting(cx: &mut TestAppContext, session: Option<Session>, urls: &[&str]) -> BrowserTest {
    let urls = urls.iter().map(|url| url.to_string()).collect();
    BrowserTest::starting(cx, WindowContents::Startup, Privacy::Normal, |cx| {
        Hub::set_startup_for_test(session, urls, cx)
    })
}

/// The engine sends the settings before it is ready.
fn start(
    cx: &mut TestAppContext,
    session: Option<Session>,
    urls: &[&str],
    restore: bool,
) -> BrowserTest {
    let mut test = starting(cx, session, urls);
    test.change_tab_settings(|settings| settings.restore_previous_session = restore);
    test.send(EngineEvent::Ready(Ok(())));
    test
}

fn created_tabs(commands: &[Command]) -> Vec<(TabId, String)> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::CreateTab { tab, text, .. } => Some((*tab, text.clone())),
            _ => None,
        })
        .collect()
}

impl BrowserTest {
    fn urls(&mut self) -> Vec<String> {
        self.read(|browser, _| browser.tabs.iter().map(|tab| tab.url.to_string()).collect())
    }

    fn active_url(&mut self) -> String {
        self.read(|browser, _| {
            browser
                .active_tab()
                .expect("a tab is active")
                .url
                .to_string()
        })
    }

    fn urls_of_other_windows(&mut self) -> Vec<Vec<String>> {
        let own = self.window_id();
        let windows = self.windows();
        self.cx.cx.read(|cx| {
            windows
                .into_iter()
                .filter(|(id, _)| *id != own)
                .map(|(_, handle)| {
                    let browser = handle.read(cx).expect("the window is open");
                    browser.tabs.iter().map(|tab| tab.url.to_string()).collect()
                })
                .collect()
        })
    }
}

#[gpui::test]
fn every_window_comes_back_and_the_last_one_is_in_front(cx: &mut TestAppContext) {
    let session = Session {
        windows: vec![
            window(
                vec![tab("https://a.example/", 1), tab("https://b.example/", 2)],
                0,
            ),
            window(
                vec![
                    tab("https://c.example/", 3),
                    tab("https://d.example/", 4),
                    tab("https://e.example/", 5),
                ],
                1,
            ),
        ],
    };
    let mut test = start(cx, Some(session), &[], true);

    assert_eq!(
        test.urls(),
        [
            "https://c.example/",
            "https://d.example/",
            "https://e.example/"
        ]
    );
    assert_eq!(test.active_url(), "https://d.example/");
    assert_eq!(
        test.urls_of_other_windows(),
        [["https://a.example/", "https://b.example/"]]
    );

    let commands = test.commands();
    let mut loaded: Vec<String> = created_tabs(&commands)
        .into_iter()
        .map(|(_, url)| url)
        .collect();
    loaded.sort();
    assert_eq!(
        loaded,
        ["https://a.example/", "https://d.example/"],
        "only the active tab of each window loads"
    );
    let kept: Vec<Vec<u64>> = commands
        .iter()
        .filter_map(|command| match command {
            Command::KeepTabHistories(keys) => Some(keys.clone()),
            _ => None,
        })
        .collect();
    let [kept] = &kept[..] else {
        panic!("the engine hears once which histories to keep: {kept:?}");
    };
    let mut kept = kept.clone();
    kept.sort();
    assert_eq!(kept, [1, 2, 3, 4, 5]);
}

#[gpui::test]
fn a_restored_tab_loads_when_the_user_shows_it(cx: &mut TestAppContext) {
    let session = Session {
        windows: vec![window(
            vec![tab("https://a.example/", 1), tab("https://b.example/", 2)],
            0,
        )],
    };
    let mut test = start(cx, Some(session), &[], true);
    let second = test.tabs()[1];
    let title = test.read(|browser, _| browser.tabs[1].title.to_string());
    assert_eq!(title, "Title of https://b.example/");
    test.commands();

    test.click(&format!("tab-{second}"));
    let commands = test.commands();
    assert_eq!(
        created_tabs(&commands),
        [(second, "https://b.example/".to_owned())]
    );
}

#[gpui::test]
fn groups_and_pinned_tabs_come_back(cx: &mut TestAppContext) {
    let grouped = |url, key| SessionTab {
        group: Some(9),
        ..tab(url, key)
    };
    let session = Session {
        windows: vec![SessionWindow {
            tabs: vec![
                pinned("https://mail.example/", 1),
                grouped("https://a.example/", 2),
                grouped("https://b.example/", 3),
                tab("https://c.example/", 4),
            ],
            groups: vec![SessionGroup {
                id: 9,
                name: "Work".into(),
                color: "Green".into(),
                collapsed: true,
            }],
            active: Some(3),
            engine_window: None,
        }],
    };
    let mut test = start(cx, Some(session.clone()), &[], true);

    let restored = test
        .read(|browser, _| browser.session_window())
        .expect("the window has a session");
    let [group] = &restored.groups[..] else {
        panic!("one group came back: {:?}", restored.groups);
    };
    assert_eq!(
        (&*group.name, &*group.color, group.collapsed),
        ("Work", "Green", true)
    );
    let groups: Vec<bool> = restored
        .tabs
        .iter()
        .map(|tab| tab.group == Some(group.id))
        .collect();
    assert_eq!(groups, [false, true, true, false]);
    let pins: Vec<bool> = restored.tabs.iter().map(|tab| tab.pinned).collect();
    assert_eq!(pins, [true, false, false, false]);
    let keys: Vec<Option<u64>> = restored.tabs.iter().map(|tab| tab.history_key).collect();
    assert_eq!(keys, [Some(1), Some(2), Some(3), Some(4)]);
    assert_eq!(restored.active, Some(3));
}

#[gpui::test]
fn without_the_setting_only_pinned_tabs_come_back(cx: &mut TestAppContext) {
    let session = Session {
        windows: vec![
            window(
                vec![
                    pinned("https://mail.example/", 1),
                    tab("https://a.example/", 2),
                ],
                1,
            ),
            window(
                vec![
                    pinned("https://chat.example/", 3),
                    tab("https://b.example/", 4),
                ],
                1,
            ),
        ],
    };
    let mut test = start(cx, Some(session), &[], false);
    assert_eq!(
        test.urls(),
        [
            "https://mail.example/",
            "https://chat.example/",
            "about:newtab"
        ]
    );
    assert_eq!(test.active_url(), "about:newtab");
    assert_eq!(test.windows().len(), 1);
    assert!(
        test.commands()
            .contains(&Command::KeepTabHistories(vec![1, 3])),
        "the engine forgets the histories of the tabs that stay closed"
    );
}

#[gpui::test]
fn a_restored_window_of_only_pinned_tabs_gets_a_new_tab(cx: &mut TestAppContext) {
    let session = Session {
        windows: vec![window(vec![pinned("https://mail.example/", 1)], 0)],
    };
    let mut test = start(cx, Some(session), &[], true);
    assert_eq!(test.urls(), ["https://mail.example/", "about:newtab"]);
    assert_eq!(test.active_url(), "about:newtab");
}

#[gpui::test]
fn a_first_start_opens_the_new_tab_page(cx: &mut TestAppContext) {
    for session in [None, Some(Session::default())] {
        let mut test = start(cx, session, &[], true);
        assert_eq!(test.urls(), ["about:newtab"]);
    }
}

#[gpui::test]
fn the_urls_of_the_command_line_open_after_the_restored_tabs(cx: &mut TestAppContext) {
    let session = Session {
        windows: vec![window(
            vec![tab("https://a.example/", 1), tab("https://b.example/", 2)],
            0,
        )],
    };
    let mut test = start(
        cx,
        Some(session),
        &["https://new.example/", "https://newer.example/"],
        true,
    );
    assert_eq!(
        test.urls(),
        [
            "https://a.example/",
            "https://b.example/",
            "https://new.example/",
            "https://newer.example/"
        ]
    );
    assert_eq!(test.active_url(), "https://newer.example/");
}

/// As when a click on a link in another application starts the browser.
#[gpui::test]
fn urls_that_come_before_the_engine_is_ready_join_the_restored_tabs(cx: &mut TestAppContext) {
    let session = Session {
        windows: vec![window(vec![tab("https://a.example/", 1)], 0)],
    };
    let mut test = starting(cx, Some(session), &[]);
    test.change_tab_settings(|settings| settings.restore_previous_session = true);
    test.open_urls(&["https://link.example/"]);
    assert!(test.tabs().is_empty());

    test.send(EngineEvent::Ready(Ok(())));
    assert_eq!(test.urls(), ["https://a.example/", "https://link.example/"]);
    assert_eq!(test.active_url(), "https://link.example/");
}

#[gpui::test]
fn a_new_profile_gets_the_tab_defaults_only_once(cx: &mut TestAppContext) {
    let session = Session {
        windows: vec![window(vec![tab("https://a.example/", 1)], 0)],
    };
    let mut test = starting(cx, Some(session), &[]);
    let settings = test.read(|browser, _| browser.tab_settings);
    assert!(!settings.restore_previous_session);
    test.commands();
    let ladybirds = TabSettings {
        vertical_tabs: false,
        ..settings
    };
    test.send(EngineEvent::TabSettings(ladybirds));
    let commands = test.commands();
    assert!(
        matches!(&commands[..], [Command::SetTabSettings(settings)]
            if settings.vertical_tabs && settings.restore_previous_session),
        "{commands:?}"
    );
    test.send(EngineEvent::Ready(Ok(())));
    assert_eq!(test.urls(), ["https://a.example/"]);
    test.commands();

    test.send(EngineEvent::TabSettings(ladybirds));
    assert!(
        !test
            .commands()
            .iter()
            .any(|command| matches!(command, Command::SetTabSettings(_)))
    );
    assert!(!test.read(|browser, _| browser.tab_settings.vertical_tabs));
}
