//! What the browser's windows share: the engine, whose events go to the window they are for, the downloads, the
//! bookmarks, what the browser remembers of its interface, the tabs and windows the user closed, and the session, which
//! opens again when the browser starts.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use futures::StreamExt as _;
use gpui::{
    App, AppContext as _, BorrowAppContext as _, Bounds, Entity, Global, SharedString, Task,
    TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, point, px, size,
};

use crate::{
    bookmarks::Bookmarks,
    browser::{Browser, Privacy, WindowContents},
    downloads::{Downloads, DownloadsWindow},
    engine::{
        AppearanceSettings, Engine, EngineEvent, ExtensionAction, TabId, TabSettings, WindowId,
        profile_directory,
    },
    session::{Session, SessionTab, SessionWindow},
    ui_state::UiState,
};

/// How many closed tabs and windows the browser remembers, to open again.
const MAX_CLOSED: usize = 25;
/// How often the browser saves the session, when it changed.
const SESSION_SAVE_INTERVAL: Duration = Duration::from_secs(2);

/// A tab or a window that the user closed, which they can open again.
pub enum Closed {
    Tab {
        window: WindowId,
        /// Where the tab was in its window's list.
        index: usize,
        tab: SessionTab,
    },
    Window(SessionWindow),
}

struct BrowserWindow {
    id: WindowId,
    handle: WindowHandle<Browser>,
}

pub struct Hub {
    engine: Option<Engine>,
    /// Why the engine did not start, if it did not.
    engine_failure: Option<SharedString>,
    running: bool,
    quitting: bool,
    /// The browser windows, in the order they opened.
    windows: Vec<BrowserWindow>,
    /// The window that the user works in, which the engine's events for no window in particular go to.
    focused: Option<WindowId>,
    next_window_id: WindowId,
    downloads: Entity<Downloads>,
    downloads_window: Option<WindowHandle<DownloadsWindow>>,
    bookmarks: Rc<RefCell<Bookmarks>>,
    ui_state: Rc<RefCell<UiState>>,
    /// The latest settings and toolbar buttons, which windows that open later start with.
    appearance_settings: Option<AppearanceSettings>,
    tab_settings: Option<TabSettings>,
    extension_actions: Option<(Vec<ExtensionAction>, bool)>,
    /// The port that the developer tools' server listens on, while it runs.
    devtools_port: Option<u16>,
    closed: Vec<Closed>,
    /// The session as it was saved last.
    saved_session: Option<String>,
    /// What the browser was asked to open when it started.
    startup_urls: Vec<String>,
    /// Whether the session is read from the profile and saved to it, which a test's is not.
    persist: bool,
    /// Where screenshots are saved: the downloads folder, as Ladybird finds it. A test has none, unless it sets one.
    screenshots_directory: Option<PathBuf>,
    _tasks: Vec<Task<()>>,
}

impl Global for Hub {}

impl Hub {
    /// Starts the engine and opens the first window.
    pub fn init(startup_urls: Vec<String>, cx: &mut App) {
        let (engine, engine_failure, events) = match Engine::start(&startup_urls, cx) {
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

        let bookmarks = Bookmarks::load(profile_directory().ok().as_deref());
        Self::set_global(
            engine,
            engine_failure,
            bookmarks,
            UiState::load(),
            startup_urls,
            true,
            tasks,
            cx,
        );
        Self::open_window(WindowContents::Startup, cx);
    }

    /// Starts a hub for a test, with an engine that records what it is told, and nothing read from or saved to the
    /// profile. The test opens the windows, and hands the hub the engine's events with [`Hub::dispatch`].
    #[cfg(test)]
    pub fn init_for_test(engine: Engine, cx: &mut App) {
        Self::set_global(
            Some(engine),
            None,
            Bookmarks::load(None),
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
        bookmarks: Bookmarks,
        ui_state: UiState,
        startup_urls: Vec<String>,
        persist: bool,
        tasks: Vec<Task<()>>,
        cx: &mut App,
    ) {
        let downloads = cx.new(|_| Downloads::new(engine.clone()));
        cx.set_global(Self {
            engine,
            engine_failure,
            running: false,
            quitting: false,
            windows: Vec::new(),
            focused: None,
            next_window_id: 1,
            downloads,
            downloads_window: None,
            bookmarks: Rc::new(RefCell::new(bookmarks)),
            ui_state: Rc::new(RefCell::new(ui_state)),
            appearance_settings: None,
            tab_settings: None,
            extension_actions: None,
            devtools_port: None,
            closed: Vec::new(),
            saved_session: None,
            startup_urls,
            persist,
            screenshots_directory: persist.then(downloads_directory).flatten(),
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

    pub fn tab_settings(&self) -> Option<TabSettings> {
        self.tab_settings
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

    /// Opens a browser window with these tabs.
    pub fn open_window(contents: WindowContents, cx: &mut App) {
        Self::open_window_with(contents, Privacy::Normal, true, cx);
    }

    /// Opens a browser window with these tabs, which are private if the window is.
    pub fn open_window_with_privacy(contents: WindowContents, privacy: Privacy, cx: &mut App) {
        Self::open_window_with(contents, privacy, true, cx);
    }

    /// Opens a browser window behind the one that the user works in, as the other windows of a restored session.
    pub fn open_background_window(contents: WindowContents, cx: &mut App) {
        Self::open_window_with(contents, Privacy::Normal, false, cx);
    }

    fn open_window_with(contents: WindowContents, privacy: Privacy, focus: bool, cx: &mut App) {
        let (id, count) = cx.update_global(|hub: &mut Self, _| {
            let id = hub.next_window_id;
            hub.next_window_id += 1;
            (id, hub.windows.len())
        });
        let mut bounds = Bounds::centered(None, size(px(1280.), px(840.)), cx);
        // Each window opens a little below and right of the last, so that it does not hide it exactly.
        let offset = 24. * (count % 8) as f32;
        bounds.origin += point(px(offset), px(offset));
        let options = WindowOptions {
            focus,
            ..window_options(bounds)
        };
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| Browser::new(id, contents, privacy, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                log::error!("Unable to open a window: {error:#}");
                return;
            }
            // The window that the user works in stays in front.
            if !focus && let Some(handle) = cx.update(|cx| Self::global(cx).focused_handle()) {
                handle
                    .update(cx, |_, window, _| window.activate_window())
                    .ok();
            }
        })
        .detach();
    }

    /// A browser window opened, as the browser it shows says once it starts.
    pub fn register_window(id: WindowId, handle: WindowHandle<Browser>, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| {
            hub.windows.push(BrowserWindow { id, handle });
            hub.focused.get_or_insert(id);
        });
    }

    /// The user works in this window now.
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

    /// The window closed. What it showed can open again, unless it was the last window, which the session keeps.
    pub fn window_closed(id: WindowId, contents: Option<SessionWindow>, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| {
            hub.windows.retain(|window| window.id != id);
            if hub.focused == Some(id) {
                hub.focused = hub.windows.last().map(|window| window.id);
                if let (Some(engine), Some(focused)) = (&hub.engine, hub.focused) {
                    engine.set_focused_window(focused);
                }
            }
            if !hub.quitting
                && !hub.windows.is_empty()
                && let Some(contents) = contents.filter(|contents| !contents.tabs.is_empty())
            {
                hub.push_closed(Closed::Window(contents));
            }
        });
    }

    pub fn tab_closed(window: WindowId, index: usize, tab: SessionTab, cx: &mut App) {
        cx.update_global(|hub: &mut Self, _| hub.push_closed(Closed::Tab { window, index, tab }));
    }

    fn push_closed(&mut self, closed: Closed) {
        self.closed.push(closed);
        if self.closed.len() > MAX_CLOSED {
            self.closed.remove(0);
        }
    }

    /// The tab or window that the user closed last, which they open again.
    pub fn pop_closed(cx: &mut App) -> Option<Closed> {
        cx.update_global(|hub: &mut Self, _| hub.closed.pop())
    }

    pub fn has_window(&self, id: WindowId) -> bool {
        self.windows.iter().any(|window| window.id == id)
    }

    /// The other browser windows as private as `privacy` says, with what each shows, for moving a tab to one of them.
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

    /// Does `f` to the browser of the window, and brings the window to the front.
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

    /// Shows the chrome of every window in the theme chosen for it, as after the user picks one.
    pub fn update_themes(cx: &mut App) {
        for handle in Self::global(cx).handles() {
            handle
                .update(cx, |browser, window, cx| browser.update_theme(window, cx))
                .ok();
        }
    }

    /// What the first window opens: the last session if the settings say to restore it, or else its pinned tabs, and
    /// the pages that the browser was asked to open. The session's other windows come after it.
    pub fn take_startup(cx: &mut App) -> (SessionWindow, Vec<SessionWindow>) {
        cx.update_global(|hub: &mut Self, _| {
            let urls = std::mem::take(&mut hub.startup_urls);
            let restore = hub
                .tab_settings
                .is_some_and(|settings| settings.restore_previous_session);
            let session = if hub.persist { Session::load() } else { None };
            let (mut first, rest) = match session {
                // The window that the user worked in last is the last one, which the first window takes.
                Some(mut session) if restore && !session.windows.is_empty() => {
                    let first = session.windows.pop().unwrap_or_default();
                    (first, session.windows)
                }
                Some(session) => (SessionWindow::of_tabs(session.pinned_tabs()), Vec::new()),
                // The browser kept only the pages of its pinned tabs before it kept sessions.
                None => {
                    let pinned = hub.ui_state.borrow().pinned_tabs.clone();
                    let tabs = pinned
                        .into_iter()
                        .map(|url| SessionTab {
                            url,
                            pinned: true,
                            ..Default::default()
                        })
                        .collect();
                    (SessionWindow::of_tabs(tabs), Vec::new())
                }
            };
            let restored_unpinned = first.tabs.iter().any(|tab| !tab.pinned);
            if urls.is_empty() && !restored_unpinned {
                // Pinned tabs alone leave the new tab page to start from.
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

    /// Brings the downloads window to the front, opening it if it is not open.
    pub fn show_downloads(cx: &mut App) {
        let (existing, downloads) = {
            let hub = Self::global(cx);
            (hub.downloads_window, hub.downloads.clone())
        };
        downloads.update(cx, |downloads, cx| downloads.mark_seen(cx));
        if crate::downloads::activate(existing, cx) {
            return;
        }
        let opened = crate::downloads::open(&downloads, cx);
        cx.spawn(async move |cx| match opened.await {
            Ok(window) => cx.update(|cx| {
                cx.update_global(|hub: &mut Self, _| hub.downloads_window = Some(window))
            }),
            Err(error) => log::error!("Unable to open the downloads window: {error:#}"),
        })
        .detach();
    }

    /// The browser is about to quit: saves the session as it is, with every window in it.
    pub fn quit(cx: &mut App) {
        Self::save_session(true, cx);
        cx.update_global(|hub: &mut Self, _| hub.quitting = true);
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Saves the session if it changed, in the background unless `now`. A session of no windows is not saved: the last
    /// window to close stays in it, to open again with the browser.
    fn save_session(now: bool, cx: &mut App) {
        let hub = Self::global(cx);
        if !hub.running || hub.quitting || !hub.persist {
            return;
        }
        // The window that the user works in goes last, to be in front once restored.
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

    /// The browser windows, in the order they opened.
    pub fn handles(&self) -> Vec<WindowHandle<Browser>> {
        self.windows.iter().map(|window| window.handle).collect()
    }

    /// The browser window that the user works in.
    pub fn focused_window(&self) -> Option<WindowHandle<Browser>> {
        self.focused_handle()
    }

    fn focused_handle(&self) -> Option<WindowHandle<Browser>> {
        self.focused
            .and_then(|id| self.handle_of(id))
            .or_else(|| self.windows.last().map(|window| window.handle))
    }

    /// The window whose browser has the tab, or the extension popup that is a tab.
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
        match Self::owner_of(tab, cx) {
            Some(handle) => Self::send(Some(handle), event, cx),
            None => {
                // The tab is gone, or moving to another window. A frame waits in its slot until it is taken.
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
                    // Another Zanybird has the profile, and opened the pages this one was asked to.
                    if error.starts_with("Zanybird is already running") {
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
            }
            EngineEvent::Stopped(exit_code) => {
                cx.update_global(|hub: &mut Self, _| hub.running = false);
                Self::broadcast(|| EngineEvent::Stopped(exit_code), cx);
            }
            EngineEvent::TabOpened {
                window: Some(window),
                ..
            } => Self::send_to_window(window, event, cx),
            // No window is as private as the tab, which gets one of its own.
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
            | EngineEvent::ExtensionPopupLayerChanged(window, _) => {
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
            EngineEvent::TabSettings(settings) => {
                let settings = Self::migrate_tab_settings(settings, cx);
                cx.update_global(|hub: &mut Self, _| hub.tab_settings = Some(settings));
                Self::broadcast(|| EngineEvent::TabSettings(settings), cx);
            }
            EngineEvent::ExtensionActions {
                actions,
                has_extensions,
            } => {
                cx.update_global(|hub: &mut Self, _| {
                    hub.extension_actions = Some((actions.clone(), has_extensions))
                });
                Self::broadcast(
                    || EngineEvent::ExtensionActions {
                        actions: actions.clone(),
                        has_extensions,
                    },
                    cx,
                );
            }
            EngineEvent::TopSites(pages) => {
                Self::broadcast(|| EngineEvent::TopSites(pages.clone()), cx)
            }
            EngineEvent::DownloadChanged(download) => {
                let downloads = Self::global(cx).downloads.clone();
                downloads.update(cx, |downloads, cx| downloads.update(download, cx));
            }
            EngineEvent::DownloadRemoved(id) => {
                let downloads = Self::global(cx).downloads.clone();
                downloads.update(cx, |downloads, cx| downloads.remove(id, cx));
            }
            EngineEvent::ChooseSavePath { .. }
            | EngineEvent::DownloadFinished { .. }
            | EngineEvent::Error(_)
            | EngineEvent::Suggestions { .. }
            | EngineEvent::ChooseExtensionFile
            | EngineEvent::ExtensionPrompt(_)
            | EngineEvent::Notice { .. } => Self::send_to_focused(event, cx),
            EngineEvent::ExtensionPopup { owner_tab, .. } => {
                Self::send_to_owner(owner_tab, event, cx)
            }
            EngineEvent::TabClosed(tab)
            | EngineEvent::TitleChanged(tab, _)
            | EngineEvent::UrlChanged(tab, _)
            | EngineEvent::LoadingChanged(tab, _)
            | EngineEvent::NavigationChanged { tab, .. }
            | EngineEvent::FrameReady(tab)
            | EngineEvent::FaviconChanged(tab, _)
            | EngineEvent::CursorChanged(tab, _)
            | EngineEvent::LinkHovered(tab, _)
            | EngineEvent::ContextMenu(tab, _)
            | EngineEvent::SelectDropdown(tab, _)
            | EngineEvent::SelectDropdownClosed(tab)
            | EngineEvent::SwipeAvailable { tab, .. }
            | EngineEvent::FindResult { tab, .. }
            | EngineEvent::ScriptResult { tab, .. }
            | EngineEvent::TabPreview(tab, _)
            | EngineEvent::Dialog(tab, _)
            | EngineEvent::FilePicker { tab, .. }
            | EngineEvent::DatePicker(tab, _)
            | EngineEvent::ColorPicker(tab, _)
            | EngineEvent::PermissionPrompt(tab, _)
            | EngineEvent::PermissionPromptCancelled { tab, .. }
            | EngineEvent::InputMethodState(tab, _)
            | EngineEvent::ZoomChanged(tab, _)
            | EngineEvent::ValidationMessage { tab, .. }
            | EngineEvent::TooltipChanged { tab, .. }
            | EngineEvent::TabIndicators { tab, .. }
            | EngineEvent::ExternalUrlConfirmation(tab, _)
            | EngineEvent::PasteConfirmation { tab, .. }
            | EngineEvent::PasteConfirmationCancelled { tab, .. }
            | EngineEvent::PasskeyPrompt(tab, _)
            | EngineEvent::PasskeyPhoneState(tab, _)
            | EngineEvent::PasskeyPromptDismissed(tab)
            | EngineEvent::SiteSettings(tab, _)
            | EngineEvent::Screenshot { tab, .. } => Self::send_to_owner(tab, event, cx),
        }
    }

    /// Ladybird does not restore the previous session unless its settings say to, which Zanybird says once, as it did
    /// before the settings had a say.
    fn migrate_tab_settings(mut settings: TabSettings, cx: &mut App) -> TabSettings {
        let hub = Self::global(cx);
        if hub.ui_state.borrow().session_restore_migrated {
            return settings;
        }
        let ui_state = hub.ui_state.clone();
        ui_state.borrow_mut().session_restore_migrated = true;
        settings.restore_previous_session = true;
        if let Some(engine) = &hub.engine {
            engine.set_tab_settings(settings);
        }
        let state = ui_state.borrow().clone();
        cx.background_spawn(async move { state.save() }).detach();
        settings
    }
}

fn window_options(bounds: Bounds<gpui::Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Zanybird".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(15.))),
        }),
        // The toolbar stands in for the title bar, and moves the window itself.
        app_owns_titlebar_drag: true,
        window_min_size: Some(size(px(640.), px(400.))),
        ..Default::default()
    }
}

/// The downloads folder, as Ladybird finds it: what `XDG_DOWNLOAD_DIR` names, or else the one in the home folder.
fn downloads_directory() -> Option<PathBuf> {
    std::env::var_os("XDG_DOWNLOAD_DIR")
        .filter(|directory| !directory.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads")))
}
