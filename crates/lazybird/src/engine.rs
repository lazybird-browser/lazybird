//! The engine runs on its own thread. Commands to it can come from any thread.
//!
//! Events come back in order, except frames. The engine keeps only the newest frame of each tab, until the shell takes
//! it with [`Engine::take_frame`]. So a slow shell skips frames and does not fall behind.

use std::{
    collections::HashMap,
    ffi::{CString, c_char, c_void},
    num::NonZeroU32,
    path::{Path, PathBuf},
    slice,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context as _, Result};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{App, CursorStyle};
use ladybird_sys as sys;
use parking_lot::{Condvar, Mutex};

mod callbacks;
mod command;
mod events;
mod held_keys;
mod omnibox;

pub use command::Command;
pub use events::*;
pub use omnibox::{Omnibox, OmniboxEvent};

use crate::{
    bookmarks::BookmarkId,
    profile::{create_profile_directory, profile_directory},
    sync::history::{HistoryChanges, TimeRange},
};
use callbacks::callbacks;
use command::run;
use held_keys::HeldKeys;

pub type TabId = sys::LbTabId;
pub type WindowId = sys::LbWindowId;

/// The engine's callbacks use this. It must live as long as the engine runs.
struct Shared {
    events: UnboundedSender<EngineEvent>,
    frames: Mutex<HashMap<TabId, Frame>>,
}

impl Shared {
    fn send(&self, event: EngineEvent) {
        // The send fails only when the shell is gone. The engine stops soon after, so the error does not matter.
        self.events.unbounded_send(event).ok();
    }
}

/// A closed tab or window as extensions see it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedSession {
    pub id: ClosedSessionId,
    /// In milliseconds since 1970.
    pub closed_at: i64,
    #[serde(flatten)]
    pub contents: ClosedSessionContents,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum ClosedSessionContents {
    Tab {
        tab: Option<TabId>,
        url: String,
        window: WindowId,
        index: usize,
        pinned: bool,
    },
    Window {
        maximized: bool,
        tabs: Vec<TabOfClosedWindow>,
    },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct TabOfClosedWindow {
    pub tab: Option<TabId>,
    pub url: String,
    pub pinned: bool,
    pub active: bool,
}

/// What came back when an extension reopened a closed session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReopenedSession {
    Tab(TabId),
    Window(WindowId),
}

/// What the engine does with the history of a tab that closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosedTabHistory {
    /// The user can reopen the tab, which then comes back with its history.
    Keep,
    Forget,
}

/// The app ends after this time even when the engine still saves its data.
const QUIT_TIMEOUT: Duration = Duration::from_secs(5);

/// Whether `lb_engine_run` returned.
static STOPPED: Mutex<bool> = Mutex::new(false);
static STOPPED_CHANGED: Condvar = Condvar::new();

/// The shell waits this long for the engine's answer while it opens a menu.
const UNLOAD_CHECK_TIMEOUT_MS: u32 = 100;

/// The shell waits this long for the engine's answer before it closes a tab.
const CLOSE_CHECK_TIMEOUT_MS: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnloadCheck {
    /// Unloading the tab also unloads the other tabs that its process shows, so that the process ends.
    Unloads { other_tabs: usize },
    /// The tab can't unload now, or unloading it would end no process.
    Kept,
    /// The engine did not answer in time.
    Unknown,
}

#[derive(Clone)]
enum Backend {
    Ladybird(Arc<Shared>),
    #[cfg(test)]
    Recorder(Arc<Recorder>),
}

#[derive(Clone)]
pub struct Engine {
    backend: Backend,
    held_keys: Arc<Mutex<HeldKeys>>,
}

#[cfg(test)]
#[derive(Default)]
pub struct Recorder {
    commands: Mutex<Vec<Command>>,
    next_tab: std::sync::atomic::AtomicU64,
    /// The frames that a test made, for the window to take as it takes the real engine's.
    frames: Mutex<HashMap<TabId, Frame>>,
    /// What `unload_check` answers for a tab. Other tabs unload alone.
    unload_checks: Mutex<HashMap<TabId, UnloadCheck>>,
    /// The tabs whose pages may ask the user to stay.
    tabs_that_ask: Mutex<std::collections::HashSet<TabId>>,
    /// The tabs whose pages changed after they let the user leave.
    changed_tabs: Mutex<std::collections::HashSet<TabId>>,
}

#[cfg(test)]
impl Recorder {
    /// The window takes the frame when it gets [`EngineEvent::FrameReady`] for the tab.
    pub fn put_frame(&self, tab: TabId, frame: Frame) {
        self.frames.lock().insert(tab, frame);
    }

    pub fn take(&self) -> Vec<Command> {
        std::mem::take(&mut self.commands.lock())
    }

    pub fn set_unload_check(&self, tab: TabId, check: UnloadCheck) {
        self.unload_checks.lock().insert(tab, check);
    }

    pub fn set_asks_before_closing(&self, tab: TabId) {
        self.tabs_that_ask.lock().insert(tab);
    }

    pub fn set_still_agrees_to_close(&self, tab: TabId, agrees: bool) {
        let mut changed_tabs = self.changed_tabs.lock();
        if agrees {
            changed_tabs.remove(&tab);
        } else {
            changed_tabs.insert(tab);
        }
    }
}

/// A size or a position in the page, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSize {
    pub width: u32,
    pub height: u32,
}

/// What extensions see of a window. The shell reports it at each change.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowReport {
    pub focused: bool,
    /// The window closes. It reports nothing after this.
    pub closing: bool,
    pub state: WindowState,
    /// The frame of the window in points of the screen: x, y, width and height.
    pub bounds: (i32, i32, i32, i32),
    /// In the order of the tab strip.
    pub tabs: Vec<TabId>,
    /// The index in `tabs` of the tab that the window shows.
    pub current_tab: Option<usize>,
    /// The tab that the user moved, when a move made this report.
    pub moved_tab: Option<TabId>,
    /// What an extension put before the page's title in the window's title.
    pub title_preface: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowState {
    Normal,
    Maximized,
    Fullscreen,
}

/// The display that a window is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowDisplay {
    /// The display's ID as the engine's Compositor knows it, which only macOS has: the `CGDirectDisplayID`, whose
    /// display link times the frames.
    pub id: Option<u64>,
    pub refresh_rate: f64,
    /// The part of the display that windows can use, in CSS pixels.
    pub screen_size: (u32, u32),
}

/// A pane of a window's page area. The engine shows each pane through a page host of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Main,
    Split,
}

impl Engine {
    /// The engine sends [`EngineEvent::Ready`] when it can take commands. `urls` are the URLs that the browser was
    /// asked to open. If another Lazybird already uses the profile, that Lazybird opens them instead.
    /// `browser_shortcuts` are those that no extension gets by default, written as in an extension's manifest.
    pub fn start(
        urls: &[String],
        browser_shortcuts: Vec<String>,
        cx: &App,
    ) -> Result<(Self, UnboundedReceiver<EngineEvent>)> {
        let profile_directory = profile_directory()?;
        create_profile_directory(&profile_directory).with_context(|| {
            format!(
                "creating the profile directory {}",
                profile_directory.display()
            )
        })?;

        let (sender, receiver) = unbounded();
        let shared = Arc::new(Shared {
            events: sender,
            frames: Mutex::new(HashMap::new()),
        });

        let app_directory = CString::new(
            ladybird_app_directory()
                .into_os_string()
                .into_encoded_bytes(),
        )
        .context("the Ladybird directory has a NUL")?;
        let profile_directory =
            CString::new(profile_directory.into_os_string().into_encoded_bytes())
                .context("the profile directory has a NUL")?;
        // Some of the engine's options turn its protections off, such as `--disable-sandbox`. So a release build takes
        // none from the environment.
        let ladybird_arguments = if cfg!(debug_assertions) {
            std::env::var("LAZYBIRD_LADYBIRD_ARGS").unwrap_or_default()
        } else {
            String::new()
        };
        let mut extra_arguments: Vec<CString> = ladybird_arguments
            .split_whitespace()
            .filter_map(|argument| CString::new(argument).ok())
            .collect();
        // Ladybird reads the URLs only to give them to another browser that uses the profile, if one exists.
        if !urls.is_empty() {
            extra_arguments.push(c"--".to_owned());
            extra_arguments.extend(
                urls.iter()
                    .filter_map(|url| CString::new(url.as_str()).ok()),
            );
        }

        let browser_shortcuts: Vec<CString> = browser_shortcuts
            .into_iter()
            .filter_map(|shortcut| CString::new(shortcut).ok())
            .collect();

        let context = Arc::into_raw(shared.clone()) as usize;
        cx.background_executor()
            .dedicated()
            .name("ladybird")
            .spawn(move |_| async move {
                let extra_argument_pointers: Vec<*const c_char> = extra_arguments
                    .iter()
                    .map(|argument| argument.as_ptr())
                    .collect();
                let browser_shortcut_pointers: Vec<*const c_char> = browser_shortcuts
                    .iter()
                    .map(|shortcut| shortcut.as_ptr())
                    .collect();
                let config = sys::LbConfig {
                    ladybird_app_directory: app_directory.as_ptr(),
                    profile_directory: profile_directory.as_ptr(),
                    extra_arguments: extra_argument_pointers.as_ptr(),
                    extra_argument_count: extra_argument_pointers.len(),
                    browser_shortcuts: browser_shortcut_pointers.as_ptr(),
                    browser_shortcut_count: browser_shortcut_pointers.len(),
                };
                let callbacks = callbacks(context as *mut c_void);
                // SAFETY: The strings of the config and the context outlive the call. The call returns only after the
                // engine stops. Then the engine does not call back again.
                let exit_code = unsafe { sys::lb_engine_run(&config, &callbacks) };
                // SAFETY: The context came from `Arc::into_raw` above. The engine no longer uses it.
                let shared = unsafe { Arc::from_raw(context as *const Shared) };
                *STOPPED.lock() = true;
                STOPPED_CHANGED.notify_all();
                shared.send(EngineEvent::Stopped(exit_code));
            })
            .detach();

        Ok((
            Self {
                backend: Backend::Ladybird(shared),
                held_keys: Arc::default(),
            },
            receiver,
        ))
    }

    #[cfg(test)]
    pub fn recording() -> (Self, Arc<Recorder>) {
        let recorder = Arc::new(Recorder {
            commands: Mutex::default(),
            next_tab: 1.into(),
            frames: Mutex::default(),
            unload_checks: Mutex::default(),
            tabs_that_ask: Mutex::default(),
            changed_tabs: Default::default(),
        });
        (
            Self {
                backend: Backend::Recorder(recorder.clone()),
                held_keys: Arc::default(),
            },
            recorder,
        )
    }

    fn send(&self, command: Command) {
        match &self.backend {
            Backend::Ladybird(shared) => run(shared, command),
            #[cfg(test)]
            Backend::Recorder(recorder) => recorder.commands.lock().push(command),
        }
    }

    pub fn allocate_tab_id(&self) -> TabId {
        match &self.backend {
            Backend::Ladybird(_) => sys::lb_allocate_tab_id(),
            #[cfg(test)]
            Backend::Recorder(recorder) => recorder
                .next_tab
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    /// The tabs of a private window use the private session.
    pub fn open_window(&self, window: WindowId, is_private: bool) {
        self.send(Command::OpenWindow { window, is_private });
    }

    /// Call this after the tabs of the window closed.
    pub fn close_window(&self, window: WindowId) {
        self.send(Command::CloseWindow(window));
    }

    /// The window gets what extensions stored on the closed window. Call this after the window's first report.
    pub fn restore_closed_window(&self, closed_window: WindowId, window: WindowId) {
        self.send(Command::RestoreClosedWindow {
            closed_window,
            window,
        });
    }

    pub fn forget_closed_window(&self, closed_window: WindowId) {
        self.send(Command::ForgetClosedWindow(closed_window));
    }

    /// The engine puts tabs that come from elsewhere in the focused window.
    pub fn set_focused_window(&self, window: WindowId) {
        self.send(Command::SetFocusedWindow(window));
    }

    /// The pages of the window render at the display's rate, in step with it where the engine can follow the display.
    pub fn set_window_display(&self, window: WindowId, display: WindowDisplay) {
        self.send(Command::SetWindowDisplay { window, display });
    }

    /// Extensions see the window as the report says.
    pub fn report_window(&self, window: WindowId, report: WindowReport) {
        self.send(Command::ReportWindow { window, report });
    }

    /// Answers the [`EngineEvent::WindowRequest`] after the reports of the windows that it changed. A request that opened
    /// a window answers with the window, after the window's first report.
    pub fn window_request_done(&self, request: u64, result: Result<Option<WindowId>, String>) {
        self.send(Command::WindowRequestDone { request, result });
    }

    /// The tab stays hidden until the other window shows it.
    pub fn move_tab_to_window(&self, tab: TabId, window: WindowId) {
        self.send(Command::MoveTabToWindow { tab, window });
    }

    /// Lets `window.close()` close the tab, as in a tab that a page opened.
    pub fn allow_scripts_to_close(&self, tab: TabId) {
        self.send(Command::AllowScriptsToClose(tab));
    }

    /// An empty `text` opens the new tab page.
    #[allow(clippy::too_many_arguments)]
    pub fn create_tab(
        &self,
        tab: TabId,
        window: WindowId,
        text: &str,
        destination_kind: LocationBarDestination,
        size: DeviceSize,
        scale_factor: f32,
        active: bool,
    ) {
        self.send(Command::CreateTab {
            tab,
            window,
            text: text.to_owned(),
            destination_kind,
            size,
            scale_factor,
            active,
        });
    }

    pub fn close_tab(&self, tab: TabId, history: ClosedTabHistory) {
        self.held_keys.lock().forget(tab);
        self.send(Command::CloseTab { tab, history });
    }

    /// The tab that `create_tab` opens later with the ID `tab` comes back with the history of the closed tab.
    pub fn restore_closed_tab_history(&self, closed_tab: TabId, tab: TabId) {
        self.send(Command::RestoreClosedTabHistory { closed_tab, tab });
    }

    /// The closed tabs and windows that extensions see, the last closed first.
    pub fn set_closed_sessions(&self, sessions: Vec<ClosedSession>) {
        self.send(Command::SetClosedSessions(sessions));
    }

    /// Answers the [`EngineEvent::ReopenClosedSession`] after `create_tab` for the tab, or after the first report of the
    /// window. `None` when nothing reopened.
    pub fn closed_session_reopened(&self, request: u64, reopened: Option<ReopenedSession>) {
        self.send(Command::ClosedSessionReopened { request, reopened });
    }

    /// Answers the [`EngineEvent::ForgetClosedSession`].
    pub fn closed_session_forgotten(&self, request: u64, forgotten: bool) {
        self.send(Command::ClosedSessionForgotten { request, forgotten });
    }

    /// The tab that `create_tab` opens later with the ID `tab` starts as a copy of `source`, with its history.
    pub fn copy_tab(&self, source: TabId, tab: TabId) {
        self.send(Command::CopyTab { source, tab });
    }

    /// The engine keeps the history of the tab, which must be in a normal window, in the profile under `key`, below
    /// 2^63. A tab that `create_tab` opens with a key that has a kept history comes back with that history.
    pub fn set_tab_history_key(&self, tab: TabId, key: u64) {
        self.send(Command::SetTabHistoryKey { tab, key });
    }

    /// The profile keeps the histories of these keys only, the keys of the session.
    pub fn keep_tab_histories(&self, keys: Vec<u64>) {
        self.send(Command::KeepTabHistories(keys));
    }

    pub fn forget_closed_tab_history(&self, tab: TabId) {
        self.send(Command::ForgetClosedTabHistory(tab));
    }

    pub fn set_tab_pinned(&self, tab: TabId, pinned: bool) {
        self.send(Command::SetTabPinned { tab, pinned });
    }

    /// The tab must be hidden. The engine answers with `TabDiscarded`, or with a `Notice` that says why it cannot.
    pub fn unload_tab(&self, tab: TabId) {
        self.send(Command::UnloadTab(tab));
    }

    /// Waits briefly for the engine to say whether the page of the tab may ask the user to stay when the tab closes.
    /// Without an answer, it may.
    pub fn may_ask_before_closing(&self, tab: TabId) -> bool {
        match &self.backend {
            Backend::Ladybird(_) => sys::lb_tab_may_ask_before_closing(tab, CLOSE_CHECK_TIMEOUT_MS),
            #[cfg(test)]
            Backend::Recorder(recorder) => recorder.tabs_that_ask.lock().contains(&tab),
        }
    }

    /// Waits briefly for the engine to say whether the page of the tab let the user leave and did not change since, or has
    /// nothing to ask. Without an answer, it did.
    pub fn still_agrees_to_close(&self, tab: TabId) -> bool {
        match &self.backend {
            Backend::Ladybird(_) => sys::lb_tab_still_agrees_to_close(tab, CLOSE_CHECK_TIMEOUT_MS),
            #[cfg(test)]
            Backend::Recorder(recorder) => !recorder.changed_tabs.lock().contains(&tab),
        }
    }

    /// The engine answers with [`EngineEvent::CloseAnswered`], after the user answered the page if it asked.
    pub fn ask_to_close_tab(&self, tab: TabId) {
        self.send(Command::AskToCloseTab(tab));
    }

    /// Waits briefly for the engine to say whether `unload_tab` would unload the tab now.
    pub fn unload_check(&self, tab: TabId) -> UnloadCheck {
        match &self.backend {
            Backend::Ladybird(_) => match sys::lb_tab_unload_check(tab, UNLOAD_CHECK_TIMEOUT_MS) {
                sys::LB_UNLOAD_CHECK_KEPT => UnloadCheck::Kept,
                sys::LB_UNLOAD_CHECK_UNKNOWN => UnloadCheck::Unknown,
                other_tabs => UnloadCheck::Unloads {
                    other_tabs: usize::try_from(other_tabs).unwrap_or(0),
                },
            },
            #[cfg(test)]
            Backend::Recorder(recorder) => recorder
                .unload_checks
                .lock()
                .get(&tab)
                .copied()
                .unwrap_or(UnloadCheck::Unloads { other_tabs: 0 }),
        }
    }

    pub fn set_tab_active(&self, tab: TabId, active: bool) {
        self.send(Command::SetTabActive { tab, active });
    }

    pub fn set_tab_focused(&self, tab: TabId, focused: bool) {
        self.send(Command::SetTabFocused { tab, focused });
    }

    pub fn resize_tab(&self, tab: TabId, size: DeviceSize, scale_factor: f32) {
        self.send(Command::ResizeTab {
            tab,
            size,
            scale_factor,
        });
    }

    pub fn load(&self, tab: TabId, text: &str) {
        self.send(Command::Load {
            tab,
            text: text.to_owned(),
            destination_kind: LocationBarDestination::Url,
            from_location_bar: false,
        });
    }

    pub fn load_from_location_bar(
        &self,
        tab: TabId,
        text: &str,
        destination_kind: LocationBarDestination,
    ) {
        self.send(Command::Load {
            tab,
            text: text.to_owned(),
            destination_kind,
            from_location_bar: true,
        });
    }

    pub fn go_back(&self, tab: TabId) {
        self.send(Command::GoBack(tab));
    }

    pub fn go_forward(&self, tab: TabId) {
        self.send(Command::GoForward(tab));
    }

    /// [`EngineEvent::SessionHistory`] answers.
    pub fn query_session_history(&self, tab: TabId, back: bool) {
        self.send(Command::QuerySessionHistory { tab, back });
    }

    pub fn go_to_history_step(&self, tab: TabId, step: i32) {
        self.send(Command::GoToHistoryStep { tab, step });
    }

    pub fn reload(&self, tab: TabId) {
        self.send(Command::Reload(tab));
    }

    pub fn reload_without_cache(&self, tab: TabId) {
        self.send(Command::ReloadWithoutCache(tab));
    }

    /// The page highlights the matches and shows the first match. [`EngineEvent::FindResult`] tells which match shows.
    pub fn find(&self, tab: TabId, text: &str, case_sensitive: bool) {
        self.send(Command::Find {
            tab,
            text: text.to_owned(),
            case_sensitive,
        });
    }

    pub fn find_next(&self, tab: TabId) {
        self.send(Command::FindNext(tab));
    }

    pub fn find_previous(&self, tab: TabId) {
        self.send(Command::FindPrevious(tab));
    }

    pub fn find_end(&self, tab: TabId) {
        self.send(Command::FindEnd(tab));
    }

    /// The page runs the script as its console does. [`EngineEvent::ScriptResult`] answers with the same ID.
    pub fn evaluate(&self, tab: TabId, request_id: u64, script: &str) {
        self.send(Command::Evaluate {
            tab,
            request: request_id,
            script: script.to_owned(),
        });
    }

    /// The page runs the script as a `javascript:` URL does, with no answer.
    pub fn run_script(&self, tab: TabId, script: &str) {
        self.send(Command::RunScript {
            tab,
            script: script.to_owned(),
        });
    }

    pub fn stop(&self, tab: TabId) {
        self.send(Command::Stop(tab));
    }

    pub fn answer_external_url(&self, tab: TabId, request: u64, accepted: bool) {
        self.send(Command::AnswerExternalUrl {
            tab,
            request,
            accepted,
        });
    }

    pub fn answer_authentication(
        &self,
        tab: TabId,
        request: u64,
        credentials: Option<(String, String)>,
    ) {
        self.send(Command::AnswerAuthentication {
            tab,
            request,
            credentials,
        });
    }

    pub fn answer_paste(&self, tab: TabId, request: u64, accepted: bool) {
        self.send(Command::AnswerPaste {
            tab,
            request,
            accepted,
        });
    }

    pub fn answer_passkey_prompt(&self, tab: TabId, request: u64, answer: PasskeyAnswer) {
        self.send(Command::AnswerPasskeyPrompt {
            tab,
            request,
            answer,
        });
    }

    /// The engine opens the source of the page in a new tab.
    pub fn view_source(&self, tab: TabId) {
        self.send(Command::ViewSource(tab));
    }

    /// Starts the developer tools' server if it does not run yet. Then opens Firefox as its client.
    pub fn open_devtools(&self) {
        self.send(Command::OpenDevTools);
    }

    pub fn close_devtools(&self) {
        self.send(Command::CloseDevTools);
    }

    /// For the automation channel only. From now on, the engine keeps the pages' notifications to itself, in place of
    /// showing them on the desktop.
    pub fn record_notifications(&self) {
        self.send(Command::RecordNotifications);
    }

    /// For the automation channel only. Clicks the last kept notification with this title, as the user would.
    pub fn click_notification(&self, title: &str) {
        self.send(Command::ClickNotification(title.to_owned()));
    }

    pub fn set_muted(&self, tab: TabId, muted: bool) {
        self.send(Command::SetMuted { tab, muted });
    }

    /// Looks up the word, or the selected text, at the position in device pixels of the page. The engine answers with
    /// [`EngineEvent::DictionaryLookup`], only on macOS and only when there is text there.
    pub fn look_up(&self, tab: TabId, x: i32, y: i32) {
        self.send(Command::LookUp { tab, x, y });
    }

    /// The engine answers with the whole tree in [`EngineEvent::AccessibilityTree`], and sends each change to it from
    /// then on. Ask only for an assistive technology, since keeping the tree up to date costs the page time.
    pub fn request_accessibility_tree(&self, tab: TabId) {
        self.send(Command::RequestAccessibilityTree(tab));
    }

    pub fn accessibility_action(&self, tab: TabId, node: i64, action: AccessibilityAction) {
        self.send(Command::AccessibilityAction { tab, node, action });
    }

    /// The shell holds the pointer that [`EngineEvent::PointerLock`] asked it to lock.
    pub fn pointer_captured(&self, tab: TabId) {
        self.send(Command::PointerCaptured(tab));
    }

    /// Refuses the page's request to lock the pointer, or takes the lock from the page.
    pub fn exit_pointer_lock(&self, tab: TabId) {
        self.send(Command::ExitPointerLock(tab));
    }

    pub fn stop_sharing_display(&self, tab: TabId) {
        self.send(Command::StopSharingDisplay(tab));
    }

    /// While `watch` is true, the engine sends [`EngineEvent::SiteSettings`] for the tab now, and again each time the
    /// settings change.
    pub fn watch_site_settings(&self, tab: TabId, watch: bool) {
        self.send(Command::WatchSiteSettings { tab, watch });
    }

    /// `None` puts the site back to the default policy.
    ///
    /// This and the next methods take the [`SiteSettings::origin`] that the user saw. If the tab went to another site,
    /// they change nothing.
    pub fn set_site_autoplay(&self, tab: TabId, origin: String, policy: Option<AutoplayPolicy>) {
        self.send(Command::SetSiteAutoplay {
            tab,
            origin,
            policy,
        });
    }

    pub fn set_site_force_dark(&self, tab: TabId, origin: String, enabled: bool) {
        self.send(Command::SetSiteForceDark {
            tab,
            origin,
            enabled,
        });
    }

    /// The engine also reloads the page.
    pub fn set_site_content_blocking(&self, tab: TabId, origin: String, enabled: bool) {
        self.send(Command::SetSiteContentBlocking {
            tab,
            origin,
            enabled,
        });
    }

    /// `None` makes the browser ask the user again.
    pub fn set_site_permission(
        &self,
        tab: TabId,
        origin: String,
        permission: Permission,
        decision: Option<PermissionDecision>,
    ) {
        self.send(Command::SetSitePermission {
            tab,
            origin,
            permission,
            decision,
        });
    }

    pub fn reset_site_settings(&self, tab: TabId, origin: String) {
        self.send(Command::ResetSiteSettings { tab, origin });
    }

    pub fn zoom(&self, tab: TabId, zoom: Zoom) {
        self.send(Command::Zoom { tab, zoom });
    }

    pub fn edit(&self, tab: TabId, command: EditCommand) {
        self.send(Command::Edit { tab, command });
    }

    pub fn mouse_event(&self, tab: TabId, event: &sys::LbMouseEvent) {
        self.send(Command::MouseEvent { tab, event: *event });
    }

    /// A step of a touchpad pinch. `position` is the center of the pinch, in device pixels. The page's scale grows by
    /// `scale_delta`. `continues_gesture` is false for the first step of each pinch.
    pub fn pinch_event(
        &self,
        tab: TabId,
        position: (f32, f32),
        scale_delta: f64,
        modifiers: u32,
        continues_gesture: bool,
    ) {
        self.send(Command::PinchEvent {
            tab,
            position,
            scale_delta,
            modifiers,
            continues_gesture,
        });
    }

    /// Files from outside the browser are dragged over the page. `position` is in device pixels.
    pub fn file_drag(&self, tab: TabId, step: FileDragStep, position: (f32, f32), modifiers: u32) {
        self.send(Command::FileDrag {
            tab,
            step,
            position,
            modifiers,
        });
    }

    /// `key` uses the names of GPUI for keys. `text` is the text that the key types. The page does not get the release
    /// of a key whose press the browser used, such as the Esc that cancels a drag.
    pub fn key_event(
        &self,
        tab: TabId,
        kind: KeyEventKind,
        key: &str,
        text: Option<&str>,
        modifiers: u32,
        repeat: bool,
    ) {
        match kind {
            KeyEventKind::Down => self.held_keys.lock().press(tab, key),
            KeyEventKind::Up => {
                if !self.held_keys.lock().release(tab, key) {
                    return;
                }
            }
        }
        self.send(Command::KeyEvent {
            tab,
            kind,
            key: key.to_owned(),
            text: text.map(str::to_owned),
            modifiers,
            repeat,
        });
    }

    pub fn context_menu_action(&self, tab: TabId, action: ContextMenuAction) {
        self.send(Command::ContextMenuAction { tab, action });
    }

    /// The engine answers with [`EngineEvent::ExtensionActions`] for every window. It tells of most changes itself, but
    /// not when an extension gets its first item for the Tools menu.
    pub fn send_extension_actions(&self) {
        self.send(Command::SendExtensionActions);
    }

    /// Runs the command that an extension has for the key, unless a page has the system's media controls.
    pub fn press_media_key(&self, tab: TabId, key: MediaKey) {
        self.send(Command::MediaKey { tab, key });
    }

    /// `item` is an item of an extension in the tab's last context menu. `modifiers` are the `LbModifiers` that the
    /// user held.
    pub fn click_extension_menu_item(&self, tab: TabId, item: u64, modifiers: u32) {
        self.send(Command::ClickExtensionMenuItem {
            tab,
            item,
            modifiers,
        });
    }

    /// The user opened a menu that extensions add items to. The items come with [`EngineEvent::ExtensionMenuChanged`].
    /// Returns the ID of the menu.
    pub fn open_extension_menu(&self, tab: TabId, owner: ExtensionMenuOwner) -> u64 {
        // The engine numbers the menus of pages from 1. So these are in the upper half, as in Ladybird's Qt UI.
        static NEXT_MENU: AtomicU64 = AtomicU64::new(1 << 63);
        let menu = NEXT_MENU.fetch_add(1, Ordering::Relaxed);
        self.send(Command::OpenExtensionMenu { tab, menu, owner });
        menu
    }

    /// The menu closed. Extensions hear of it. A click on an item of the menu can still follow.
    pub fn hide_extension_menu(&self, tab: TabId, menu: u64) {
        self.send(Command::HideExtensionMenu { tab, menu });
    }

    /// `item` is the ID of the option that the user picked. `None` when the user picked nothing.
    pub fn select_dropdown_closed(&self, tab: TabId, request: u64, item: Option<u32>) {
        self.send(Command::SelectDropdownClosed { tab, request, item });
    }

    /// The answer to [`EngineEvent::ReadClipboard`]. `None` when the clipboard holds no text.
    pub fn clipboard_read(
        &self,
        request: u64,
        text: Option<String>,
        web_custom_data: Option<Vec<u8>>,
    ) {
        self.send(Command::ClipboardRead {
            request,
            text,
            web_custom_data,
        });
    }

    /// `None` when the user chose not to save.
    pub fn save_path_chosen(&self, request: u64, path: Option<&std::path::Path>) {
        self.send(Command::SavePathChosen {
            request,
            path: path.map(std::path::Path::to_path_buf),
        });
    }

    /// For a prompt, `text` is what the user typed.
    pub fn dialog_closed(&self, tab: TabId, accepted: bool, text: Option<&str>) {
        self.send(Command::DialogClosed {
            tab,
            accepted,
            text: text.map(str::to_owned),
        });
    }

    /// The text of the input method so far. The focused field shows it as marked text.
    pub fn set_marked_text(&self, tab: TabId, text: &str) {
        self.send(Command::SetMarkedText {
            tab,
            text: text.to_owned(),
        });
    }

    /// The final text of the input method. It replaces the marked text.
    pub fn commit_text(&self, tab: TabId, text: &str) {
        self.send(Command::CommitText {
            tab,
            text: text.to_owned(),
        });
    }

    /// Ends the composition of the input method and keeps the marked text.
    pub fn unmark_text(&self, tab: TabId) {
        self.send(Command::UnmarkText(tab));
    }

    /// Call this each time the prompt shows, also when its tab shows again.
    pub fn permission_prompt_shown(&self, tab: TabId, request: u64) {
        self.send(Command::PermissionPromptShown { tab, request });
    }

    /// `device` is the device that the user chose, if the prompt offered a choice. `open_system_settings` opens the
    /// privacy settings of the system. The shell uses it for the notice that the system denies the feature.
    pub fn answer_permission_prompt(
        &self,
        tab: TabId,
        request: u64,
        outcome: PermissionOutcome,
        device: Option<&str>,
        open_system_settings: bool,
    ) {
        self.send(Command::AnswerPermissionPrompt {
            tab,
            request,
            outcome,
            device: device.map(str::to_owned),
            open_system_settings,
        });
    }

    /// `paths` is empty when the user cancelled.
    pub fn file_picker_closed(&self, tab: TabId, paths: &[std::path::PathBuf]) {
        self.send(Command::FilePickerClosed {
            tab,
            paths: paths.to_vec(),
        });
    }

    /// `value` has the format of the `<input>`. `None` when the user cancelled.
    pub fn date_picker_closed(&self, tab: TabId, value: Option<&str>) {
        self.send(Command::DatePickerClosed {
            tab,
            value: value.map(str::to_owned),
        });
    }

    /// `color` is the color that the user chooses at the moment. `closed` is true when the user is done.
    pub fn color_picker_update(
        &self,
        tab: TabId,
        picker: u64,
        color: Option<gpui::Rgba>,
        closed: bool,
    ) {
        self.send(Command::ColorPickerUpdate {
            tab,
            picker,
            color,
            closed,
        });
    }

    /// [`EngineEvent::Suggestions`] answers with the same ID.
    pub fn record_location_bar_use(&self, used: LocationBarUse) {
        self.send(Command::RecordLocationBarUse(used));
    }

    pub fn query_suggestions(&self, query: u64, text: &str, is_private: bool) {
        self.send(Command::QuerySuggestions {
            query,
            text: text.to_owned(),
            is_private,
        });
    }

    pub fn cancel_suggestions(&self) {
        self.send(Command::CancelSuggestions);
    }

    /// The user types `text` for an extension, which starts with the keyword. It is empty when the user stops.
    /// [`EngineEvent::ExtensionSuggestions`] answers with the same `query`.
    pub fn change_extension_input(&self, tab: TabId, extension_load: u64, query: u64, text: &str) {
        self.send(Command::ChangeExtensionInput {
            tab,
            extension_load,
            query,
            text: text.to_owned(),
        });
    }

    /// Gives the extension `text`, or the suggestion with the ID when `suggestion` is not 0.
    pub fn enter_extension_input(
        &self,
        tab: TabId,
        extension_load: u64,
        suggestion: u64,
        text: &str,
        in_new_tab: bool,
    ) {
        self.send(Command::EnterExtensionInput {
            tab,
            extension_load,
            suggestion,
            text: text.to_owned(),
            in_new_tab,
        });
    }

    pub fn delete_extension_suggestion(&self, tab: TabId, extension_load: u64, suggestion: u64) {
        self.send(Command::DeleteExtensionSuggestion {
            tab,
            extension_load,
            suggestion,
        });
    }

    /// The engine installs the extension only after the user accepts the prompt that this shows.
    pub fn install_extension(&self, path: &std::path::Path) {
        self.send(Command::InstallExtension(path.to_path_buf()));
    }

    pub fn answer_extension_prompt(&self, kind: ExtensionPromptKind, request: u64, accepted: bool) {
        self.send(Command::AnswerExtensionPrompt {
            kind,
            request,
            accepted,
        });
    }

    /// [`EngineEvent::TopSites`] answers.
    pub fn query_top_sites(&self, limit: usize) {
        self.send(Command::QueryTopSites { limit });
    }

    /// Reads what the user typed as a URL. [`EngineEvent::SiteDetails`] answers with the same address.
    pub fn query_site_details(&self, address: &str) {
        self.send(Command::QuerySiteDetails {
            address: address.to_owned(),
        });
    }

    /// Pages follow the appearance of the system, unless the settings say otherwise.
    pub fn set_system_appearance(&self, dark: bool) {
        self.send(Command::SetSystemAppearance { dark });
    }

    /// The bookmark gets the icon of the tab's page, if that is the page it is for. `None` for the folder is the
    /// bookmarks bar.
    pub fn add_bookmark(
        &self,
        tab: Option<TabId>,
        folder: Option<BookmarkId>,
        url: &str,
        title: &str,
        index: usize,
    ) {
        self.send(Command::AddBookmark {
            tab,
            folder,
            url: url.to_owned(),
            title: title.to_owned(),
            index,
        });
    }

    pub fn add_bookmark_folder(&self, parent: Option<BookmarkId>, title: &str) {
        self.send(Command::AddBookmarkFolder {
            parent,
            title: title.to_owned(),
        });
    }

    pub fn edit_bookmark(&self, id: BookmarkId, url: &str, title: &str) {
        self.send(Command::EditBookmark {
            id,
            url: url.to_owned(),
            title: title.to_owned(),
        });
    }

    pub fn rename_bookmark_folder(&self, id: BookmarkId, title: &str) {
        self.send(Command::RenameBookmarkFolder {
            id,
            title: title.to_owned(),
        });
    }

    /// `index` is a place in the folder as it was before the move. The engine refuses to move a folder into itself.
    pub fn move_bookmark(&self, id: BookmarkId, folder: Option<BookmarkId>, index: usize) {
        self.send(Command::MoveBookmark { id, folder, index });
    }

    pub fn move_bookmark_to_end(&self, id: BookmarkId, folder: Option<BookmarkId>) {
        self.move_bookmark(id, folder, usize::MAX);
    }

    /// Removing a folder also removes all the items in it.
    pub fn remove_bookmark(&self, id: BookmarkId) {
        self.send(Command::RemoveBookmark(id));
    }

    /// The page asks the user where to move the items that it has selected.
    pub fn move_selection_of_bookmarks_page(&self, page: BookmarksPageId) {
        self.send(Command::MoveSelectionOfBookmarksPage(page));
    }

    /// The page asks the user first when the selection has more than one item.
    pub fn delete_selection_of_bookmarks_page(&self, page: BookmarksPageId) {
        self.send(Command::DeleteSelectionOfBookmarksPage(page));
    }

    /// `items` is the JSON of all bookmarks. The engine keeps its own when they are not `expected` any more.
    pub fn apply_synced_bookmarks(&self, expected: String, items: String) {
        self.send(Command::ApplySyncedBookmarks { expected, items });
    }

    /// Asks for the pages last visited in the time. [`EngineEvent::HistoryPages`] answers after the engine did the
    /// commands before this one.
    pub fn query_history(&self, query: u64, visited: TimeRange) {
        self.send(Command::QueryHistory { query, visited });
    }

    pub fn apply_synced_history(&self, changes: HistoryChanges) {
        self.send(Command::ApplySyncedHistory(changes));
    }

    pub fn set_show_bookmarks_bar(&self, show: ShowBookmarksBar) {
        self.send(Command::SetShowBookmarksBar(show));
    }

    /// The engine opens the popup of the button, or tells the extension about the click.
    pub fn click_extension_action(&self, tab: TabId, extension_id: &str, click: ExtensionClick) {
        self.send(Command::ClickExtensionAction {
            tab,
            extension_id: extension_id.to_owned(),
            click,
        });
    }

    pub fn open_extension_options(&self, tab: TabId, extension_id: &str) {
        self.send(Command::OpenExtensionOptions {
            tab,
            extension_id: extension_id.to_owned(),
        });
    }

    pub fn set_extension_pinned(&self, extension_id: &str, pinned: bool) {
        self.send(Command::SetExtensionPinned {
            extension_id: extension_id.to_owned(),
            pinned,
        });
    }

    /// Call this when the shell shows the popup. From then on, the popup takes input.
    pub fn extension_popup_shown(&self, popup_tab: TabId) {
        self.send(Command::ExtensionPopupShown(popup_tab));
    }

    pub fn close_extension_popup(&self, owner_tab: TabId) {
        self.send(Command::CloseExtensionPopup(owner_tab));
    }

    /// Shows the extension's sidebar in the window of the tab, or closes it when it shows.
    pub fn toggle_extension_sidebar(&self, tab: TabId, extension_id: &str) {
        self.send(Command::ToggleExtensionSidebar {
            tab,
            extension_id: extension_id.to_owned(),
        });
    }

    /// Call this when the window shows the sidebar. The extension then hears that its sidebar opened.
    pub fn extension_sidebar_placed(&self, sidebar_tab: TabId) {
        self.send(Command::ExtensionSidebarPlaced(sidebar_tab));
    }

    pub fn close_extension_sidebar(&self, sidebar_tab: TabId) {
        self.send(Command::CloseExtensionSidebar(sidebar_tab));
    }

    /// The user closed the picture-in-picture window without its controls. The video stops.
    pub fn close_picture_in_picture(&self, tab: TabId) {
        self.send(Command::ClosePictureInPicture(tab));
    }

    /// [`EngineEvent::TabPreview`] answers with a picture of what the page last showed.
    pub fn request_preview(&self, tab: TabId) {
        self.send(Command::RequestPreview(tab));
    }

    /// A screenshot of what the page shows, or of the whole page when `full_page` is true. [`EngineEvent::Screenshot`]
    /// answers with the same ID.
    pub fn take_screenshot(&self, tab: TabId, request: u64, full_page: bool) {
        self.send(Command::TakeScreenshot {
            tab,
            request,
            full_page,
        });
    }

    /// Shows the tab beside the active tab, in the second pane of a split. `None` ends the split.
    pub fn set_split_tab(&self, window: WindowId, tab: Option<TabId>) {
        self.send(Command::SetSplitTab { window, tab });
    }

    pub fn download_action(&self, id: u64, action: DownloadAction) {
        self.send(Command::DownloadAction { id, action });
    }

    /// The engine sends each download that it knows as [`EngineEvent::DownloadChanged`].
    pub fn send_downloads(&self) {
        self.send(Command::SendDownloads);
    }

    pub fn set_tab_settings(&self, settings: TabSettings) {
        self.send(Command::SetTabSettings(settings));
    }

    pub fn set_search_engine(&self, name: Option<&str>, suggestions: bool) {
        self.send(Command::SetSearchEngine {
            name: name.map(str::to_owned),
            suggestions,
        });
    }

    pub fn set_content_blocking(&self, enabled: bool) {
        self.send(Command::SetContentBlocking(enabled));
    }

    pub fn set_filter_list_enabled(&self, identifier: &str, enabled: bool) {
        self.send(Command::SetFilterListEnabled {
            identifier: identifier.to_owned(),
            enabled,
        });
    }

    pub fn set_color_theme(&self, name: &str) {
        self.send(Command::SetColorTheme(name.to_owned()));
    }

    pub fn complete_first_run(&self) {
        self.send(Command::CompleteFirstRun);
    }

    /// `None` when the tab sent no frame since the last call.
    pub fn take_frame(&self, tab: TabId) -> Option<Frame> {
        match &self.backend {
            Backend::Ladybird(shared) => shared.frames.lock().remove(&tab),
            #[cfg(test)]
            Backend::Recorder(recorder) => recorder.frames.lock().remove(&tab),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditCommand {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    PlayPause,
    NextTrack,
    PreviousTrack,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDragStep {
    /// The page reads the files when they enter it.
    Enter(Vec<PathBuf>),
    Move,
    Leave,
    Drop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEventKind {
    Down,
    Up,
}

/// Also ends the helper processes of the engine, and waits until the engine saved its data, such as the cookies of the
/// last seconds. Does nothing when the engine does not run.
pub fn quit() {
    if !sys::lb_engine_quit() {
        return;
    }
    let mut stopped = STOPPED.lock();
    let timed_out = STOPPED_CHANGED
        .wait_while_for(&mut stopped, |stopped| !*stopped, QUIT_TIMEOUT)
        .timed_out();
    if timed_out {
        log::error!("The engine did not stop in time, so it may have lost its latest changes");
    }
}

pub fn ladybird_commit() -> String {
    // SAFETY: The bridge returns a NUL-terminated string that lives as long as the process.
    unsafe { std::ffi::CStr::from_ptr(sys::lb_ladybird_commit()) }
        .to_string_lossy()
        .into_owned()
}

pub fn system_accent_color() -> gpui::Hsla {
    gpui::rgba(sys::lb_system_accent_color()).into()
}

/// Shows the definition popover with the start of the text's baseline at `x` and `y`, in the coordinates of the view.
///
/// # Safety
///
/// `ns_view` is a live NSView, and this runs on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn show_definition(ns_view: *mut c_void, lookup: &DictionaryLookup, x: f64, y: f64) {
    let bridge_string = |text: &str| sys::LbString {
        characters: text.as_ptr().cast(),
        length: text.len(),
    };
    let font = lookup.font.as_ref();
    let bridge_lookup = sys::LbDictionaryLookup {
        text: bridge_string(&lookup.text),
        has_style: font.is_some(),
        font_family: bridge_string(font.map_or("", |font| &font.family)),
        weight: font.map_or(0, |font| font.weight),
        italic: font.is_some_and(|font| font.italic),
        point_size: font.map_or(0., |font| font.point_size),
        optical_size: font.and_then(|font| font.optical_size).unwrap_or(0.),
        x: 0,
        y: 0,
    };
    // SAFETY: The caller passes a live view on the main thread. The strings outlive the call.
    unsafe { sys::lb_show_definition(ns_view, &bridge_lookup, x, y) };
}

/// In a bundle, Ladybird's helper processes are next to the executable, and Ladybird finds its resources from there. Otherwise they are in the Ladybird build that the bridge was built with.
fn ladybird_app_directory() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(Path::to_path_buf))
        .filter(|directory| {
            directory
                .join(format!("ladybird-render{}", std::env::consts::EXE_SUFFIX))
                .exists()
        })
        .unwrap_or_else(|| PathBuf::from(sys::LADYBIRD_APP_DIRECTORY))
}

/// Ladybird's developer tools open Firefox as their client. They look for Firefox only in `/Applications/Firefox.app`
/// and on the `PATH`. So when that app does not exist, this adds the other editions of Firefox to the end of the
/// `PATH`.
///
/// # Safety
///
/// This changes the environment. So no other thread may run yet.
#[cfg(target_os = "macos")]
pub unsafe fn add_firefox_editions_to_path() {
    const EDITIONS: [&str; 2] = ["Firefox Developer Edition.app", "Firefox Nightly.app"];

    if std::path::Path::new("/Applications/Firefox.app").exists() {
        return;
    }
    let mut directories: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    let home_applications =
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"));
    let roots = [Some(PathBuf::from("/Applications")), home_applications];
    let found: Vec<PathBuf> = EDITIONS
        .iter()
        .flat_map(|edition| {
            roots
                .iter()
                .flatten()
                .map(move |root| root.join(edition).join("Contents/MacOS"))
        })
        .filter(|directory| directory.join("firefox").is_file() && !directories.contains(directory))
        .collect();
    if found.is_empty() {
        return;
    }
    directories.extend(found);
    if let Ok(path) = std::env::join_paths(directories) {
        // SAFETY: The caller makes sure that no other thread runs.
        unsafe { std::env::set_var("PATH", path) };
    }
}

#[cfg(all(test, windows))]
mod tests {
    /// The Windows workflow sets a color, since a new account has none.
    #[test]
    fn the_accent_color_is_the_one_of_windows() {
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\DWM",
                "/v",
                "AccentColor",
            ])
            .output()
            .expect("reg runs");
        let output = String::from_utf8_lossy(&output.stdout);
        let Some(color) = output
            .split_whitespace()
            .find_map(|word| word.strip_prefix("0x"))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        else {
            return;
        };
        let [red, green, blue, _] = color.to_le_bytes();
        let expected = gpui::rgba(u32::from_be_bytes([red, green, blue, 0xff]));
        assert_eq!(super::system_accent_color(), expected.into());
    }
}
