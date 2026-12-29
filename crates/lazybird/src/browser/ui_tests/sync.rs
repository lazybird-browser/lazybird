use std::{sync::Arc, time::Duration};

use gpui::TestAppContext;
use serde_json::json;

use super::BrowserTest;
use crate::{
    engine::{Command, EngineEvent},
    hub::Hub,
    sync::{
        SyncClient, SyncState,
        code::{Address, SyncCode},
        history::{HistoryChanges, VisitedPage},
        server::{Account, SyncServer as _, test_support::FakeServer},
    },
};

const A: &str = "https://a.example/";
const B: &str = "https://b.example/";

/// The engine's side of a sync: the bookmarks and the history that it keeps.
#[derive(Default)]
struct FakeEngine {
    bookmarks: String,
    history: Vec<VisitedPage>,
}

impl FakeEngine {
    fn urls(&self) -> Vec<&str> {
        let mut urls: Vec<_> = self.history.iter().map(|page| page.url.as_str()).collect();
        urls.sort();
        urls
    }

    fn visit(&mut self, url: &str, visited: i64) {
        self.history.push(VisitedPage {
            url: url.into(),
            title: "Page".into(),
            visited,
        });
    }

    fn apply(&mut self, changes: HistoryChanges) {
        self.history.retain(|page| {
            !changes.removed.contains(&page.url)
                && !changes
                    .cleared
                    .iter()
                    .any(|range| (range.since..=range.until).contains(&page.visited))
        });
        for page in changes.visited {
            self.history.retain(|other| other.url != page.url);
            self.history.push(page);
        }
    }

    /// Does what the browser asked for, until it asks for nothing more.
    fn answer(&mut self, test: &mut BrowserTest) {
        loop {
            let mut answered = false;
            for command in test.commands() {
                match command {
                    Command::QueryHistory { query, visited } => {
                        let pages = self
                            .history
                            .iter()
                            .filter(|page| (visited.since..=visited.until).contains(&page.visited))
                            .cloned()
                            .collect();
                        test.send(EngineEvent::HistoryPages { query, pages });
                    }
                    Command::ApplySyncedHistory(changes) => self.apply(changes),
                    Command::ApplySyncedBookmarks { expected, items } => {
                        assert_eq!(expected, self.bookmarks);
                        self.bookmarks = items;
                        test.send(EngineEvent::BookmarksToSync(self.bookmarks.clone()));
                    }
                    _ => continue,
                }
                answered = true;
            }
            if !answered {
                break;
            }
        }
    }

    fn set_bookmarks(&mut self, ids: &[&str], test: &mut BrowserTest) {
        let items: Vec<_> = ids
            .iter()
            .map(|id| {
                json!({ "id": id, "dateAdded": 1, "title": id, "type": "bookmark", "url": format!("https://{id}.example/") })
            })
            .collect();
        self.bookmarks = json!(items).to_string();
        test.send(EngineEvent::BookmarksToSync(self.bookmarks.clone()));
    }

    fn bookmark_ids(&self) -> Vec<String> {
        let items: Vec<serde_json::Value> = serde_json::from_str(&self.bookmarks).unwrap();
        let ids = items.iter().map(|item| item["id"].as_str().unwrap());
        ids.map(str::to_owned).collect()
    }
}

pub(super) struct Machine {
    pub test: BrowserTest,
    engine: FakeEngine,
}

impl Machine {
    /// Each machine needs an app of its own.
    pub fn new(cx: &mut TestAppContext, server: &Arc<FakeServer>, bookmarks: &[&str]) -> Self {
        let mut test = BrowserTest::new(cx, &[A]);
        let server = server.clone();
        test.update(|_, _, cx| SyncClient::set_server_for_test(server, cx));
        let mut engine = FakeEngine::default();
        engine.set_bookmarks(bookmarks, &mut test);
        Self { test, engine }
    }

    pub fn connect(&mut self, address: &str) {
        self.test
            .update(|browser, window, cx| browser.show_sync(&super::super::ShowSync, window, cx));
        self.test.type_text(address);
        self.test.click("sync-connect");
        self.engine.answer(&mut self.test);
    }

    pub fn sync(&mut self) {
        self.test.update(|_, _, cx| SyncClient::start(cx));
        self.engine.answer(&mut self.test);
    }

    /// The button can be below the visible part of the dialog.
    pub fn disconnect(&mut self) {
        let dialog = self.test.find("sync-dialog").expect("the dialog shows");
        self.test.scroll(dialog.center(), -2000.);
        self.test.click("sync-disconnect");
        self.test.click("sync-disconnect-confirm");
        assert_eq!(self.code(), None);
    }

    fn delete_data(&mut self) {
        let dialog = self.test.find("sync-dialog").expect("the dialog shows");
        self.test.scroll(dialog.center(), -2000.);
        self.test.click("sync-delete");
        self.test.click("sync-delete-confirm");
    }

    pub fn wait(&mut self, seconds: u64) {
        self.test.wait(Duration::from_secs(seconds));
        self.engine.answer(&mut self.test);
    }

    fn state(&mut self) -> SyncState {
        self.test.read(|_, cx| SyncClient::state(cx).clone())
    }

    pub fn code(&mut self) -> Option<SyncCode> {
        self.test.read(|_, cx| SyncClient::code(cx).cloned())
    }

    fn remove(&mut self, url: &str) {
        self.engine.history.retain(|page| page.url != url);
        self.test.send(EngineEvent::HistoryRemoved {
            urls: vec![url.into()],
            cleared_since: None,
        });
    }
}

/// Some time ago, in milliseconds since 1970.
fn minutes_ago(minutes: u64) -> i64 {
    let time = std::time::SystemTime::now() - Duration::from_secs(minutes * 60);
    time.duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[gpui::test]
fn two_machines_get_each_others_bookmarks_and_history(
    first: &mut TestAppContext,
    second: &mut TestAppContext,
) {
    let server = Arc::new(FakeServer::default());
    let mut first = Machine::new(first, &server, &["a"]);
    first.engine.visit(A, minutes_ago(20));
    first.connect("sync.example.com");
    assert_eq!(first.state(), SyncState::Idle);
    assert!(first.test.shows("sync-status: Last synced just now"));
    first.test.click("sync-copy");
    let code = first.code().unwrap().to_string();
    assert_eq!(first.test.copied_text(), Some(code.clone()));

    let mut second = Machine::new(second, &server, &["b"]);
    second.engine.visit(B, minutes_ago(10));
    second.connect(&code);
    assert_eq!(second.engine.bookmark_ids(), ["b", "a"]);
    assert_eq!(second.engine.urls(), [A, B]);

    first.sync();
    assert_eq!(first.engine.bookmark_ids(), ["b", "a"]);
    assert_eq!(first.engine.urls(), [A, B]);

    // Both removals reach the first machine by themselves.
    second.engine.set_bookmarks(&["a"], &mut second.test);
    second.remove(A);
    second.wait(6);
    first.wait(5 * 60 + 1);
    assert_eq!(first.engine.bookmark_ids(), ["a"]);
    assert_eq!(first.engine.urls(), [B]);
}

#[gpui::test]
fn a_cleared_history_is_cleared_on_the_other_machine_and_the_server(
    first: &mut TestAppContext,
    second: &mut TestAppContext,
) {
    let server = Arc::new(FakeServer::default());
    let mut first = Machine::new(first, &server, &[]);
    first.engine.visit(A, minutes_ago(20));
    first.connect("sync.example.com");
    let code = first.code().unwrap();
    let mut second = Machine::new(second, &server, &[]);
    second.connect(&code.to_string());
    // The first machine does not know this visit when it clears.
    second.engine.visit(B, minutes_ago(0) - 30_000);

    first.engine.history.clear();
    first.test.send(EngineEvent::HistoryRemoved {
        urls: vec![A.into()],
        cleared_since: Some(0),
    });
    first.wait(6);
    second.sync();
    assert_eq!(second.engine.urls(), Vec::<&str>::new());

    let account = Account {
        server: code.server().into(),
        token: code.keys().token,
    };
    let left = server.pull(&account, 0).unwrap().records;
    let page = code.keys().page_id(A);
    assert!(!left.iter().any(|record| record.id == page), "{left:?}");
}

#[gpui::test]
fn deleted_data_stays_deleted_until_the_user_connects_again(
    first: &mut TestAppContext,
    second: &mut TestAppContext,
) {
    let server = Arc::new(FakeServer::default());
    let mut first = Machine::new(first, &server, &["a"]);
    first.connect("sync.example.com");
    let old = first.code().unwrap();
    let mut second = Machine::new(second, &server, &[]);
    second.connect(&old.to_string());

    // The data is still there, so the machine stays connected.
    *server.offline.lock() = true;
    first.delete_data();
    assert!(first.test.shows("sync-failed"));
    assert_eq!(first.code(), Some(old.clone()));

    *server.offline.lock() = false;
    first.sync();
    first.delete_data();
    assert!(first.test.shows("sync-address"));
    assert_eq!((first.code(), server.account_count()), (None, 0));
    first.wait(10 * 60);
    second.sync();
    assert_eq!(second.state(), SyncState::NeedsCode);
    assert!(second.test.notice().is_some());
    assert_eq!(server.account_count(), 0);
    assert_eq!(first.engine.bookmark_ids(), ["a"]);
    assert_eq!(second.engine.bookmark_ids(), ["a"]);

    // The field still has the URL of the server.
    first.test.keys("enter");
    first.engine.answer(&mut first.test);
    let new = first.code().unwrap();
    assert_ne!(new, old);
    second.connect(&new.to_string());
    assert_eq!(second.state(), SyncState::Idle);
    assert_eq!(second.engine.bookmark_ids(), ["a"]);
}

#[gpui::test]
fn the_dialog_says_why_it_cannot_connect(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &[]);
    machine.connect("not a server");
    assert!(machine.test.shows("sync-error"));

    // A code never makes an account, or a machine would bring back the one that the user deleted.
    let Ok(Address::Server(url)) = Address::parse("sync.example.com") else {
        panic!("the address is a server");
    };
    machine.connect(&SyncCode::generate(url).to_string());
    assert!(machine.test.shows("sync-error"));
    assert_eq!((machine.code(), server.account_count()), (None, 0));

    *server.signups_closed.lock() = true;
    machine.connect("sync.example.com");
    assert!(machine.test.shows("sync-error"));
    machine.test.keys("escape");
    assert!(!machine.test.shows("sync-dialog"));
}

#[gpui::test]
fn a_sync_that_fails_runs_again_with_the_removals(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.engine.visit(A, minutes_ago(20));
    machine.connect("sync.example.com");
    *server.offline.lock() = true;
    machine.remove(A);
    machine.wait(6);
    assert!(matches!(machine.state(), SyncState::Failed(_)));

    *server.offline.lock() = false;
    let code = machine.code().unwrap();
    let account = Account {
        server: code.server().into(),
        token: code.keys().token,
    };
    let before = server.pull(&account, 0).unwrap().cursor;
    machine.wait(5 * 60 + 1);
    assert_eq!(machine.state(), SyncState::Idle);
    assert_eq!(server.pull(&account, 0).unwrap().cursor, before + 1);
    // Nothing changed since, so the next sync pushes nothing.
    machine.wait(5 * 60 + 1);
    assert_eq!(server.pull(&account, 0).unwrap().cursor, before + 1);
}

#[gpui::test]
fn a_bookmark_added_during_a_sync_stays(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    machine.test.update(|_, _, cx| SyncClient::start(cx));
    machine.engine.set_bookmarks(&["a", "b"], &mut machine.test);
    machine.engine.answer(&mut machine.test);
    machine.wait(6);
    machine.sync();
    assert_eq!(machine.engine.bookmark_ids(), ["a", "b"]);
    assert_eq!(machine.state(), SyncState::Idle);
}

#[gpui::test]
fn a_machine_that_is_not_connected_asks_the_engine_nothing(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    machine.disconnect();
    machine.remove(A);
    machine.test.wait(Duration::from_secs(600));
    let asked = machine
        .test
        .commands()
        .into_iter()
        .any(|command| matches!(command, Command::QueryHistory { .. }));
    assert!(!asked);
    machine
        .test
        .read(|_, cx| assert!(Hub::global(cx).is_running()));
}

#[gpui::test]
fn the_keyboard_follows_the_dialog(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    let code = machine.code();
    machine.disconnect();
    // The field has the URL of the server without the code, so Enter connects to a new account.
    machine.test.keys("enter");
    machine.engine.answer(&mut machine.test);
    assert!(machine.code().is_some_and(|new| Some(new) != code));
    assert_eq!(server.account_count(), 2);
    assert!(machine.test.shows("sync-dialog"));
    machine.test.keys("escape");
    assert!(!machine.test.shows("sync-dialog"));
}

#[gpui::test]
fn the_dialog_counts_what_syncs(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &[]);
    machine.engine.bookmarks = json!([
        { "id": "a", "type": "bookmark", "url": A },
        { "id": "folder", "type": "folder", "children": [{ "id": "b", "type": "bookmark", "url": B }] },
    ])
    .to_string();
    let bookmarks = machine.engine.bookmarks.clone();
    machine.test.send(EngineEvent::BookmarksToSync(bookmarks));
    machine.engine.visit(A, minutes_ago(20));
    machine.connect("sync.example.com");
    assert!(machine.test.shows("sync-count: 2 bookmarks"));
    assert!(machine.test.shows("sync-count: 1 history item"));

    // Without the dialog, no sync reads the whole history to count it.
    machine.test.keys("escape");
    machine.engine.visit(B, minutes_ago(10));
    machine.sync();
    assert_eq!(machine.test.read(|_, cx| SyncClient::page_count(cx)), None);

    // The dialog opens after the sync that runs asked for no pages.
    machine.test.update(|_, _, cx| SyncClient::start(cx));
    let query = machine
        .test
        .commands()
        .into_iter()
        .find_map(|command| match command {
            Command::QueryHistory { query, .. } => Some(query),
            _ => None,
        })
        .expect("the sync asks for the new visits");
    let pages = Vec::new();
    machine
        .test
        .send(EngineEvent::HistoryPages { query, pages });
    machine
        .test
        .update(|browser, window, cx| browser.show_sync(&super::super::ShowSync, window, cx));
    machine.engine.answer(&mut machine.test);
    machine.wait(6);
    assert!(machine.test.shows("sync-count: 2 history items"));
}

#[gpui::test]
fn the_dialog_shows_whether_the_server_answers(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    assert!(machine.test.shows("sync-connected"));

    *server.offline.lock() = true;
    machine.sync();
    assert!(machine.test.shows("sync-failed"));
    assert!(machine.test.shows("sync-error"));
    // The user still sees how old the synced data is.
    assert!(machine.test.shows("sync-status: Last synced just now"));

    *server.offline.lock() = false;
    machine.sync();
    assert!(machine.test.shows("sync-connected"));
    machine.test.click("sync-close");
    assert!(!machine.test.shows("sync-dialog"));
}

#[gpui::test]
fn the_data_cannot_be_deleted_while_the_server_is_unreachable(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    assert!(!machine.test.shows("sync-delete-unreachable"));

    *server.offline.lock() = true;
    machine.sync();
    let dialog = machine.test.find("sync-dialog").unwrap();
    machine.test.scroll(dialog.center(), -2000.);
    assert!(machine.test.shows("sync-delete-unreachable"));
    machine.test.click("sync-delete");
    assert!(!machine.test.shows("sync-delete-confirm"));

    // The button does not blink while the next sync runs.
    *server.offline.lock() = false;
    machine.test.update(|_, _, cx| SyncClient::start(cx));
    assert_eq!(machine.state(), SyncState::Busy);
    assert!(machine.test.shows("sync-delete-unreachable"));
    machine.engine.answer(&mut machine.test);
    assert!(!machine.test.shows("sync-delete-unreachable"));
    machine.delete_data();
    assert_eq!((machine.code(), server.account_count()), (None, 0));
}

#[gpui::test]
fn the_dialog_fits_the_smallest_window(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    let window = gpui::size(gpui::px(640.), gpui::px(400.));
    machine.test.resize(window);
    let dialog = machine.test.find("sync-dialog").unwrap();
    assert!(dialog.bottom() < window.height);

    // The last button shows once the user scrolls to it.
    machine.delete_data();
    assert_eq!(machine.code(), None);
}

#[gpui::test]
fn a_new_connection_offers_its_code_to_copy_again(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    assert!(machine.test.shows("sync-copy: Copy sync key"));
    machine.test.click("sync-copy");
    assert!(machine.test.shows("sync-copy: Copied"));
    machine.disconnect();
    machine.test.keys("enter");
    machine.engine.answer(&mut machine.test);
    assert!(machine.test.shows("sync-copy: Copy sync key"));
}

#[gpui::test]
fn the_link_to_more_information_opens_a_tab_without_the_dialog(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine
        .test
        .update(|browser, window, cx| browser.show_sync(&super::super::ShowSync, window, cx));
    machine.test.click("sync-more-info");
    assert_eq!(
        machine.test.opened_tabs(),
        ["https://lazybirdbrowser.com/sync"]
    );
    assert!(!machine.test.shows("sync-dialog"));
}

#[gpui::test]
fn a_canceled_question_changes_nothing(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    let code = machine.code();
    for action in ["sync-disconnect", "sync-delete"] {
        let dialog = machine.test.find("sync-dialog").unwrap();
        machine.test.scroll(dialog.center(), -2000.);
        machine.test.click(action);
        assert_eq!(machine.code(), code, "{action} asks first");
        machine.test.click(&format!("{action}-cancel"));
        assert!(machine.test.shows("sync-close"));
    }
    assert_eq!((machine.code(), server.account_count()), (code, 1));
}

#[gpui::test]
fn the_text_of_the_dialog_can_be_copied(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    let test = &mut machine.test;
    let status = "Last synced just now";
    let bounds = test.find(&format!("sync-status: {status}")).unwrap();
    let from = gpui::point(bounds.left() + gpui::px(1.), bounds.center().y);
    let to = gpui::point(bounds.right() + gpui::px(4.), bounds.center().y);
    test.drag(from, to);
    test.keys("secondary-c");
    assert_eq!(test.copied_text().as_deref(), Some(status));

    // A selection goes across several texts.
    let bookmarks = test.find("sync-count: 1 bookmark").unwrap();
    test.drag(
        from,
        bookmarks.bottom_right() - gpui::point(gpui::px(1.), gpui::px(2.)),
    );
    test.keys("secondary-c");
    assert_eq!(
        test.copied_text().as_deref(),
        Some("Last synced just now\nCurrently syncing:\n1 bookmark")
    );

    // A press on a button does not select, and still works.
    test.click("sync-copy");
    assert!(test.shows("sync-copy: Copied"));
}

#[gpui::test]
fn the_copy_button_offers_the_code_again_after_a_moment(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    machine.test.click("sync-copy");
    machine.wait(2);
    assert!(machine.test.shows("sync-copy: Copied"));
    // Another copy starts the time again.
    machine.test.click("sync-copy");
    machine.wait(2);
    assert!(machine.test.shows("sync-copy: Copied"));
    machine.wait(2);
    assert!(machine.test.shows("sync-copy: Copy sync key"));
}

#[gpui::test]
fn the_browser_menu_shows_how_the_sync_goes(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    // A server that was never connected is no problem of the sync.
    machine.connect("not a server");
    machine.test.keys("escape");
    assert!(!machine.test.shows("app-menu-problem"));

    machine.connect("sync.example.com");
    machine.test.keys("escape");
    machine.test.click("app-menu-button");
    assert!(machine.test.shows("sync-menu-time: just now"));
    machine.test.click("app-menu-button");

    *server.offline.lock() = true;
    machine.sync();
    assert!(machine.test.shows("app-menu-problem"));
    machine.test.click("app-menu-button");
    assert!(machine.test.shows("sync-menu-problem"));
    machine.test.click("app-menu-button");

    // The warning stays while the next sync runs, until one succeeds.
    *server.offline.lock() = false;
    machine.test.update(|_, _, cx| SyncClient::start(cx));
    assert_eq!(machine.state(), SyncState::Busy);
    assert!(machine.test.shows("app-menu-problem"));
    machine.engine.answer(&mut machine.test);
    assert!(!machine.test.shows("app-menu-problem"));

    machine.test.click("app-menu-button");
    machine.test.choose_menu_item("Lazybird Sync");
    assert!(machine.test.shows("sync-dialog"));
}

#[gpui::test]
fn the_menu_button_warns_until_the_user_opens_the_dialog(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    machine.test.keys("escape");
    *server.offline.lock() = true;
    machine.sync();
    assert!(machine.test.shows("app-menu-problem"));

    machine.test.click("app-menu-button");
    machine.test.choose_menu_item("Lazybird Sync");
    machine.engine.answer(&mut machine.test);
    assert!(!machine.test.shows("app-menu-problem"));
    machine.test.keys("escape");
    // The next sync fails too, and that is nothing new.
    machine.wait(5 * 60 + 1);
    assert!(matches!(machine.state(), SyncState::Failed(_)));
    assert!(!machine.test.shows("app-menu-problem"));
    machine.test.click("app-menu-button");
    assert!(machine.test.shows("sync-menu-problem"));
    machine.test.click("app-menu-button");

    *server.offline.lock() = false;
    machine.sync();
    *server.offline.lock() = true;
    machine.sync();
    assert!(machine.test.shows("app-menu-problem"));
}

#[gpui::test]
fn the_field_shows_no_sync_code_after_disconnecting(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    let code = machine.code().unwrap();
    machine.disconnect();
    machine.test.keys("escape");
    // A machine that connected with a code typed it into the field.
    machine.connect(&code.to_string());
    machine.disconnect();
    machine.test.keys("secondary-a secondary-c");
    let copied = machine.test.copied_text();
    assert_eq!(copied.as_deref(), Some("https://sync.example.com"));
}

#[gpui::test]
fn the_question_to_disconnect_offers_the_sync_code(cx: &mut TestAppContext) {
    let server = Arc::new(FakeServer::default());
    let mut machine = Machine::new(cx, &server, &["a"]);
    machine.connect("sync.example.com");
    let code = machine.code().unwrap().to_string();
    let dialog = machine.test.find("sync-dialog").unwrap();
    machine.test.scroll(dialog.center(), -2000.);
    machine.test.click("sync-disconnect");
    assert!(machine.test.shows("sync-copy: Copy sync key"));
    machine.test.click("sync-copy");
    assert!(machine.test.shows("sync-copy: Copied"));
    assert_eq!(machine.test.copied_text(), Some(code));
    machine.test.click("sync-disconnect-confirm");
    assert_eq!(machine.code(), None);
}
