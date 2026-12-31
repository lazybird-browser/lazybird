use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use futures::StreamExt as _;
use gpui::{
    App, AppContext as _, BorrowAppContext as _, Bounds, ClipboardEntry, ClipboardItem,
    ClipboardKind, Entity, Global, Image, ImageFormat, SharedString, Task, TitlebarOptions,
    WindowBounds, WindowHandle, WindowOptions, point, px, size,
};

use crate::{
    bookmarks::Bookmarks,
    browser::{Browser, Leaving, Privacy, WindowContents},
    downloads::Downloads,
    engine::{
        AppearanceSettings, ClipboardContent, ClosedSession, ClosedSessionContents,
        ClosedSessionId, ClosedSessionKind, Engine, EngineEvent, ExtensionAction, ExtensionKeyword,
        ReopenedSession, TabId, TabOfClosedWindow, TabSettings, WelcomeSettings, WindowChange,
        WindowId,
    },
    picture_in_picture::PictureInPicture,
    profile::{downloads_directory, profile_directory},
    session::{Session, SessionTab, SessionWindow},
    sync::SyncClient,
    theme::ThemeRegistry,
    ui_state::UiState,
    zed_themes::{ThemeSource, ThemeStore, ZedExtensionApi},
};

const MAX_CLOSED: usize = 25;
/// Set when the browser restarts after an update, which reopens the windows even when the settings don't restore the
/// previous session.
pub const RESTORE_SESSION_VARIABLE: &str = "LAZYBIRD_RESTORE_SESSION";
const SESSION_SAVE_INTERVAL: Duration = Duration::from_secs(2);

pub enum Closed {
    Tab {
        window: WindowId,
        index: usize,
        tab: SessionTab,
    },
    Window {
        contents: SessionWindow,
        maximized: bool,
    },
}

/// A tab or window that the user can reopen.
struct ClosedEntry {
    id: ClosedSessionId,
    /// In milliseconds since 1970.
    closed_at: i64,
    closed: Closed,
}

impl ClosedEntry {
    fn for_extensions(&self) -> ClosedSession {
        let contents = match &self.closed {
            Closed::Tab { window, index, tab } => ClosedSessionContents::Tab {
                tab: tab.engine_tab,
                url: tab.url.clone(),
                window: *window,
                index: *index,
                pinned: tab.pinned,
            },
            Closed::Window {
                contents,
                maximized,
            } => ClosedSessionContents::Window {
                maximized: *maximized,
                tabs: contents
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(index, tab)| TabOfClosedWindow {
                        tab: tab.engine_tab,
                        url: tab.url.clone(),
                        pinned: tab.pinned,
                        active: contents.active == Some(index),
                    })
                    .collect(),
            },
        };
        ClosedSession {
            id: self.id,
            closed_at: self.closed_at,
            contents,
        }
    }
}

struct BrowserWindow {
    id: WindowId,
    handle: WindowHandle<Browser>,
}

/// The user asked to quit, and the windows let their pages ask the user to stay, one window after another.
struct QuitRequest {
    asked: Vec<WindowId>,
    asking: Option<WindowId>,
    /// A page asked the user, so the pages that agreed before had the time to change.
    user_was_asked: bool,
    quit: Box<dyn FnOnce(&mut App)>,
}

pub struct Hub {
    engine: Option<Engine>,
    engine_failure: Option<SharedString>,
    running: bool,
    quitting: bool,
    quit_request: Option<QuitRequest>,
    /// In the order that the windows opened.
    windows: Vec<BrowserWindow>,
    /// The window that the user works in. The engine's events for no particular window go to this window.
    focused: Option<WindowId>,
    next_window_id: WindowId,
    downloads: Entity<Downloads>,

    bookmarks: Rc<RefCell<Bookmarks>>,
    ui_state: Rc<RefCell<UiState>>,
    /// The latest settings and toolbar buttons. A window that opens later starts with them.
    appearance_settings: Option<AppearanceSettings>,
    tab_settings: Option<TabSettings>,
    welcome_settings: Option<WelcomeSettings>,
    /// The window that shows the welcome screen. Only one window shows it.
    welcome_window: Option<WindowId>,
    /// The page that a new tab of a normal window opens in place of the new tab page that the browser draws: an
    /// extension's, or the one the user chose in Ladybird's settings.
    custom_new_tab_page: Option<SharedString>,
    extension_keywords: Vec<ExtensionKeyword>,
    extension_actions: Option<(Vec<ExtensionAction>, bool)>,
    /// `None` when the developer tools server does not run.
    devtools_port: Option<u16>,
    closed: Vec<ClosedEntry>,
    next_closed_id: ClosedSessionId,
    /// The JSON of the last saved session. The hub does not save the same session again.
    saved_session: Option<String>,
    startup_urls: Vec<String>,
    /// Whether the startup restores the previous session whatever the settings say.
    restore_session: bool,
    /// A test starts with this session, in place of the one in the profile.
    test_session: Option<Session>,
    /// Whether the hub reads the session from the profile and saves it there. A test hub does neither.
    persist: bool,
    /// The downloads folder, as Ladybird finds it. A test has no folder unless it sets one.
    screenshots_directory: Option<PathBuf>,
    /// Every window shares the themes.
    themes: Rc<ThemeRegistry>,
    /// Where the user's themes are. A test has none.
    theme_store: Option<ThemeStore>,
    theme_source: Arc<dyn ThemeSource>,
    /// The theme that every window shows while the user tries it in the theme browser.
    _tasks: Vec<Task<()>>,
}

impl Global for Hub {}

impl Hub {
    pub fn init(startup_urls: Vec<String>, cx: &mut App) {
        if let Ok(profile) = profile_directory() {
            crate::bookmarks::prepare_file(&profile);
        }
        let (engine, engine_failure, events) = match Engine::start(
            &startup_urls,
            crate::key_bindings::shortcuts_kept_from_extensions(cx),
            cx,
        ) {
            Ok((engine, events)) => (Some(engine), None, Some(events)),
            Err(error) => (None, Some(format!("{error:#}").into()), None),
        };
        let mut tasks = Vec::new();
        if let Some(mut events) = events {
            tasks.push(cx.spawn(async move |cx| {
                while let Some(event) = events.next().await {
                    cx.update(|cx| Self::dispatch(event, cx));
                }
            }));
        }
        tasks.push(cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(SESSION_SAVE_INTERVAL).await;
                cx.update(|cx| Self::save_session(false, cx));
            }
        }));

        let theme_store = profile_directory()
            .ok()
            .map(|profile| ThemeStore::new(profile.join("lazybird-themes")));
        Self::set_global(
            engine,
            engine_failure,
            UiState::load(),
            startup_urls,
            true,
            tasks,
            cx,
        );
        cx.update_global(|hub: &mut Self, _| {
            hub.themes = Rc::new(ThemeRegistry::load(theme_store.as_ref()));
            hub.theme_store = theme_store;
            hub.theme_source = Arc::new(ZedExtensionApi::new());
        });
        Self::open_window(WindowContents::Startup, cx);
    }

    /// The engine records the commands that it gets. The hub reads and saves nothing in the profile. The test opens the
    /// windows and sends the engine's events with [`Hub::dispatch`].
    #[cfg(test)]
    pub fn init_for_test(engine: Engine, cx: &mut App) {
        Self::set_global(
            Some(engine),
            None,
            UiState::default(),
            Vec::new(),
            false,
            Vec::new(),
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn set_global(
        engine: Option<Engine>,
        engine_failure: Option<SharedString>,
        ui_state: UiState,
        startup_urls: Vec<String>,
        persist: bool,
        tasks: Vec<Task<()>>,
        cx: &mut App,
    ) {
        SyncClient::init(persist, cx);
        let downloads = cx.new(|_| Downloads::new(engine.clone()));
        cx.set_global(Self {
            engine,
            engine_failure,
            running: false,
            quitting: false,
            quit_request: None,
            windows: Vec::new(),
            focused: None,
            next_window_id: 1,
            downloads,

            bookmarks: Default::default(),
            ui_state: Rc::new(RefCell::new(ui_state)),
            appearance_settings: None,
            tab_settings: None,
            welcome_settings: None,
            welcome_window: None,
            custom_new_tab_page: None,
            extension_keywords: Vec::new(),
            extension_actions: None,
            devtools_port: None,
            closed: Vec::new(),
            next_closed_id: 1,
            saved_session: None,
            startup_urls,
            test_session: None,
            restore_session: persist && std::env::var_os(RESTORE_SESSION_VARIABLE).is_some(),
            persist,
            screenshots_directory: persist.then(downloads_directory).flatten(),
            themes: Rc::new(ThemeRegistry::builtin()),
            theme_store: None,
            theme_source: Arc::new(NoThemeSource),
            _tasks: tasks,
        });
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn engine(&self) -> Option<Engine> {
        self.engine.clone()
    }

    pub fn engine_failure(&self) -> Option<SharedString> {
        self.engine_failure.clone()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn screenshots_directory(&self) -> Option<PathBuf> {
        self.screenshots_directory.clone()
    }

    #[cfg(test)]
    pub fn set_screenshots_directory(directory: PathBuf, cx: &mut App) {
        cx.global_mut::<Self>().screenshots_directory = Some(directory);
    }

    pub fn downloads(&self) -> Entity<Downloads> {
        self.downloads.clone()
    }

    pub fn bookmarks(&self) -> Rc<RefCell<Bookmarks>> {
        self.bookmarks.clone()
    }

    pub fn ui_state(&self) -> Rc<RefCell<UiState>> {
        self.ui_state.clone()
    }

    pub fn appearance_settings(&self) -> Option<AppearanceSettings> {
        self.appearance_settings.clone()
    }

    pub fn welcome_settings(&self) -> Option<WelcomeSettings> {
        self.welcome_settings.clone()
    }

    /// Returns whether the window shows the welcome screen: the first window that asks does.
    pub fn claim_welcome(window: WindowId, cx: &mut App) -> bool {
        cx.update_global(|hub: &mut Self, _| *hub.welcome_window.get_or_insert(window) == window)
    }

    pub fn tab_settings(&self) -> Option<TabSettings> {
        self.tab_settings
    }

    pub fn custom_new_tab_page(&self) -> Option<SharedString> {
        self.custom_new_tab_page.clone()
    }

    pub fn extension_keywords(&self) -> Vec<ExtensionKeyword> {
        self.extension_keywords.clone()
    }

    pub fn devtools_port(&self) -> Option<u16> {
        self.devtools_port
    }

    pub fn extension_actions(&self) -> Option<(Vec<ExtensionAction>, bool)> {
        self.extension_actions.clone()
    }

    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    pub fn open_window(contents: WindowContents, cx: &mut App) {
        Self::open_window_with(contents, privacy_and_focus(Privacy::Normal, true), cx);
    }

    pub fn open_window_with_privacy(contents: WindowContents, privacy: Privacy, cx: &mut App) {
        Self::open_window_with(contents, privacy_and_focus(privacy, true), cx);
    }

    pub fn open_background_window(contents: WindowContents, cx: &mut App) {
        Self::open_window_with(contents, privacy_and_focus(Privacy::Normal, false), cx);
    }

    /// Opens a focused window at `bounds`.
    pub fn open_window_at(
        contents: WindowContents,
        privacy: Privacy,
        bounds: Bounds<gpui::Pixels>,
        cx: &mut App,
    ) {
        Self::open_window_with(
            contents,
            NewWindow {
                bounds: Some(bounds),
                ..privacy_and_focus(privacy, true)
            },
            cx,
        );
    }

    /// Opens the window that an extension asked for. The window answers the request once extensions can see it.
    pub fn open_window_for_request(
        contents: WindowContents,
        privacy: Privacy,
        request: WindowForRequest,
        cx: &mut App,
    ) {
        let focus = request.change.focused != Some(false);
        Self::open_window_with(
            contents,
            NewWindow {
                privacy,
                focus,
                bounds: None,
                request: Some(request),
            },
            cx,
        );
    }

    fn open_window_with(contents: WindowContents, new_window: NewWindow, cx: &mut App) {
        let NewWindow {
            privacy,
            focus,
            bounds,
            request,
        } = new_window;
        let (id, count) = cx.update_global(|hub: &mut Self, _| {
            let id = hub.next_window_id;
            hub.next_window_id += 1;
            (id, hub.windows.len())
        });
        let mut bounds = bounds.unwrap_or_else(|| {
            let mut bounds = Bounds::centered(None, size(px(1280.), px(840.)), cx);
            // Each window opens a little below and to the right of the last window. So a new window does not hide the
            // last window exactly.
            let offset = 24. * (count % 8) as f32;
            bounds.origin += point(px(offset), px(offset));
            bounds
        });
        if let Some(request) = &request {
            crate::browser::apply_requested_bounds(&mut bounds, &request.change);
        }
        let options = WindowOptions {
            focus,
            ..window_options(bounds)
        };
        let window_request = request.clone();
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                let mut browser = Browser::new(id, contents, privacy, window, cx);
                if let Some(request) = window_request {
                    browser.opens_for_request(request);
                }
                browser
            })
        });
        cx.spawn(async move |cx| {
            let opened = opened.await;
            if let Some(emptied) = request.as_ref().and_then(|request| request.emptied) {
                emptied
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            }
            let handle = match opened {
                Ok(handle) => handle,
                Err(error) => {
                    log::error!("Unable to open a window: {error:#}");
                    if let Some(request) = request {
                        cx.update(|cx| {
                            if let Some(engine) = Self::global(cx).engine() {
                                request.answer.send(&engine, Err(format!("{error:#}")));
                            }
                        });
                    }
                    return;
                }
            };
            if let Some(state) = request.and_then(|request| request.change.state) {
                handle
                    .update(cx, |_, window, _| {
                        crate::browser::set_window_state(window, state)
                    })
                    .ok();
            }
            // Activate the window that the user works in again, so that it stays in front.
            if !focus && let Some(handle) = cx.update(|cx| Self::global(cx).focused_handle()) {
                handle
                    .update(cx, |_, window, _| window.activate_window())
                    .ok();
            }
        })
        .detach();
    }

    /// The browser of the window calls this when it starts.
    pub fn register_window(id: WindowId, handle: WindowHandle<Browser>, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| {
            hub.windows.push(BrowserWindow { id, handle });
            hub.focused.get_or_insert(id);
        });
    }

    pub fn window_activated(id: WindowId, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| {
            if hub.focused == Some(id) {
                return;
            }
            hub.focused = Some(id);
            if let Some(engine) = &hub.engine {
                engine.set_focused_window(id);
            }
        });
    }

    /// The session keeps the last window. So the last window does not go to the list of closed windows.
    pub fn window_closed(
        id: WindowId,
        contents: Option<SessionWindow>,
        maximized: bool,
        cx: &mut App,
    ) {
        // The window that asked is gone, so the next one asks.
        cx.defer(move |cx| Self::window_answered_quit(id, true, cx));
        cx.update_global(|hub: &mut Self, _| {
            hub.windows.retain(|window| window.id != id);
            if hub.focused == Some(id) {
                hub.focused = hub.windows.last().map(|window| window.id);
                if let (Some(engine), Some(focused)) = (&hub.engine, hub.focused) {
                    engine.set_focused_window(focused);
                }
            }
            let Some(contents) = contents else {
                return;
            };
            let can_reopen = !hub.quitting && !hub.windows.is_empty() && !contents.tabs.is_empty();
            let closed = Closed::Window {
                contents,
                maximized,
            };
            if can_reopen {
                hub.push_closed(closed);
            } else {
                hub.discard_closed(&closed);
            }
        });
    }

    pub fn tab_closed(window: WindowId, index: usize, tab: SessionTab, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| hub.push_closed(Closed::Tab { window, index, tab }));
    }

    fn push_closed(&mut self, closed: Closed) {
        self.closed.push(ClosedEntry {
            id: self.next_closed_id,
            closed_at: crate::sync::now(),
            closed,
        });
        self.next_closed_id += 1;
        if self.closed.len() > MAX_CLOSED {
            let oldest = self.closed.remove(0);
            self.discard_closed(&oldest.closed);
        }
        self.send_closed_sessions();
    }

    fn send_closed_sessions(&self) {
        if let Some(engine) = &self.engine {
            let sessions = self.closed.iter().rev().map(ClosedEntry::for_extensions);
            engine.set_closed_sessions(sessions.collect());
        }
    }

    /// The closed tab or window with the ID, or the one that closed last.
    pub fn closed(&self, id: Option<ClosedSessionId>) -> Option<&Closed> {
        let entry = match id {
            Some(id) => self.closed.iter().find(|entry| entry.id == id),
            None => self.closed.last(),
        };
        entry.map(|entry| &entry.closed)
    }

    /// Takes the closed tab or window, or the one that closed last, out of what the user can reopen.
    pub fn take_closed(id: Option<ClosedSessionId>, cx: &mut App) -> Option<Closed> {
        cx.update_global(|hub: &mut Self, _| {
            let index = match id {
                Some(id) => hub.closed.iter().position(|entry| entry.id == id)?,
                None => hub.closed.len().checked_sub(1)?,
            };
            let entry = hub.closed.remove(index);
            hub.send_closed_sessions();
            Some(entry.closed)
        })
    }

    /// Returns whether the user could reopen such a tab or window before.
    fn forget_closed(&mut self, id: ClosedSessionId, kind: ClosedSessionKind) -> bool {
        let index = self.closed.iter().position(|entry| {
            entry.id == id
                && match (&entry.closed, kind) {
                    (Closed::Tab { window, .. }, ClosedSessionKind::Tab { window: named }) => {
                        named == Some(*window).filter(|window| self.has_window(*window))
                    }
                    (Closed::Window { .. }, ClosedSessionKind::Window) => true,
                    _ => false,
                }
        });
        let Some(index) = index else {
            return false;
        };
        let entry = self.closed.remove(index);
        self.discard_closed(&entry.closed);
        self.send_closed_sessions();
        true
    }

    /// The user can no longer reopen it, so the engine drops what it kept for that.
    fn discard_closed(&self, closed: &Closed) {
        let Some(engine) = &self.engine else {
            return;
        };
        let tabs = match closed {
            Closed::Tab { tab, .. } => std::slice::from_ref(tab),
            Closed::Window { contents, .. } => {
                if let Some(window) = contents.engine_window {
                    engine.forget_closed_window(window);
                }
                &contents.tabs
            }
        };
        for tab in tabs.iter().filter_map(|tab| tab.engine_tab) {
            engine.forget_closed_tab_history(tab);
        }
    }

    pub fn has_closed(cx: &App) -> bool {
        !Self::global(cx).closed.is_empty()
    }

    pub fn has_window(&self, id: WindowId) -> bool {
        self.windows.iter().any(|window| window.id == id)
    }

    pub fn other_windows(
        except: WindowId,
        privacy: Privacy,
        cx: &App,
    ) -> Vec<(WindowId, SharedString)> {
        Self::global(cx)
            .windows
            .iter()
            .filter(|window| window.id != except)
            .filter_map(|window| {
                let browser = window.handle.read(cx).ok()?;
                (browser.privacy() == privacy).then(|| (window.id, browser.window_title()))
            })
            .collect()
    }

    /// Also brings the window to the front.
    pub fn with_browser(
        id: WindowId,
        cx: &mut App,
        f: impl FnOnce(&mut Browser, &mut gpui::Window, &mut gpui::Context<Browser>),
    ) {
        let Some(handle) = Self::global(cx).handle_of(id) else {
            return;
        };
        handle
            .update(cx, |browser, window, cx| {
                window.activate_window();
                f(browser, window, cx)
            })
            .ok();
    }

    pub fn themes(&self) -> Rc<ThemeRegistry> {
        self.themes.clone()
    }

    pub fn theme_store(&self) -> Option<ThemeStore> {
        self.theme_store.clone()
    }

    pub fn theme_source(&self) -> Arc<dyn ThemeSource> {
        self.theme_source.clone()
    }

    /// The test's themes are in `store`, and the theme browser finds more in `source`.
    #[cfg(test)]
    pub fn set_themes_for_test(store: ThemeStore, source: Arc<dyn ThemeSource>, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| {
            hub.theme_store = Some(store);
            hub.theme_source = source;
        });
        Self::reload_themes(cx);
    }

    /// The first window starts with the session, as if the profile kept it, and with the URLs of the command line.
    #[cfg(test)]
    pub fn set_startup_for_test(session: Option<Session>, urls: Vec<String>, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| {
            hub.test_session = session;
            hub.startup_urls = urls;
        });
    }

    /// Reads the themes directory again, after the theme picker changed it.
    pub fn reload_themes(cx: &mut App) {
        let themes = Rc::new(ThemeRegistry::load(Self::global(cx).theme_store.as_ref()));
        cx.update_global(|hub: &mut Self, _| hub.themes = themes.clone());
        for handle in Self::global(cx).handles() {
            handle
                .update(cx, |browser, _, _| browser.set_themes(themes.clone()))
                .ok();
        }
        Self::update_themes(cx);
    }

    pub fn update_themes(cx: &mut App) {
        for handle in Self::global(cx).handles() {
            handle
                .update(cx, |browser, window, cx| browser.update_theme(window, cx))
                .ok();
        }
    }

    /// Returns the tabs of the first window, and the other windows of the session.
    pub fn take_startup(cx: &mut App) -> (SessionWindow, Vec<SessionWindow>) {
        cx.update_global(|hub: &mut Self, _| {
            let urls = std::mem::take(&mut hub.startup_urls);
            let restore = hub.restore_session
                || hub
                    .tab_settings
                    .is_some_and(|settings| settings.restore_previous_session);
            let session = if hub.persist {
                Session::load()
            } else {
                hub.test_session.take()
            };
            let (mut first, rest) = match session {
                // The window that the user worked in last is last in the session. The first window takes it.
                Some(mut session) if restore && !session.windows.is_empty() => {
                    let first = session.windows.pop().unwrap_or_default();
                    (first, session.windows)
                }
                Some(session) => (SessionWindow::of_tabs(session.pinned_tabs()), Vec::new()),
                None => Default::default(),
            };
            let restored_unpinned = first.tabs.iter().any(|tab| !tab.pinned);
            if urls.is_empty() && !restored_unpinned {
                // When only pinned tabs open, add the new tab page to start from.
                first.tabs.push(SessionTab::default());
                first.active = Some(first.tabs.len() - 1);
            }
            for url in urls {
                first.tabs.push(SessionTab {
                    url,
                    ..Default::default()
                });
                first.active = Some(first.tabs.len() - 1);
            }
            (first, rest)
        })
    }

    /// Another application asked for the URLs, as when the browser is the default one. Before the first window has
    /// opened its tabs, they join the URLs that the browser started with. After, they open in the normal window that the
    /// user worked in last, or in a new window when every window is private.
    pub fn open_urls(urls: Vec<String>, cx: &mut App) {
        if urls.is_empty() {
            return;
        }
        let hub = Self::global(cx);
        let started = hub.windows.iter().any(|window| {
            window
                .handle
                .read(cx)
                .is_ok_and(|browser| !browser.is_starting())
        });
        if !started {
            cx.update_global(|hub: &mut Self, _| hub.startup_urls.extend(urls));
            return;
        }
        let normal_window = hub
            .focused
            .into_iter()
            .chain(hub.windows.iter().rev().map(|window| window.id))
            .find(|id| {
                hub.handle_of(*id)
                    .and_then(|handle| handle.read(cx).ok())
                    .is_some_and(|browser| browser.privacy() == Privacy::Normal)
            });
        match normal_window {
            Some(id) => Self::with_browser(id, cx, |browser, window, cx| {
                browser.open_urls(&urls, window, cx)
            }),
            None => Self::open_window(WindowContents::Urls(urls), cx),
        }
    }

    /// Runs `quit` when no page asks the user to stay, or the user leaves every page that does. Until then, every window
    /// keeps its tabs.
    pub fn ask_to_quit(quit: impl FnOnce(&mut App) + 'static, cx: &mut App) {
        // The caller can be inside the update of a window, which this asks too.
        cx.defer(move |cx| {
            let asking = cx.update_global(|hub: &mut Self, _| {
                let request = hub.quit_request.get_or_insert_with(|| QuitRequest {
                    asked: Vec::new(),
                    asking: None,
                    user_was_asked: false,
                    quit: Box::new(|_| {}),
                });
                request.quit = Box::new(quit);
                request.asking
            });
            match asking {
                Some(window) => Self::ask_window_to_quit(window, cx),
                None => Self::ask_next_window_to_quit(cx),
            }
        });
    }

    fn ask_next_window_to_quit(cx: &mut App) {
        let next = cx.update_global(|hub: &mut Self, _| {
            let request = hub.quit_request.as_mut()?;
            let next = hub
                .focused
                .into_iter()
                .chain(hub.windows.iter().map(|window| window.id))
                .find(|window| !request.asked.contains(window));
            request.asked.extend(next);
            request.asking = next;
            next
        });
        if let Some(window) = next {
            Self::ask_window_to_quit(window, cx);
        } else if !Self::ask_changed_pages_to_quit(cx)
            && let Some(request) = cx.global_mut::<Self>().quit_request.take()
        {
            (request.quit)(cx);
        }
    }

    /// Returns whether a window asks again, which then answers with [`Hub::window_answered_quit`].
    fn ask_changed_pages_to_quit(cx: &mut App) -> bool {
        let hub = Self::global(cx);
        if !hub
            .quit_request
            .as_ref()
            .is_some_and(|request| request.user_was_asked)
        {
            return false;
        }
        for window in hub.window_ids() {
            let asks = Self::global(cx).handle_of(window).is_some_and(|handle| {
                handle
                    .update(cx, |browser, window, cx| {
                        browser.ask_changed_pages_to_quit(window, cx)
                    })
                    .unwrap_or(false)
            });
            if asks {
                if let Some(request) = &mut cx.global_mut::<Self>().quit_request {
                    request.asking = Some(window);
                }
                return true;
            }
        }
        false
    }

    fn ask_window_to_quit(window: WindowId, cx: &mut App) {
        let asked = Self::global(cx).handle_of(window).and_then(|handle| {
            handle
                .update(cx, |browser, window, cx| {
                    browser.ask_to_leave(Leaving::Quit, window, cx);
                    browser.waits_for_a_page_to_agree()
                })
                .ok()
        });
        match (asked, &mut cx.global_mut::<Self>().quit_request) {
            (Some(waits), Some(request)) => request.user_was_asked |= waits,
            _ => Self::window_answered_quit(window, true, cx),
        }
    }

    pub fn window_answered_quit(window: WindowId, may_quit: bool, cx: &mut App) {
        let hub = cx.global_mut::<Self>();
        if hub.quit_request.as_ref().and_then(|request| request.asking) != Some(window) {
            return;
        }
        if may_quit {
            Self::ask_next_window_to_quit(cx);
        } else {
            hub.quit_request = None;
        }
    }

    /// Call this before the windows close. So the saved session keeps every window.
    pub fn quit(cx: &mut App) {
        Self::save_session(true, cx);
        cx.update_global(|hub: &mut Self, _| hub.quitting = true);
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// `None` while a window opens, or after the last one closed. A private window is left out.
    pub fn open_windows(&self, cx: &App) -> Option<Vec<SessionWindow>> {
        if self.quitting || self.windows.is_empty() {
            return None;
        }
        let mut windows = Vec::new();
        for window in &self.windows {
            let browser = window.handle.read(cx).ok()?;
            if browser.is_starting() {
                return None;
            }
            windows.extend(browser.session_window());
        }
        Some(windows)
    }

    /// When `now` is `false`, the save runs in the background. The hub does not save a session with no windows. So the
    /// last window to close stays in the saved session, and it opens again with the browser.
    fn save_session(now: bool, cx: &mut App) {
        let hub = Self::global(cx);
        if !hub.running || hub.quitting || !hub.persist {
            return;
        }
        // The window that the user works in goes last. So it is in front after a restore.
        let mut windows: Vec<&BrowserWindow> = hub.windows.iter().collect();
        windows.sort_by_key(|window| Some(window.id) == hub.focused);
        let windows: Vec<SessionWindow> = windows
            .into_iter()
            .filter_map(|window| window.handle.read(cx).ok()?.session_window())
            .collect();
        if windows.is_empty() {
            return;
        }
        let json = Session { windows }.to_json();
        if hub.saved_session.as_ref() == Some(&json) {
            return;
        }
        cx.update_global(|hub: &mut Self, _| hub.saved_session = Some(json.clone()));
        if now {
            Session::save_json(&json);
        } else {
            cx.background_spawn(async move { Session::save_json(&json) })
                .detach();
        }
    }

    fn handle_of(&self, id: WindowId) -> Option<WindowHandle<Browser>> {
        self.windows
            .iter()
            .find(|window| window.id == id)
            .map(|window| window.handle)
    }

    /// In the order that the windows opened.
    pub fn handles(&self) -> Vec<WindowHandle<Browser>> {
        self.windows.iter().map(|window| window.handle).collect()
    }

    pub fn focused_window(&self) -> Option<WindowHandle<Browser>> {
        self.focused_handle()
    }

    pub fn window(&self, id: WindowId) -> Option<WindowHandle<Browser>> {
        self.handle_of(id)
    }

    /// In the order that the windows opened.
    pub fn window_ids(&self) -> Vec<WindowId> {
        self.windows.iter().map(|window| window.id).collect()
    }

    fn focused_handle(&self) -> Option<WindowHandle<Browser>> {
        self.focused
            .and_then(|id| self.handle_of(id))
            .or_else(|| self.windows.last().map(|window| window.handle))
    }

    /// Brings the tab and its window to the front.
    pub fn show_tab(tab: TabId, cx: &mut App) {
        if let Some(handle) = Self::owner_of(tab, cx) {
            handle
                .update(cx, |browser, window, cx| browser.show_tab(tab, window, cx))
                .ok();
        }
    }

    /// The display of the tab's window.
    pub fn display_of_tab(tab: TabId, cx: &mut App) -> Option<gpui::DisplayId> {
        Self::owner_of(tab, cx)?
            .update(cx, |_, window, cx| {
                window.display(cx).map(|display| display.id())
            })
            .ok()
            .flatten()
    }

    /// The tab can also be an extension popup of the browser.
    fn owner_of(tab: TabId, cx: &App) -> Option<WindowHandle<Browser>> {
        Self::global(cx)
            .windows
            .iter()
            .find(|window| {
                window
                    .handle
                    .read(cx)
                    .is_ok_and(|browser| browser.has_tab(tab))
            })
            .map(|window| window.handle)
    }

    fn send(handle: Option<WindowHandle<Browser>>, event: EngineEvent, cx: &mut App) {
        if let Some(handle) = handle {
            handle
                .update(cx, |browser, window, cx| {
                    browser.handle_engine_event(event, window, cx)
                })
                .ok();
        }
    }

    fn send_to_window(id: WindowId, event: EngineEvent, cx: &mut App) {
        Self::send(Self::global(cx).handle_of(id), event, cx);
    }

    fn send_to_focused(event: EngineEvent, cx: &mut App) {
        Self::send(Self::global(cx).focused_handle(), event, cx);
    }

    fn send_to_owner(tab: TabId, event: EngineEvent, cx: &mut App) {
        if PictureInPicture::has_window(tab, cx) {
            PictureInPicture::send_tab_event(tab, event, cx);
            return;
        }
        match Self::owner_of(tab, cx) {
            Some(handle) => Self::send(Some(handle), event, cx),
            None => {
                // The tab is gone, or it moves to another window. The engine keeps a frame in its slot until the shell
                // takes it. So take the frame here.
                if let (EngineEvent::FrameReady(tab), Some(engine)) =
                    (&event, &Self::global(cx).engine)
                {
                    engine.take_frame(*tab);
                }
            }
        }
    }

    fn broadcast(event: impl Fn() -> EngineEvent, cx: &mut App) {
        for handle in Self::global(cx).handles() {
            Self::send(Some(handle), event(), cx);
        }
    }

    pub fn dispatch(event: EngineEvent, cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        crate::browser::Automation::record(&event, cx);
        if let EngineEvent::ScriptResult {
            request_id, text, ..
        } = &event
            && crate::browser::Automation::take_script_result(*request_id, text, cx)
        {
            return;
        }
        match event {
            EngineEvent::Ready(result) => {
                if let Err(error) = &result {
                    // Another Lazybird has the profile. It opened the pages that this one was asked to open. So this
                    // one quits.
                    if error.starts_with("Lazybird is already running") {
                        log::info!("{error}");
                        cx.quit();
                        return;
                    }
                    log::error!("The engine did not start: {error}");
                }
                cx.update_global(|hub: &mut Self, _| {
                    hub.running = result.is_ok();
                    if let Err(error) = &result {
                        hub.engine_failure = Some(error.clone().into());
                    }
                    if let (Some(engine), Some(focused)) = (&hub.engine, hub.focused) {
                        engine.set_focused_window(focused);
                    }
                });
                Self::broadcast(|| EngineEvent::Ready(result.clone()), cx);
                if result.is_ok() {
                    SyncClient::engine_started(cx);
                }
            }
            EngineEvent::Stopped(exit_code) => {
                cx.update_global(|hub: &mut Self, _| hub.running = false);
                Self::broadcast(|| EngineEvent::Stopped(exit_code), cx);
            }
            EngineEvent::TabOpened {
                window: Some(window),
                ..
            } => Self::send_to_window(window, event, cx),
            // No window has the same privacy as the tab. So the tab gets a window of its own.
            EngineEvent::TabOpened {
                window: None,
                tab,
                activate,
                is_private,
                ..
            } => Self::open_window_with_privacy(
                WindowContents::OpenedTab { tab, activate },
                Privacy::of(is_private),
                cx,
            ),
            EngineEvent::RemoteLayerChanged(window, _)
            | EngineEvent::SplitLayerChanged(window, _)
            | EngineEvent::ExtensionPopupLayerChanged(window, _)
            | EngineEvent::ExtensionSidebarLayerChanged(window, _)
            | EngineEvent::ExtensionSidebarOpened { window, .. }
            | EngineEvent::ExtensionSidebars { window, .. }
            | EngineEvent::ExtensionColors { window, .. } => {
                Self::send_to_window(window, event, cx)
            }
            EngineEvent::AppearanceSettings(settings) => {
                cx.update_global(|hub: &mut Self, _| {
                    hub.appearance_settings = Some(settings.clone())
                });
                Self::broadcast(|| EngineEvent::AppearanceSettings(settings.clone()), cx);
            }
            EngineEvent::DevToolsChanged(port) => {
                cx.update_global(|hub: &mut Self, _| hub.devtools_port = port);
                Self::send_to_focused(event, cx);
            }
            EngineEvent::WelcomeSettings(settings) => {
                cx.update_global(|hub: &mut Self, _| hub.welcome_settings = Some(settings.clone()));
                Self::broadcast(|| EngineEvent::WelcomeSettings(settings.clone()), cx);
            }
            EngineEvent::TabSettings(settings) => {
                let settings = Self::with_tab_defaults(settings, cx);
                cx.update_global(|hub: &mut Self, _| hub.tab_settings = Some(settings));
                Self::broadcast(|| EngineEvent::TabSettings(settings), cx);
            }
            EngineEvent::NewTabPage(url) => {
                let page = (!url.is_empty() && url != crate::browser::NEW_TAB_PAGE_URL)
                    .then(|| SharedString::from(url));
                cx.update_global(|hub: &mut Self, _| hub.custom_new_tab_page = page);
            }
            EngineEvent::ExtensionKeywords(keywords) => {
                cx.update_global(|hub: &mut Self, _| {
                    hub.extension_keywords.clone_from(&keywords);
                });
                Self::broadcast(|| EngineEvent::ExtensionKeywords(keywords.clone()), cx);
            }
            EngineEvent::ExtensionActions {
                window,
                actions,
                has_extensions,
            } => {
                cx.update_global(|hub: &mut Self, _| {
                    hub.extension_actions = Some((actions.clone(), has_extensions))
                });
                let event = || EngineEvent::ExtensionActions {
                    window,
                    actions: actions.clone(),
                    has_extensions,
                };
                match window {
                    Some(window) => Self::send_to_window(window, event(), cx),
                    None => Self::broadcast(event, cx),
                }
            }
            EngineEvent::TopSites(pages) => {
                Self::broadcast(|| EngineEvent::TopSites(pages.clone()), cx)
            }
            EngineEvent::SiteDetails { address, page } => Self::broadcast(
                || EngineEvent::SiteDetails {
                    address: address.clone(),
                    page: page.clone(),
                },
                cx,
            ),
            EngineEvent::BookmarksChanged(items) => {
                Self::global(cx).bookmarks.borrow_mut().set_items(items);
                for handle in Self::global(cx).handles() {
                    handle
                        .update(cx, |browser, window, cx| {
                            browser.bookmarks_changed(window, cx)
                        })
                        .ok();
                }
            }
            EngineEvent::BookmarksToSync(json) => SyncClient::bookmarks_changed(json, cx),
            EngineEvent::HistoryPages { query, pages } => {
                SyncClient::history_pages(query, pages, cx)
            }
            EngineEvent::HistoryRemoved {
                urls,
                cleared_since,
            } => SyncClient::history_removed(urls, cleared_since, cx),
            EngineEvent::BookmarkIcon { hash, icon } => {
                Self::global(cx).bookmarks.borrow_mut().add_icon(hash, icon)
            }
            EngineEvent::DownloadChanged(download) => {
                let downloads = Self::global(cx).downloads.clone();
                let extension_file = crate::browser::is_firefox_add_on_file(&download.url)
                    .then(|| download.path.clone());
                let progress = downloads.update(cx, |downloads, cx| downloads.update(download, cx));
                if progress.finished
                    && let Some(path) = extension_file
                    && let Some(engine) = &Self::global(cx).engine
                {
                    engine.install_extension(&path);
                }
                if progress.started
                    && let Some(handle) = Self::global(cx).focused_handle()
                {
                    handle
                        .update(cx, |browser, window, cx| {
                            browser.open_downloads_panel(window, cx)
                        })
                        .ok();
                }
            }
            EngineEvent::ReadClipboard(request) => {
                let item = cx.read_clipboard(ClipboardKind::Standard);
                let text = item.as_ref().and_then(|item| item.text());
                let web_custom_data = item.as_ref().and_then(web_custom_data_of);
                if let Some(engine) = &Self::global(cx).engine {
                    engine.clipboard_read(request, text, web_custom_data);
                }
            }
            EngineEvent::WriteClipboard(content) => cx.write_clipboard(
                ClipboardKind::Standard,
                match content {
                    ClipboardContent::Text {
                        text,
                        web_custom_data: None,
                    } => ClipboardItem::new_string(text),
                    ClipboardContent::Text {
                        text,
                        web_custom_data: Some(web_custom_data),
                    } => ClipboardItem::new_string_with_json_metadata(
                        text,
                        CopiedTextMetadata { web_custom_data },
                    ),
                    ClipboardContent::Png(png) => {
                        ClipboardItem::new_image(&Image::from_bytes(ImageFormat::PNG, png))
                    }
                },
            ),
            EngineEvent::DownloadRemoved(id) => {
                let downloads = Self::global(cx).downloads.clone();
                downloads.update(cx, |downloads, cx| downloads.remove(id, cx));
            }
            // Another window can have the focus since the prompt showed.
            EngineEvent::ExtensionPermissionPromptWithdrawn(request) => Self::broadcast(
                || EngineEvent::ExtensionPermissionPromptWithdrawn(request),
                cx,
            ),
            // The user clicked in the page of the bookmarks, so the focused window shows it.
            EngineEvent::BookmarksPage(..)
            | EngineEvent::ChooseSavePath { .. }
            | EngineEvent::DownloadFinished { .. }
            | EngineEvent::Error(_)
            | EngineEvent::Suggestions { .. }
            | EngineEvent::ChooseExtensionFile
            | EngineEvent::ExtensionPrompt(_)
            | EngineEvent::OpenDownloadedFile { .. }
            | EngineEvent::Notice { .. } => Self::send_to_focused(event, cx),
            EngineEvent::ExtensionPopup(ref change) => {
                Self::send_to_owner(change.owner_tab, event, cx)
            }
            EngineEvent::PictureInPicture(change) => PictureInPicture::dispatch(change, cx),
            EngineEvent::TabClosed(tab)
            | EngineEvent::CloseAnswered { tab, .. }
            | EngineEvent::ExtensionSidebarVisibility { tab, .. }
            | EngineEvent::ExtensionSidebarClosed(tab)
            | EngineEvent::TabDiscarded(tab)
            | EngineEvent::ShowTab(tab)
            | EngineEvent::ActivateTab(tab)
            | EngineEvent::TabSuccessor { tab, .. }
            | EngineEvent::TitleChanged(tab, _)
            | EngineEvent::UrlChanged { tab, .. }
            | EngineEvent::LoadingChanged(tab, _)
            | EngineEvent::NavigationChanged { tab, .. }
            | EngineEvent::FrameReady(tab)
            | EngineEvent::FaviconChanged(tab, _)
            | EngineEvent::CursorChanged(tab, _)
            | EngineEvent::PageBackgroundChanged(tab, _)
            | EngineEvent::PageCrashChanged(tab, _)
            | EngineEvent::LinkHovered(tab, _)
            | EngineEvent::ContextMenu(tab, _)
            | EngineEvent::ExtensionMenuChanged { tab, .. }
            | EngineEvent::ExtensionMenuIcons { tab, .. }
            | EngineEvent::ExtensionSuggestions { tab, .. }
            | EngineEvent::SelectDropdown(tab, _)
            | EngineEvent::SelectDropdownClosed(tab)
            | EngineEvent::SwipeAvailable { tab, .. }
            | EngineEvent::FindResult { tab, .. }
            | EngineEvent::SessionHistory { tab, .. }
            | EngineEvent::ScriptResult { tab, .. }
            | EngineEvent::TabPreview(tab, _)
            | EngineEvent::Dialog(tab, _)
            | EngineEvent::FilePicker { tab, .. }
            | EngineEvent::DatePicker(tab, _)
            | EngineEvent::QuestionWithdrawn(tab, _)
            | EngineEvent::ColorPicker(tab, ..)
            | EngineEvent::PermissionPrompt(tab, _)
            | EngineEvent::PermissionPromptCancelled { tab, .. }
            | EngineEvent::InputMethodState(tab, _)
            | EngineEvent::ZoomChanged(tab, _)
            | EngineEvent::ValidationMessage { tab, .. }
            | EngineEvent::TooltipChanged { tab, .. }
            | EngineEvent::TabIndicators { tab, .. }
            | EngineEvent::DisplaySharing { tab, .. }
            | EngineEvent::ExternalUrlConfirmation(tab, _)
            | EngineEvent::Authentication(tab, _)
            | EngineEvent::AuthenticationCancelled { tab, .. }
            | EngineEvent::DictionaryLookup(tab, _)
            | EngineEvent::AccessibilityTree(tab, _)
            | EngineEvent::AccessibilityFocus { tab, .. }
            | EngineEvent::AccessibilityAnnouncement { tab, .. }
            | EngineEvent::PointerLock { tab, .. }
            | EngineEvent::PasteConfirmation { tab, .. }
            | EngineEvent::PasteConfirmationCancelled { tab, .. }
            | EngineEvent::PasskeyPrompt(tab, _)
            | EngineEvent::PasskeyPhoneState(tab, _)
            | EngineEvent::PasskeyPromptDismissed(tab)
            | EngineEvent::SiteSettings(tab, _)
            | EngineEvent::Screenshot { tab, .. } => Self::send_to_owner(tab, event, cx),
            EngineEvent::WindowRequest(request) => crate::browser::do_window_request(request, cx),
            EngineEvent::ReopenClosedSession { request, session } => {
                crate::browser::reopen_closed_session_for_extension(request, session, cx)
            }
            EngineEvent::ForgetClosedSession {
                request,
                session,
                kind,
            } => cx.update_global(|hub: &mut Self, _| {
                let forgotten = hub.forget_closed(session, kind);
                if let Some(engine) = &hub.engine {
                    engine.closed_session_forgotten(request, forgotten);
                }
            }),
        }
    }

    fn with_tab_defaults(mut settings: TabSettings, cx: &mut App) -> TabSettings {
        let hub = Self::global(cx);
        if hub.ui_state.borrow().tab_defaults_applied {
            return settings;
        }
        settings.vertical_tabs = true;
        settings.vertical_tabs_expanded = true;
        settings.vertical_tabs_expand_on_hover = true;
        settings.restore_previous_session = true;
        if let Some(engine) = &hub.engine {
            engine.set_tab_settings(settings);
        }
        let ui_state = hub.ui_state.clone();
        ui_state.borrow_mut().tab_defaults_applied = true;
        let state = ui_state.borrow().clone();
        cx.background_spawn(async move { state.save() }).detach();
        settings
    }
}

struct NewWindow {
    privacy: Privacy,
    focus: bool,
    bounds: Option<Bounds<gpui::Pixels>>,
    request: Option<WindowForRequest>,
}

/// Which request of an extension the new window answers.
#[derive(Clone, Copy)]
pub enum OpenedWindowAnswer {
    WindowRequest(u64),
    ReopenClosedSession(u64),
}

impl OpenedWindowAnswer {
    pub fn send(self, engine: &Engine, opened: Result<WindowId, String>) {
        match self {
            Self::WindowRequest(request) => engine.window_request_done(request, opened.map(Some)),
            Self::ReopenClosedSession(request) => {
                engine.closed_session_reopened(request, opened.ok().map(ReopenedSession::Window))
            }
        }
    }
}

/// An extension's request that opens a window.
#[derive(Clone)]
pub struct WindowForRequest {
    pub answer: OpenedWindowAnswer,
    /// How the window opens.
    pub change: WindowChange,
    /// `window.close()` closes the tabs that the window opens.
    pub allow_scripts_to_close: bool,
    /// The window whose only tab moved to the new window. It closes once the new window opened, so that the app does not
    /// quit in between, as it does when its last window closes.
    pub emptied: Option<WindowHandle<Browser>>,
}

fn privacy_and_focus(privacy: Privacy, focus: bool) -> NewWindow {
    NewWindow {
        privacy,
        focus,
        bounds: None,
        request: None,
    }
}

/// Where themes come from before the hub has the real source, and in tests that give none.
struct NoThemeSource;

impl ThemeSource for NoThemeSource {
    fn search(&self, _: &str) -> anyhow::Result<Vec<crate::zed_themes::ThemeExtension>> {
        anyhow::bail!("Lazybird cannot reach Zed's extensions")
    }

    fn download(&self, _: &str) -> anyhow::Result<Vec<crate::zed_themes::ThemeFile>> {
        anyhow::bail!("Lazybird cannot reach Zed's extensions")
    }
}

fn window_options(bounds: Bounds<gpui::Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Lazybird".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(14.))),
        }),
        // The toolbar replaces the title bar, and the toolbar moves the window itself.
        app_owns_titlebar_drag: true,
        window_min_size: Some(size(px(640.), px(400.))),
        app_id: Some(crate::APP_ID.into()),
        ..Default::default()
    }
}

/// GPUI keeps the metadata of copied text to this app, so other applications see only the text.
#[derive(serde::Serialize, serde::Deserialize)]
struct CopiedTextMetadata {
    web_custom_data: Vec<u8>,
}

fn web_custom_data_of(item: &ClipboardItem) -> Option<Vec<u8>> {
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::String(text) => text
            .metadata_json::<CopiedTextMetadata>()
            .map(|metadata| metadata.web_custom_data),
        _ => None,
    })
}
