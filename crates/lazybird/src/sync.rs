//! Syncs the bookmarks, the history and the open tabs with the user's other machines, through a Lazybird Sync server that the user
//! runs. The server gets only encrypted records: `code.rs` has the keys. It takes a push only from a machine that pulled
//! every change before it, so all merging happens here.

pub mod bookmarks;
pub mod code;
pub mod history;
pub mod machines;
pub mod server;

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures::channel::oneshot;
use gpui::{App, AppContext as _, AsyncApp, BorrowAppContext as _, Global, Task};
use serde::{Deserialize, Serialize};

use crate::{
    browser::Browser,
    engine::{Engine, EngineEvent},
    hub::Hub,
    profile::{load_json, profile_directory, save_json},
    system_info::computer_name,
};
use bookmarks::SyncedBookmark;
use code::{Address, SyncCode};
use history::{HistoryRecord, Reconciliation, Removals, TimeRange, VisitedPage};
use machines::{Machine, Machines, new_machine_id};
use server::{
    Account, BOOKMARKS, HISTORY, HttpServer, MAX_RECORDS, Record, ServerError, SyncServer, TABS,
};

/// How often the browser asks for the changes of other machines.
const SYNC_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// More changes can follow the first.
const CHANGE_DELAY: Duration = Duration::from_secs(5);
/// The engine records a visit before the page has its title. So the latest visits wait for the next sync.
const TITLE_DELAY: i64 = 10_000;
const MAX_ATTEMPTS: usize = 3;
/// The ID of the record that holds all bookmarks.
const BOOKMARKS_ID: &str = "bookmarks";

/// `lazybird-sync.json` in the profile.
#[derive(Clone, Serialize, Deserialize)]
struct SavedSync {
    code: SyncCode,
    /// The last change of the server that this machine has.
    #[serde(default)]
    cursor: i64,
    /// Later visits did not sync yet. 0 before the first sync.
    #[serde(default)]
    history_since: i64,
    /// The bookmarks at the last sync, which tell an added bookmark from one that another machine removed.
    #[serde(default)]
    bookmarks: Option<Vec<SyncedBookmark>>,
    #[serde(default)]
    removals: Removals,
    #[serde(default = "new_machine_id")]
    machine_id: String,
    /// `None` uses the name that the machine has in its system.
    #[serde(default)]
    machine_name: Option<String>,
    /// The tabs of all machines at the last sync, also of this one.
    #[serde(default)]
    machines: Machines,
    #[serde(default)]
    last_synced: Option<i64>,
    /// The pages in the synced history, if the last sync counted them.
    #[serde(skip)]
    page_count: Option<usize>,
}

impl SavedSync {
    fn new(code: SyncCode) -> Self {
        Self {
            code,
            cursor: 0,
            history_since: 0,
            bookmarks: None,
            removals: Removals::default(),
            machine_id: new_machine_id(),
            machine_name: None,
            machines: Machines::new(),
            last_synced: None,
            page_count: None,
        }
    }
}

fn account_of(code: &SyncCode) -> Account {
    Account {
        server: code.server().to_owned(),
        token: code.keys().token,
    }
}

#[derive(Clone)]
struct LocalBookmarks {
    /// As the engine sent them. The engine compares them to notice a change in the meantime.
    json: String,
    items: Vec<SyncedBookmark>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SyncState {
    Idle,
    Busy,
    Failed(String),
    /// The account is gone, because the user deleted the synced data on another machine.
    NeedsCode,
}

pub struct SyncClient {
    server: Arc<dyn SyncServer>,
    /// A test has none, and saves nothing.
    path: Option<PathBuf>,
    saved: Option<SavedSync>,
    /// The name that the machine has in its system.
    system_name: String,
    state: SyncState,
    /// The last sync failed. Unlike `state`, this stays while the next one runs, so that a warning does not blink.
    last_failed: bool,
    /// The last sync failed because the server did not answer. It stays while the next one runs, as `last_failed` does.
    server_unreachable: bool,
    /// The user looked at the dialog since the syncs began to fail.
    problem_was_seen: bool,
    engine_is_ready: bool,
    bookmarks: Option<LocalBookmarks>,
    /// The bookmarks that a sync gives the engine now.
    applied_bookmarks: Option<Vec<SyncedBookmark>>,
    history_queries: HashMap<u64, oneshot::Sender<Vec<VisitedPage>>>,
    next_history_query: u64,
    /// Something changed during a sync.
    syncs_again: bool,
    timer: Option<Task<()>>,
}

impl Global for SyncClient {}

/// In milliseconds since 1970.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as i64)
}

impl SyncClient {
    /// With `persist`, the profile keeps the connection.
    pub fn init(persist: bool, cx: &mut App) {
        let path = profile_directory()
            .ok()
            .filter(|_| persist)
            .map(|profile| profile.join("lazybird-sync.json"));
        cx.set_global(Self {
            server: Arc::new(HttpServer::new()),
            saved: path.as_deref().and_then(load_json),
            path,
            system_name: persist
                .then(computer_name)
                .flatten()
                .unwrap_or_else(|| "Unnamed Device".into()),
            state: SyncState::Idle,
            last_failed: false,
            server_unreachable: false,
            problem_was_seen: false,
            engine_is_ready: false,
            bookmarks: None,
            applied_bookmarks: None,
            history_queries: HashMap::new(),
            next_history_query: 1,
            syncs_again: false,
            timer: None,
        });
    }

    #[cfg(test)]
    pub fn set_server_for_test(server: Arc<dyn SyncServer>, cx: &mut App) {
        cx.global_mut::<Self>().server = server;
    }

    pub fn state(cx: &App) -> &SyncState {
        &cx.global::<Self>().state
    }

    /// Whether the user should look at the sync. An address that does not connect is no problem of the sync.
    pub fn has_problem(cx: &App) -> bool {
        let this = cx.global::<Self>();
        this.saved.is_some() && this.last_failed
    }

    pub fn server_is_unreachable(cx: &App) -> bool {
        cx.global::<Self>().server_unreachable
    }

    /// The user can do nothing about some problems, such as a machine that is offline. So this ends once they saw it.
    pub fn has_unseen_problem(cx: &App) -> bool {
        Self::has_problem(cx) && !cx.global::<Self>().problem_was_seen
    }

    fn dialog_shows(cx: &App) -> bool {
        let mut windows = Hub::global(cx).handles().into_iter();
        windows.any(|window| window.read(cx).is_ok_and(Browser::shows_sync))
    }

    /// `None` when this machine is not connected.
    pub fn code(cx: &App) -> Option<&SyncCode> {
        cx.global::<Self>().saved.as_ref().map(|saved| &saved.code)
    }

    /// How long ago the last sync ended.
    pub fn time_since_sync(cx: &App) -> Option<Duration> {
        let synced = cx.global::<Self>().saved.as_ref()?.last_synced?;
        Some(Duration::from_millis((now() - synced).max(0) as u64))
    }

    /// How many bookmarks sync, without the folders. `None` before the first sync.
    pub fn bookmark_count(cx: &App) -> Option<usize> {
        let saved = cx.global::<Self>().saved.as_ref()?;
        saved.bookmarks.as_deref().map(bookmarks::count)
    }

    /// How many pages of the history sync. `None` until a sync counts them, which it does while a dialog shows.
    pub fn page_count(cx: &App) -> Option<usize> {
        cx.global::<Self>().saved.as_ref()?.page_count
    }

    /// How many tabs of this machine sync. `None` before the first sync.
    pub fn tab_count(cx: &App) -> Option<usize> {
        let saved = cx.global::<Self>().saved.as_ref()?;
        Some(saved.machines.get(&saved.machine_id)?.tabs.len())
    }

    /// The IDs and the tabs of the user's other machines, by name.
    pub fn other_machines(cx: &App) -> Vec<(&str, &Machine)> {
        let Some(saved) = &cx.global::<Self>().saved else {
            return Vec::new();
        };
        let mut machines: Vec<_> = saved
            .machines
            .iter()
            .filter(|(id, _)| **id != saved.machine_id)
            .map(|(id, machine)| (id.as_str(), machine))
            .collect();
        machines.sort_by_key(|(_, machine)| machine.name.to_lowercase());
        machines
    }

    /// What the other machines call this one.
    pub fn machine_name(cx: &App) -> &str {
        let this = cx.global::<Self>();
        let chosen = this
            .saved
            .as_ref()
            .and_then(|saved| saved.machine_name.as_ref());
        chosen.unwrap_or(&this.system_name)
    }

    pub fn system_name(cx: &App) -> &str {
        &cx.global::<Self>().system_name
    }

    /// An empty name gives the machine the name that it has in its system again.
    pub fn rename_machine(name: &str, cx: &mut App) {
        let this = cx.global_mut::<Self>();
        let Some(saved) = &mut this.saved else {
            return;
        };
        let name = name.trim();
        let name = (!name.is_empty() && name != this.system_name).then(|| name.to_owned());
        if saved.machine_name == name {
            return;
        }
        saved.machine_name = name;
        this.save();
        Self::sync_soon(cx);
    }

    /// `None` while the windows open or close, when they do not have all of the user's tabs.
    fn this_machine(cx: &App) -> Option<Machine> {
        let windows = Hub::global(cx).open_windows(cx)?;
        Some(Machine::new(
            Self::machine_name(cx).to_owned(),
            &windows,
            now(),
        ))
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let result = match &self.saved {
            Some(saved) => save_json(path, saved),
            None => std::fs::remove_file(path),
        };
        if let Err(error) = result {
            log::error!("Unable to save {}: {error}", path.display());
        }
    }

    fn set_state(state: SyncState, cx: &mut App) {
        cx.global_mut::<Self>().state = state;
        // The caller can be inside the update of a window.
        cx.defer(|cx| {
            for handle in Hub::global(cx).handles() {
                handle
                    .update(cx, |browser, window, cx| browser.sync_changed(window, cx))
                    .ok();
            }
        });
    }

    pub fn engine_started(cx: &mut App) {
        cx.global_mut::<Self>().engine_is_ready = true;
        Self::start(cx);
    }

    /// `json` has all the bookmarks, in the format of Ladybird's `BookmarkStore`.
    pub fn bookmarks_changed(json: String, cx: &mut App) {
        let items: Vec<SyncedBookmark> = match serde_json::from_str(&json) {
            Ok(items) => items,
            Err(error) => {
                log::error!("Unable to read the bookmarks to sync: {error}");
                return;
            }
        };
        let changed = cx.update_global(|this: &mut Self, _| {
            let is_known = |known: &Vec<SyncedBookmark>| *known == items;
            let changed = this
                .bookmarks
                .as_ref()
                .is_some_and(|bookmarks| !is_known(&bookmarks.items))
                && !this.applied_bookmarks.as_ref().is_some_and(is_known);
            this.bookmarks = Some(LocalBookmarks { json, items });
            changed
        });
        if changed {
            Self::sync_soon(cx);
        }
    }

    /// The user removed the pages. With `cleared_since`, the user cleared everything visited since that time.
    pub fn history_removed(urls: Vec<String>, cleared_since: Option<i64>, cx: &mut App) {
        let this = cx.global_mut::<Self>();
        let Some(saved) = &mut this.saved else {
            return;
        };
        let keys = saved.code.keys();
        let ids = urls.iter().map(|url| keys.page_id(url));
        match cleared_since {
            Some(since) => {
                let until = now();
                saved.removals.clear(ids, TimeRange { since, until });
            }
            None => saved.removals.remove(ids, now()),
        }
        this.save();
        Self::sync_soon(cx);
    }

    pub fn history_pages(query: u64, pages: Vec<VisitedPage>, cx: &mut App) {
        if let Some(answer) = cx.global_mut::<Self>().history_queries.remove(&query) {
            answer.send(pages).ok();
        }
    }

    /// `text` is the URL of a server, which gives this machine a new account, or a sync code from another machine.
    pub fn connect(text: &str, cx: &mut App) {
        if *Self::state(cx) == SyncState::Busy {
            return;
        }
        let address = match Address::parse(text) {
            Ok(address) => address,
            Err(error) => return Self::set_state(SyncState::Failed(error.to_string()), cx),
        };
        let server = cx.global::<Self>().server.clone();
        Self::set_state(SyncState::Busy, cx);
        cx.spawn(async move |cx| {
            let connected = cx
                .background_spawn(async move {
                    match address {
                        Address::Server(url) => {
                            let code = SyncCode::generate(url);
                            server.create(&account_of(&code)).map(|()| code)
                        }
                        Address::Code(code) => {
                            server.pull(&account_of(&code), i64::MAX).map(|_| code)
                        }
                    }
                })
                .await;
            cx.update(|cx| match connected {
                Ok(code) => {
                    let this = cx.global_mut::<Self>();
                    let machine_name = this.saved.take().and_then(|saved| saved.machine_name);
                    this.saved = Some(SavedSync {
                        machine_name,
                        ..SavedSync::new(code)
                    });
                    this.last_failed = false;
                    this.server_unreachable = false;
                    this.problem_was_seen = false;
                    this.save();
                    Self::set_state(SyncState::Idle, cx);
                    Self::start(cx);
                }
                Err(error) => Self::set_state(SyncState::Failed(error.to_string()), cx),
            });
        })
        .detach();
    }

    /// The user looks at the sync, so its state should be the latest one.
    pub fn dialog_opened(cx: &mut App) {
        let this = cx.global_mut::<Self>();
        this.problem_was_seen = this.last_failed;
        if Self::code(cx).is_some() {
            if *Self::state(cx) == SyncState::Busy {
                // The sync that runs can be too far to count the pages.
                Self::sync_soon(cx);
            }
            Self::start(cx);
        } else if *Self::state(cx) != SyncState::Busy {
            // The error is about the address that the user typed the last time.
            Self::set_state(SyncState::Idle, cx);
        }
    }

    /// The server keeps the data for the other machines, except the tabs of this one.
    pub fn disconnect(cx: &mut App) {
        let this = cx.global::<Self>();
        if let Some(saved) = &this.saved {
            let (server, code) = (this.server.clone(), saved.code.clone());
            let machine = saved.machine_id.clone();
            cx.background_spawn(async move {
                // The other machines forget this one after some time if this fails.
                if let Err(error) = remove_machine(&*server, &code, machine) {
                    log::warn!("Unable to remove the tabs of this machine: {error}");
                }
            })
            .detach();
        }
        Self::forget_connection(cx);
    }

    fn forget_connection(cx: &mut App) {
        let this = cx.global_mut::<Self>();
        this.saved = None;
        this.timer = None;
        this.syncs_again = false;
        this.save();
        Self::set_state(SyncState::Idle, cx);
    }

    /// Deletes everything that the server has, and disconnects this machine, or the next sync would send it all again.
    /// The machine keeps its own bookmarks and history.
    pub fn delete_data(cx: &mut App) {
        let this = cx.global::<Self>();
        if this.state == SyncState::Busy {
            return;
        }
        let Some(code) = this.saved.as_ref().map(|saved| saved.code.clone()) else {
            return;
        };
        let server = this.server.clone();
        Self::set_state(SyncState::Busy, cx);
        cx.spawn(async move |cx| {
            let account = account_of(&code);
            let deleted = cx
                .background_spawn(async move { server.delete(&account) })
                .await;
            cx.update(|cx| match deleted {
                // Without an account, another machine deleted the data already.
                Ok(()) | Err(ServerError::NoAccount) => Self::forget_connection(cx),
                Err(error) => Self::finish(Err(error), cx),
            });
        })
        .detach();
    }

    fn sync_soon(cx: &mut App) {
        let this = cx.global_mut::<Self>();
        if this.state == SyncState::Busy {
            this.syncs_again = true;
        } else if this.saved.is_some() {
            Self::sync_after(CHANGE_DELAY, cx);
        }
    }

    fn sync_after(delay: Duration, cx: &mut App) {
        let timer = cx.spawn(async move |cx| {
            cx.background_executor().timer(delay).await;
            cx.update(Self::start);
        });
        cx.global_mut::<Self>().timer = Some(timer);
    }

    fn can_start(cx: &App) -> bool {
        let this = cx.global::<Self>();
        this.saved.is_some()
            && this.engine_is_ready
            && this.bookmarks.is_some()
            && !matches!(this.state, SyncState::Busy | SyncState::NeedsCode)
    }

    pub fn start(cx: &mut App) {
        if !Self::can_start(cx) {
            return;
        }
        Self::set_state(SyncState::Busy, cx);
        cx.spawn(async move |cx| {
            let result = Self::sync(cx).await;
            cx.update(|cx| Self::finish(result, cx));
        })
        .detach();
    }

    fn finish(result: Result<(), ServerError>, cx: &mut App) {
        let dialog_shows = Self::dialog_shows(cx);
        let this = cx.global_mut::<Self>();
        this.applied_bookmarks = None;
        this.last_failed = result.is_err();
        this.server_unreachable = matches!(result, Err(ServerError::Unreachable(_)));
        this.problem_was_seen = this.last_failed && (this.problem_was_seen || dialog_shows);
        let again = std::mem::take(&mut this.syncs_again);
        if this.saved.is_none() {
            return Self::set_state(SyncState::Idle, cx);
        }
        match result {
            Ok(()) => Self::set_state(SyncState::Idle, cx),
            Err(ServerError::NoAccount) => {
                Self::set_state(SyncState::NeedsCode, cx);
                cx.defer(|cx| {
                    let notice = EngineEvent::Notice {
                        title: "Lazybird Sync stopped".into(),
                        text: "The server has no data for this device's sync key any more. Connect again in Lazybird \
                               Sync."
                            .into(),
                    };
                    Hub::dispatch(notice, cx);
                });
                return;
            }
            Err(error) => {
                log::warn!("Unable to sync: {error}");
                Self::set_state(SyncState::Failed(error.to_string()), cx);
            }
        }
        Self::sync_after(if again { CHANGE_DELAY } else { SYNC_INTERVAL }, cx);
    }

    async fn sync(cx: &mut AsyncApp) -> Result<(), ServerError> {
        for _ in 0..MAX_ATTEMPTS {
            match Self::try_sync(cx).await {
                Err(ServerError::Conflict) => {}
                result => return result,
            }
        }
        Err(ServerError::Conflict)
    }

    /// Saves the new state only at the end. A sync that stops before then starts over, and does nothing twice.
    async fn try_sync(cx: &mut AsyncApp) -> Result<(), ServerError> {
        let Some((saved, local, engine, server)) = cx.update(|cx| {
            let this = cx.global::<Self>();
            Some((
                this.saved.clone()?,
                this.bookmarks.clone()?,
                Hub::global(cx).engine()?,
                this.server.clone(),
            ))
        }) else {
            return Ok(());
        };
        let code = saved.code.clone();
        let account = account_of(&code);

        let until = now() - TITLE_DELAY;
        let visited = Self::query_history(&engine, saved.history_since + 1, until, cx).await?;

        let pulled = cx
            .background_spawn({
                let (server, code, account) = (server.clone(), code.clone(), account.clone());
                async move { pull(&*server, &code, &account, saved.cursor) }
            })
            .await?;
        let Some(pulled) = pulled else {
            cx.update(|cx| {
                if let Some(saved) = Self::saved_of(&code, cx) {
                    // The removals did not reach the server for certain.
                    let removals = std::mem::take(&mut saved.removals);
                    *saved = SavedSync {
                        removals,
                        machine_id: std::mem::take(&mut saved.machine_id),
                        machine_name: saved.machine_name.take(),
                        ..SavedSync::new(code.clone())
                    };
                }
            });
            return Err(ServerError::Conflict);
        };

        let has_removed_pages = pulled
            .history
            .values()
            .any(|record| matches!(record, HistoryRecord::Removed { .. }));
        let all_pages = if has_removed_pages {
            Self::query_history(&engine, 0, now(), cx).await?
        } else {
            Vec::new()
        };

        let remote = pulled.bookmarks.as_ref().or(saved.bookmarks.as_ref());
        let merged = match remote {
            Some(remote) => bookmarks::merge(saved.bookmarks.as_deref(), &local.items, remote),
            None => local.items.clone(),
        };
        let pushed_bookmarks = (remote != Some(&merged)).then(|| merged.clone());

        let mut machines = saved.machines;
        for (id, machine) in pulled.machines {
            match machine {
                Some(machine) => machines.insert(id, machine),
                None => machines.remove(&id),
            };
        }
        let this_machine = cx.update(|cx| Self::this_machine(cx));
        let changed_machines =
            machines::update(&mut machines, &saved.machine_id, this_machine, now());

        let oldest = pulled.oldest;
        let (cursor, mut changes) = cx
            .background_spawn({
                let (code, removals) = (code.clone(), saved.removals.clone());
                async move {
                    let keys = code.keys();
                    let (history, changes) = Reconciliation {
                        keys: &keys,
                        visited,
                        removals: &removals,
                        remote: pulled.history,
                        all_pages: &all_pages,
                        oldest,
                        joins: saved.history_since == 0,
                    }
                    .run();
                    let cursor = push(
                        &*server,
                        &code,
                        &account,
                        pulled.cursor,
                        history,
                        pushed_bookmarks,
                        changed_machines,
                    )?;
                    Ok::<_, ServerError>((cursor, changes))
                }
            })
            .await?;

        let applies_bookmarks = merged != local.items;
        let was_changed = cx.update(|cx| {
            let this = cx.global_mut::<Self>();
            let Some(current) = this.saved.as_ref().filter(|saved| saved.code == code) else {
                return true;
            };
            // The user can remove a page while the sync runs.
            let removals = &current.removals;
            let keys = code.keys();
            changes
                .visited
                .retain(|page| !removals.cover(&keys.page_id(&page.url), page.visited));
            if !changes.is_empty() {
                engine.apply_synced_history(changes);
            }
            if applies_bookmarks {
                if this
                    .bookmarks
                    .as_ref()
                    .is_none_or(|now| now.items != local.items)
                {
                    return true;
                }
                this.applied_bookmarks = Some(merged.clone());
                let items = serde_json::to_string(&merged).expect("bookmarks are valid JSON");
                // The engine can have sent the same bookmarks with new icons since the sync started.
                let expected = this.bookmarks.as_ref().map(|now| now.json.clone());
                engine.apply_synced_bookmarks(expected.unwrap_or_default(), items);
            }
            false
        });
        if was_changed {
            return Err(ServerError::Conflict);
        }
        // The engine answers this once it applied the changes. Without that, a crash now would lose them.
        // Only an open dialog shows the count, and a long history takes time to read. So other syncs ask for no pages.
        let counts_pages = cx.update(|cx| Self::dialog_shows(cx));
        let (since, last) = if counts_pages {
            (oldest, until)
        } else {
            (1, 0)
        };
        let pages = Self::query_history(&engine, since, last, cx).await?;

        cx.update(|cx| {
            let this = cx.global_mut::<Self>();
            if applies_bookmarks
                && this
                    .bookmarks
                    .as_ref()
                    .is_none_or(|now| now.items != merged)
            {
                return Err(ServerError::Conflict);
            }
            let Some(current) = Self::saved_of(&code, cx) else {
                return Ok(());
            };
            current.cursor = cursor;
            current.history_since = until;
            current.bookmarks = Some(merged);
            current.machines = machines;
            current.removals.forget(&saved.removals);
            current.last_synced = Some(now());
            current.page_count = counts_pages.then_some(pages.len());
            cx.global::<Self>().save();
            Ok(())
        })
    }

    /// `None` when the user disconnected or connected to another account since the sync started.
    fn saved_of<'a>(code: &SyncCode, cx: &'a mut App) -> Option<&'a mut SavedSync> {
        let saved = cx.global_mut::<Self>().saved.as_mut()?;
        (saved.code == *code).then_some(saved)
    }

    async fn query_history(
        engine: &Engine,
        since: i64,
        until: i64,
        cx: &mut AsyncApp,
    ) -> Result<Vec<VisitedPage>, ServerError> {
        let answer = cx.update(|cx| {
            let this = cx.global_mut::<Self>();
            let query = this.next_history_query;
            this.next_history_query += 1;
            let (sender, answer) = oneshot::channel();
            this.history_queries.insert(query, sender);
            engine.query_history(query, TimeRange { since, until });
            answer
        });
        answer
            .await
            .map_err(|_| ServerError::Failed("The browser engine stopped.".into()))
    }
}

struct Pulled {
    history: HashMap<String, HistoryRecord>,
    bookmarks: Option<Vec<SyncedBookmark>>,
    /// `None` for a machine that disconnected.
    machines: HashMap<String, Option<Machine>>,
    cursor: i64,
    /// The server keeps no older history.
    oldest: i64,
}

/// Returns `None` if the server has less than this machine got from it before, as after the restore of a backup. Then the
/// sync must start from the beginning.
fn pull(
    server: &dyn SyncServer,
    code: &SyncCode,
    account: &Account,
    since: i64,
) -> Result<Option<Pulled>, ServerError> {
    let keys = code.keys();
    let mut pulled = Pulled {
        history: HashMap::new(),
        bookmarks: None,
        machines: HashMap::new(),
        cursor: since,
        oldest: 0,
    };
    loop {
        let changes = server.pull(account, pulled.cursor)?;
        if changes.latest < pulled.cursor {
            return Ok(None);
        }
        if changes.history_retention_days > 0 {
            pulled.oldest = now() - i64::from(changes.history_retention_days) * 24 * 60 * 60 * 1000;
        }
        for Record {
            collection,
            id,
            data,
        } in changes.records
        {
            let Some(data) = data else {
                continue;
            };
            let text = keys.decrypt(&id, &data);
            if collection == BOOKMARKS {
                // Without the bookmarks of the others, a push would write over them.
                let items = text
                    .and_then(|text| Ok(serde_json::from_slice(&text)?))
                    .map_err(|error| {
                        ServerError::Failed(format!("Unable to read the synced bookmarks: {error}"))
                    })?;
                pulled.bookmarks = Some(items);
                continue;
            }
            if collection == TABS {
                match text.and_then(|text| Ok(serde_json::from_slice(&text)?)) {
                    Ok(machine) => {
                        pulled.machines.insert(id, machine);
                    }
                    Err(error) => log::warn!("Unable to read the tabs of a machine: {error}"),
                }
                continue;
            }
            match text.and_then(|text| Ok(serde_json::from_slice(&text)?)) {
                Ok(record) => {
                    pulled.history.insert(id, record);
                }
                Err(error) => log::warn!("Unable to read a synced history record: {error}"),
            }
        }
        pulled.cursor = changes.cursor;
        if changes.cursor >= changes.latest {
            return Ok(Some(pulled));
        }
    }
}

/// The server does not tell the other machines that a record was deleted. So the record says that the machine is gone.
fn remove_machine(
    server: &dyn SyncServer,
    code: &SyncCode,
    machine: String,
) -> Result<(), ServerError> {
    let account = account_of(code);
    let data = code.keys().encrypt(&machine, b"null");
    let record = Record {
        collection: TABS.into(),
        id: machine,
        data: Some(data),
    };
    for _ in 0..MAX_ATTEMPTS {
        // No other machine writes this record, so the changes that this skips do not matter.
        let latest = server.pull(&account, i64::MAX)?.latest;
        match server.push(&account, latest, std::slice::from_ref(&record)) {
            Err(ServerError::Conflict) => {}
            result => return result.map(drop),
        }
    }
    Err(ServerError::Conflict)
}

fn push(
    server: &dyn SyncServer,
    code: &SyncCode,
    account: &Account,
    mut cursor: i64,
    history: BTreeMap<String, Option<HistoryRecord>>,
    bookmarks: Option<Vec<SyncedBookmark>>,
    machines: Vec<(String, Option<Machine>)>,
) -> Result<i64, ServerError> {
    let keys = code.keys();
    let encrypt = |collection: &str, id: String, json: serde_json::Result<Vec<u8>>| Record {
        collection: collection.into(),
        data: Some(keys.encrypt(&id, &json.expect("the record is valid JSON"))),
        id,
    };
    let mut records: Vec<Record> = bookmarks
        .map(|items| encrypt(BOOKMARKS, BOOKMARKS_ID.into(), serde_json::to_vec(&items)))
        .into_iter()
        .collect();
    records.extend(history.into_iter().map(|(id, record)| match record {
        Some(record) => encrypt(HISTORY, id, serde_json::to_vec(&record)),
        None => Record {
            collection: HISTORY.into(),
            id,
            data: None,
        },
    }));
    records.extend(machines.into_iter().map(|(id, machine)| match machine {
        Some(machine) => encrypt(TABS, id, serde_json::to_vec(&machine)),
        None => Record {
            collection: TABS.into(),
            id,
            data: None,
        },
    }));
    for records in records.chunks(MAX_RECORDS) {
        cursor = server.push(account, cursor, records)?;
    }
    Ok(cursor)
}
