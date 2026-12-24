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
    sync::Arc,
};

use anyhow::{Context as _, Result};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{App, CursorStyle};
use ladybird_sys as sys;
use parking_lot::Mutex;

mod callbacks;
mod events;

pub use events::*;

use crate::profile::profile_directory;
use callbacks::callbacks;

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

/// What the engine does with the history of a tab that closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosedTabHistory {
    /// The user can reopen the tab, which then comes back with its history.
    Keep,
    Forget,
}

/// Each command of [`Engine`] is a variant. The engine's thread carries it out, or a test records it.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    OpenWindow {
        window: WindowId,
        is_private: bool,
    },
    CloseWindow(WindowId),
    SetFocusedWindow(WindowId),
    SetWindowDisplay {
        window: WindowId,
        display: WindowDisplay,
    },
    ReportWindow {
        window: WindowId,
        report: WindowReport,
    },
    WindowRequestDone {
        request: u64,
        result: Result<Option<WindowId>, String>,
    },
    MoveTabToWindow {
        tab: TabId,
        window: WindowId,
    },
    CreateTab {
        tab: TabId,
        window: WindowId,
        text: String,
        size: DeviceSize,
        scale_factor: f32,
        active: bool,
    },
    CloseTab {
        tab: TabId,
        history: ClosedTabHistory,
    },
    RestoreClosedTabHistory {
        closed_tab: TabId,
        tab: TabId,
    },
    SetTabHistoryKey {
        tab: TabId,
        key: u64,
    },
    KeepTabHistories(Vec<u64>),
    ForgetClosedTabHistory(TabId),
    SetTabActive {
        tab: TabId,
        active: bool,
    },
    SetTabPinned {
        tab: TabId,
        pinned: bool,
    },
    UnloadTab(TabId),
    SetTabFocused {
        tab: TabId,
        focused: bool,
    },
    ResizeTab {
        tab: TabId,
        size: DeviceSize,
        scale_factor: f32,
    },
    Load {
        tab: TabId,
        text: String,
        from_location_bar: bool,
    },
    GoBack(TabId),
    GoForward(TabId),
    QuerySessionHistory {
        tab: TabId,
        back: bool,
    },
    GoToHistoryStep {
        tab: TabId,
        step: i32,
    },
    Reload(TabId),
    Find {
        tab: TabId,
        text: String,
        case_sensitive: bool,
    },
    FindNext(TabId),
    FindPrevious(TabId),
    FindEnd(TabId),
    Evaluate {
        tab: TabId,
        request: u64,
        script: String,
    },
    RunScript {
        tab: TabId,
        script: String,
    },
    Stop(TabId),
    AnswerExternalUrl {
        tab: TabId,
        request: u64,
        accepted: bool,
    },
    /// `credentials` are the user name and password, or `None` when the user cancelled.
    AnswerAuthentication {
        tab: TabId,
        request: u64,
        credentials: Option<(String, String)>,
    },
    AnswerPaste {
        tab: TabId,
        request: u64,
        accepted: bool,
    },
    AnswerPasskeyPrompt {
        tab: TabId,
        request: u64,
        answer: PasskeyAnswer,
    },
    ViewSource(TabId),
    OpenDevTools,
    CloseDevTools,
    RecordNotifications,
    ClickNotification(String),
    StopSharingDisplay(TabId),
    SetMuted {
        tab: TabId,
        muted: bool,
    },
    LookUp {
        tab: TabId,
        x: i32,
        y: i32,
    },
    RequestAccessibilityTree(TabId),
    AccessibilityAction {
        tab: TabId,
        node: i64,
        action: AccessibilityAction,
    },
    PointerCaptured(TabId),
    ExitPointerLock(TabId),
    WatchSiteSettings {
        tab: TabId,
        watch: bool,
    },
    SetSiteAutoplay {
        tab: TabId,
        policy: Option<AutoplayPolicy>,
    },
    SetSiteForceDark {
        tab: TabId,
        enabled: bool,
    },
    SetSiteContentBlocking {
        tab: TabId,
        enabled: bool,
    },
    SetSitePermission {
        tab: TabId,
        permission: Permission,
        decision: Option<PermissionDecision>,
    },
    ResetSiteSettings(TabId),
    Zoom {
        tab: TabId,
        zoom: Zoom,
    },
    Edit {
        tab: TabId,
        command: EditCommand,
    },
    MouseEvent {
        tab: TabId,
        event: sys::LbMouseEvent,
    },
    PinchEvent {
        tab: TabId,
        position: (f32, f32),
        scale_delta: f64,
        modifiers: u32,
        continues_gesture: bool,
    },
    FileDrag {
        tab: TabId,
        step: FileDragStep,
        position: (f32, f32),
        modifiers: u32,
    },
    KeyEvent {
        tab: TabId,
        kind: KeyEventKind,
        key: String,
        text: Option<String>,
        modifiers: u32,
        repeat: bool,
    },
    ContextMenuAction {
        tab: TabId,
        action: ContextMenuAction,
    },
    ClickExtensionMenuItem {
        tab: TabId,
        item: u64,
        modifiers: u32,
    },
    SelectDropdownClosed {
        tab: TabId,
        request: u64,
        item: Option<u32>,
    },
    SavePathChosen {
        request: u64,
        path: Option<PathBuf>,
    },
    ClipboardRead {
        request: u64,
        text: Option<String>,
    },
    DialogClosed {
        tab: TabId,
        accepted: bool,
        text: Option<String>,
    },
    SetMarkedText {
        tab: TabId,
        text: String,
    },
    CommitText {
        tab: TabId,
        text: String,
    },
    UnmarkText(TabId),
    PermissionPromptShown {
        tab: TabId,
        request: u64,
    },
    AnswerPermissionPrompt {
        tab: TabId,
        request: u64,
        outcome: PermissionOutcome,
        device: Option<String>,
        open_system_settings: bool,
    },
    FilePickerClosed {
        tab: TabId,
        paths: Vec<PathBuf>,
    },
    DatePickerClosed {
        tab: TabId,
        value: Option<String>,
    },
    ColorPickerUpdate {
        tab: TabId,
        color: Option<gpui::Rgba>,
        closed: bool,
    },
    QuerySuggestions {
        query: u64,
        text: String,
    },
    CancelSuggestions,
    RecordLocationBarUse(LocationBarUse),
    InstallExtension(PathBuf),
    AnswerExtensionPrompt {
        kind: ExtensionPromptKind,
        request: u64,
        accepted: bool,
    },
    QueryTopSites {
        limit: usize,
    },
    SetSystemAppearance {
        dark: bool,
    },
    SetShowBookmarksBar(ShowBookmarksBar),
    ClickExtensionAction {
        tab: TabId,
        extension_id: String,
    },
    OpenExtensionOptions {
        tab: TabId,
        extension_id: String,
    },
    SetExtensionPinned {
        extension_id: String,
        pinned: bool,
    },
    ExtensionPopupShown(TabId),
    CloseExtensionPopup(TabId),
    ToggleExtensionSidebar {
        tab: TabId,
        extension_id: String,
    },
    ExtensionSidebarPlaced(TabId),
    CloseExtensionSidebar(TabId),
    ClosePictureInPicture(TabId),
    RequestPreview(TabId),
    TakeScreenshot {
        tab: TabId,
        request: u64,
        full_page: bool,
    },
    SetSplitTab {
        window: WindowId,
        tab: Option<TabId>,
    },
    DownloadAction {
        id: u64,
        action: DownloadAction,
    },
    SendDownloads,
    SetTabSettings(TabSettings),
    /// `None` chooses no search engine.
    SetSearchEngine {
        name: Option<String>,
        suggestions: bool,
    },
    SetContentBlocking(bool),
    SetFilterListEnabled {
        identifier: String,
        enabled: bool,
    },
    /// The name in the settings of one of Ladybird's color themes, such as "neutral" or "harbor".
    SetColorTheme(String),
    CompleteFirstRun,
}

/// The shell waits this long for the engine's answer while it opens a menu.
const UNLOAD_CHECK_TIMEOUT_MS: u32 = 100;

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
    pub fn start(urls: &[String], cx: &App) -> Result<(Self, UnboundedReceiver<EngineEvent>)> {
        let profile_directory = profile_directory()?;
        std::fs::create_dir_all(&profile_directory).with_context(|| {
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
        let mut extra_arguments: Vec<CString> = std::env::var("LAZYBIRD_LADYBIRD_ARGS")
            .unwrap_or_default()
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

        let context = Arc::into_raw(shared.clone()) as usize;
        cx.background_executor()
            .dedicated()
            .name("ladybird")
            .spawn(move |_| async move {
                let extra_argument_pointers: Vec<*const c_char> = extra_arguments
                    .iter()
                    .map(|argument| argument.as_ptr())
                    .collect();
                let config = sys::LbConfig {
                    ladybird_app_directory: app_directory.as_ptr(),
                    profile_directory: profile_directory.as_ptr(),
                    extra_arguments: extra_argument_pointers.as_ptr(),
                    extra_argument_count: extra_argument_pointers.len(),
                };
                let callbacks = callbacks(context as *mut c_void);
                // SAFETY: The strings of the config and the context outlive the call. The call returns only after the
                // engine stops. Then the engine does not call back again.
                let exit_code = unsafe { sys::lb_engine_run(&config, &callbacks) };
                // SAFETY: The context came from `Arc::into_raw` above. The engine no longer uses it.
                let shared = unsafe { Arc::from_raw(context as *const Shared) };
                shared.send(EngineEvent::Stopped(exit_code));
            })
            .detach();

        Ok((
            Self {
                backend: Backend::Ladybird(shared),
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
        });
        (
            Self {
                backend: Backend::Recorder(recorder.clone()),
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

    /// `text` is a URL or a search. An empty `text` opens the new tab page.
    pub fn create_tab(
        &self,
        tab: TabId,
        window: WindowId,
        text: &str,
        size: DeviceSize,
        scale_factor: f32,
        active: bool,
    ) {
        self.send(Command::CreateTab {
            tab,
            window,
            text: text.to_owned(),
            size,
            scale_factor,
            active,
        });
    }

    pub fn close_tab(&self, tab: TabId, history: ClosedTabHistory) {
        self.send(Command::CloseTab { tab, history });
    }

    /// The tab that `create_tab` opens later with the ID `tab` comes back with the history of the closed tab.
    pub fn restore_closed_tab_history(&self, closed_tab: TabId, tab: TabId) {
        self.send(Command::RestoreClosedTabHistory { closed_tab, tab });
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
            from_location_bar: false,
        });
    }

    pub fn load_from_location_bar(&self, tab: TabId, text: &str) {
        self.send(Command::Load {
            tab,
            text: text.to_owned(),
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
    pub fn set_site_autoplay(&self, tab: TabId, policy: Option<AutoplayPolicy>) {
        self.send(Command::SetSiteAutoplay { tab, policy });
    }

    pub fn set_site_force_dark(&self, tab: TabId, enabled: bool) {
        self.send(Command::SetSiteForceDark { tab, enabled });
    }

    /// The engine also reloads the page.
    pub fn set_site_content_blocking(&self, tab: TabId, enabled: bool) {
        self.send(Command::SetSiteContentBlocking { tab, enabled });
    }

    /// `None` makes the browser ask the user again.
    pub fn set_site_permission(
        &self,
        tab: TabId,
        permission: Permission,
        decision: Option<PermissionDecision>,
    ) {
        self.send(Command::SetSitePermission {
            tab,
            permission,
            decision,
        });
    }

    pub fn reset_site_settings(&self, tab: TabId) {
        self.send(Command::ResetSiteSettings(tab));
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

    /// `key` uses the names of GPUI for keys. `text` is the text that the key types.
    pub fn key_event(
        &self,
        tab: TabId,
        kind: KeyEventKind,
        key: &str,
        text: Option<&str>,
        modifiers: u32,
        repeat: bool,
    ) {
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

    /// `item` is an item of an extension in the tab's last context menu. `modifiers` are the `LbModifiers` that the
    /// user held.
    pub fn click_extension_menu_item(&self, tab: TabId, item: u64, modifiers: u32) {
        self.send(Command::ClickExtensionMenuItem {
            tab,
            item,
            modifiers,
        });
    }

    /// `item` is the ID of the option that the user picked. `None` when the user picked nothing.
    pub fn select_dropdown_closed(&self, tab: TabId, request: u64, item: Option<u32>) {
        self.send(Command::SelectDropdownClosed { tab, request, item });
    }

    /// The answer to [`EngineEvent::ReadClipboard`]. `None` when the clipboard holds no text.
    pub fn clipboard_read(&self, request: u64, text: Option<&str>) {
        self.send(Command::ClipboardRead {
            request,
            text: text.map(str::to_owned),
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
    pub fn color_picker_update(&self, tab: TabId, color: Option<gpui::Rgba>, closed: bool) {
        self.send(Command::ColorPickerUpdate { tab, color, closed });
    }

    /// [`EngineEvent::Suggestions`] answers with the same ID.
    pub fn record_location_bar_use(&self, used: LocationBarUse) {
        self.send(Command::RecordLocationBarUse(used));
    }

    pub fn query_suggestions(&self, query: u64, text: &str) {
        self.send(Command::QuerySuggestions {
            query,
            text: text.to_owned(),
        });
    }

    pub fn cancel_suggestions(&self) {
        self.send(Command::CancelSuggestions);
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

    /// Pages follow the appearance of the system, unless the settings say otherwise.
    pub fn set_system_appearance(&self, dark: bool) {
        self.send(Command::SetSystemAppearance { dark });
    }

    pub fn set_show_bookmarks_bar(&self, show: ShowBookmarksBar) {
        self.send(Command::SetShowBookmarksBar(show));
    }

    /// The engine opens the popup of the extension, or tells the extension about the click.
    pub fn click_extension_action(&self, tab: TabId, extension_id: &str) {
        self.send(Command::ClickExtensionAction {
            tab,
            extension_id: extension_id.to_owned(),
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

/// The engine carries out the command on its own thread.
fn run(shared: &Shared, command: Command) {
    match command {
        Command::OpenWindow { window, is_private } => sys::lb_window_open(window, is_private),
        Command::CloseWindow(window) => sys::lb_window_close(window),
        Command::SetFocusedWindow(window) => sys::lb_window_set_focused(window),
        Command::SetWindowDisplay { window, display } => sys::lb_window_set_display(
            window,
            display.id.is_some(),
            display.id.unwrap_or_default(),
            display.refresh_rate,
            display.screen_size.0,
            display.screen_size.1,
        ),
        Command::ReportWindow { window, report } => {
            let sys_report = sys::LbWindowReport {
                is_focused: report.focused,
                is_closing: report.closing,
                state: match report.state {
                    WindowState::Normal => sys::LB_WINDOW_STATE_NORMAL,
                    WindowState::Maximized => sys::LB_WINDOW_STATE_MAXIMIZED,
                    WindowState::Fullscreen => sys::LB_WINDOW_STATE_FULLSCREEN,
                },
                x: report.bounds.0,
                y: report.bounds.1,
                width: report.bounds.2,
                height: report.bounds.3,
                tabs: report.tabs.as_ptr(),
                tab_count: report.tabs.len(),
                has_current_tab: report.current_tab.is_some(),
                current_tab_index: report.current_tab.unwrap_or_default() as u32,
                moved_tab: report.moved_tab.unwrap_or_default(),
            };
            // SAFETY: The report and its tabs are valid for the call. The call copies them.
            unsafe { sys::lb_window_report(window, &sys_report) };
        }
        Command::WindowRequestDone { request, result } => {
            let (error, new_window) = match &result {
                Ok(new_window) => (None, new_window.unwrap_or_default()),
                Err(error) => (Some(error.as_str()), 0),
            };
            let (characters, length) = error.map_or((std::ptr::null(), 0), |error| {
                (error.as_ptr().cast(), error.len())
            });
            // SAFETY: The error is valid for the call. The call copies it.
            unsafe { sys::lb_window_request_done(request, characters, length, new_window) };
        }
        Command::MoveTabToWindow { tab, window } => sys::lb_tab_move_to_window(tab, window),
        Command::CreateTab {
            tab,
            window,
            text,
            size,
            scale_factor,
            active,
        } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_create(
                    tab,
                    window,
                    text.as_ptr().cast(),
                    text.len(),
                    size.width,
                    size.height,
                    scale_factor as f64,
                    active,
                )
            };
        }
        Command::CloseTab { tab, history } => {
            shared.frames.lock().remove(&tab);
            sys::lb_tab_close(tab, history == ClosedTabHistory::Keep);
        }
        Command::RestoreClosedTabHistory { closed_tab, tab } => {
            sys::lb_tab_restore_closed_history(closed_tab, tab)
        }
        Command::ForgetClosedTabHistory(tab) => sys::lb_tab_forget_closed_history(tab),
        Command::SetTabHistoryKey { tab, key } => sys::lb_tab_set_history_key(tab, key),
        Command::KeepTabHistories(keys) => {
            // SAFETY: The keys are valid for the call. The call copies them.
            unsafe { sys::lb_engine_keep_tab_histories(keys.as_ptr(), keys.len()) }
        }
        Command::SetTabActive { tab, active } => sys::lb_tab_set_active(tab, active),
        Command::SetTabPinned { tab, pinned } => sys::lb_tab_set_pinned(tab, pinned),
        Command::UnloadTab(tab) => sys::lb_tab_unload(tab),
        Command::SetTabFocused { tab, focused } => sys::lb_tab_set_focused(tab, focused),
        Command::ResizeTab {
            tab,
            size,
            scale_factor,
        } => sys::lb_tab_resize(tab, size.width, size.height, scale_factor as f64),
        Command::Load {
            tab,
            text,
            from_location_bar,
        } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe { sys::lb_tab_load(tab, text.as_ptr().cast(), text.len(), from_location_bar) };
        }
        Command::GoBack(tab) => sys::lb_tab_go_back(tab),
        Command::GoForward(tab) => sys::lb_tab_go_forward(tab),
        Command::QuerySessionHistory { tab, back } => sys::lb_tab_query_session_history(tab, back),
        Command::GoToHistoryStep { tab, step } => sys::lb_tab_go_to_history_step(tab, step),
        Command::Reload(tab) => sys::lb_tab_reload(tab),
        Command::Find {
            tab,
            text,
            case_sensitive,
        } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe { sys::lb_tab_find(tab, text.as_ptr().cast(), text.len(), case_sensitive) };
        }
        Command::FindNext(tab) => sys::lb_tab_find_next(tab),
        Command::FindPrevious(tab) => sys::lb_tab_find_previous(tab),
        Command::FindEnd(tab) => sys::lb_tab_find_end(tab),
        Command::Evaluate {
            tab,
            request,
            script,
        } => {
            // SAFETY: The script is valid for the call. The call copies it.
            unsafe { sys::lb_tab_evaluate(tab, request, script.as_ptr().cast(), script.len()) };
        }
        Command::RunScript { tab, script } => {
            // SAFETY: The script is valid for the call. The call copies it.
            unsafe { sys::lb_tab_run_script(tab, script.as_ptr().cast(), script.len()) };
        }
        Command::Stop(tab) => sys::lb_tab_stop(tab),
        Command::AnswerExternalUrl {
            tab,
            request,
            accepted,
        } => sys::lb_tab_answer_external_url(tab, request, accepted),
        Command::AnswerPaste {
            tab,
            request,
            accepted,
        } => sys::lb_tab_answer_paste(tab, request, accepted),
        Command::AnswerAuthentication {
            tab,
            request,
            credentials,
        } => {
            let (username, password) = credentials
                .as_ref()
                .map_or(("", ""), |(username, password)| {
                    (username.as_str(), password.as_str())
                });
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_tab_answer_authentication(
                    tab,
                    request,
                    credentials.is_some(),
                    username.as_ptr().cast(),
                    username.len(),
                    password.as_ptr().cast(),
                    password.len(),
                )
            };
        }
        Command::AnswerPasskeyPrompt {
            tab,
            request,
            answer,
        } => {
            let (answered, choice, pin) = match &answer {
                PasskeyAnswer::Nothing => (false, 0, None),
                PasskeyAnswer::Choice(choice) => (true, *choice, None),
                PasskeyAnswer::Pin(pin) => (true, 0, Some(pin.as_str())),
            };
            let (pin, pin_length) = pin.map_or((std::ptr::null(), 0), |pin| {
                (pin.as_ptr().cast(), pin.len())
            });
            // SAFETY: The PIN is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_answer_passkey_prompt(tab, request, answered, choice, pin, pin_length)
            };
        }
        Command::ViewSource(tab) => sys::lb_tab_view_source(tab),
        Command::OpenDevTools => sys::lb_engine_open_devtools(),
        Command::RecordNotifications => sys::lb_engine_record_notifications(),
        Command::ClickNotification(title) => {
            // SAFETY: The title is valid for the call. The call copies it.
            unsafe { sys::lb_engine_click_notification(title.as_ptr().cast(), title.len()) };
        }
        Command::CloseDevTools => sys::lb_engine_close_devtools(),
        Command::SetMuted { tab, muted } => sys::lb_tab_set_muted(tab, muted),
        Command::LookUp { tab, x, y } => sys::lb_tab_look_up(tab, x, y),
        Command::RequestAccessibilityTree(tab) => sys::lb_tab_request_accessibility_tree(tab),
        Command::AccessibilityAction { tab, node, action } => {
            let (kind, number, text, (start, end)) = match &action {
                AccessibilityAction::Press => (sys::LB_ACCESSIBILITY_ACTION_PRESS, 0., "", (0, 0)),
                AccessibilityAction::Focus => (sys::LB_ACCESSIBILITY_ACTION_FOCUS, 0., "", (0, 0)),
                AccessibilityAction::ScrollIntoView => (
                    sys::LB_ACCESSIBILITY_ACTION_SCROLL_INTO_VIEW,
                    0.,
                    "",
                    (0, 0),
                ),
                AccessibilityAction::SetValue(value) => {
                    (sys::LB_ACCESSIBILITY_ACTION_SET_VALUE, *value, "", (0, 0))
                }
                AccessibilityAction::SetText(text) => (
                    sys::LB_ACCESSIBILITY_ACTION_SET_TEXT,
                    0.,
                    text.as_str(),
                    (0, 0),
                ),
                AccessibilityAction::ReplaceSelectedText(text) => (
                    sys::LB_ACCESSIBILITY_ACTION_REPLACE_SELECTED_TEXT,
                    0.,
                    text.as_str(),
                    (0, 0),
                ),
            };
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_accessibility_action(
                    tab,
                    node,
                    kind,
                    number,
                    text.as_ptr().cast(),
                    text.len(),
                    start,
                    end,
                )
            };
        }
        Command::PointerCaptured(tab) => sys::lb_tab_pointer_captured(tab),
        Command::ExitPointerLock(tab) => sys::lb_tab_exit_pointer_lock(tab),
        Command::StopSharingDisplay(tab) => sys::lb_tab_stop_sharing_display(tab),
        Command::WatchSiteSettings { tab, watch } => sys::lb_tab_watch_site_settings(tab, watch),
        Command::SetSiteAutoplay { tab, policy } => sys::lb_tab_set_site_autoplay(
            tab,
            policy.is_some(),
            policy.map_or(0, AutoplayPolicy::code),
        ),
        Command::SetSiteForceDark { tab, enabled } => sys::lb_tab_set_site_force_dark(tab, enabled),
        Command::SetSiteContentBlocking { tab, enabled } => {
            sys::lb_tab_set_site_content_blocking(tab, enabled)
        }
        Command::SetSitePermission {
            tab,
            permission,
            decision,
        } => sys::lb_tab_set_site_permission(
            tab,
            match permission {
                Permission::Camera => sys::LB_PERMISSION_CAMERA,
                Permission::Geolocation => sys::LB_PERMISSION_GEOLOCATION,
                Permission::Microphone => sys::LB_PERMISSION_MICROPHONE,
                Permission::Notifications => sys::LB_PERMISSION_NOTIFICATIONS,
            },
            match decision {
                Some(PermissionDecision::Allow) => sys::LB_PERMISSION_DECISION_ALLOW,
                Some(PermissionDecision::AllowOnce) => sys::LB_PERMISSION_DECISION_ALLOW_ONCE,
                Some(PermissionDecision::Block) => sys::LB_PERMISSION_DECISION_BLOCK,
                None => sys::LB_PERMISSION_DECISION_ASK,
            },
        ),
        Command::ResetSiteSettings(tab) => sys::lb_tab_reset_site_settings(tab),
        Command::Zoom { tab, zoom } => sys::lb_tab_zoom(
            tab,
            match zoom {
                Zoom::In => sys::LB_ZOOM_IN,
                Zoom::Out => sys::LB_ZOOM_OUT,
                Zoom::Reset => sys::LB_ZOOM_RESET,
            },
        ),
        Command::Edit { tab, command } => sys::lb_tab_edit(
            tab,
            match command {
                EditCommand::Cut => sys::LB_EDIT_CUT,
                EditCommand::Copy => sys::LB_EDIT_COPY,
                EditCommand::Paste => sys::LB_EDIT_PASTE,
                EditCommand::SelectAll => sys::LB_EDIT_SELECT_ALL,
                EditCommand::Undo => sys::LB_EDIT_UNDO,
                EditCommand::Redo => sys::LB_EDIT_REDO,
            },
        ),
        Command::MouseEvent { tab, event } => {
            // SAFETY: The event is valid for the call. The call copies it.
            unsafe { sys::lb_tab_mouse_event(tab, &event) };
        }
        Command::PinchEvent {
            tab,
            position: (x, y),
            scale_delta,
            modifiers,
            continues_gesture,
        } => sys::lb_tab_pinch_event(tab, x, y, scale_delta, modifiers, continues_gesture),
        Command::FileDrag {
            tab,
            step,
            position: (x, y),
            modifiers,
        } => {
            let (kind, paths) = match &step {
                FileDragStep::Enter(paths) => (sys::LB_DRAG_ENTER, paths.as_slice()),
                FileDragStep::Move => (sys::LB_DRAG_MOVE, [].as_slice()),
                FileDragStep::Leave => (sys::LB_DRAG_LEAVE, [].as_slice()),
                FileDragStep::Drop => (sys::LB_DRAG_DROP, [].as_slice()),
            };
            let strings = path_strings(paths);
            // SAFETY: The paths are valid for the call. The call copies them.
            unsafe {
                sys::lb_tab_drag_event(tab, kind, x, y, modifiers, strings.as_ptr(), strings.len())
            };
        }
        Command::KeyEvent {
            tab,
            kind,
            key,
            text,
            modifiers,
            repeat,
        } => {
            let text = text.unwrap_or_default();
            let event = sys::LbKeyEvent {
                r#type: match kind {
                    KeyEventKind::Down => sys::LB_KEY_DOWN,
                    KeyEventKind::Up => sys::LB_KEY_UP,
                },
                modifiers,
                repeat,
                key: key.as_ptr().cast(),
                key_length: key.len(),
                text: text.as_ptr().cast(),
                text_length: text.len(),
            };
            // SAFETY: The event and its strings are valid for the call. The call copies them.
            unsafe { sys::lb_tab_key_event(tab, &event) };
        }
        Command::ContextMenuAction { tab, action } => {
            let (action, argument) = match action {
                ContextMenuAction::OpenLinkInNewTab => {
                    (sys::LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_TAB, 0)
                }
                ContextMenuAction::OpenLinkInNewWindow => {
                    (sys::LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_WINDOW, 0)
                }
                ContextMenuAction::OpenLinkInPrivateWindow => {
                    (sys::LB_CONTEXT_MENU_OPEN_LINK_IN_PRIVATE_WINDOW, 0)
                }
                ContextMenuAction::CopyLink => (sys::LB_CONTEXT_MENU_COPY_LINK, 0),
                ContextMenuAction::DownloadLink => (sys::LB_CONTEXT_MENU_DOWNLOAD_LINK, 0),
                ContextMenuAction::SaveLinkAs => (sys::LB_CONTEXT_MENU_SAVE_LINK_AS, 0),
                ContextMenuAction::OpenSourceInNewTab => {
                    (sys::LB_CONTEXT_MENU_OPEN_SOURCE_IN_NEW_TAB, 0)
                }
                ContextMenuAction::OpenSource => (sys::LB_CONTEXT_MENU_OPEN_SOURCE, 0),
                ContextMenuAction::CopySourceUrl => (sys::LB_CONTEXT_MENU_COPY_SOURCE_URL, 0),
                ContextMenuAction::SaveSourceAs => (sys::LB_CONTEXT_MENU_SAVE_SOURCE_AS, 0),
                ContextMenuAction::CopyImage => (sys::LB_CONTEXT_MENU_COPY_IMAGE, 0),
                ContextMenuAction::OpenSelectedUrlInNewTab => {
                    (sys::LB_CONTEXT_MENU_OPEN_SELECTED_URL_IN_NEW_TAB, 0)
                }
                ContextMenuAction::SearchSelection => (sys::LB_CONTEXT_MENU_SEARCH_SELECTION, 0),
                ContextMenuAction::ReplaceMisspelling(index) => {
                    (sys::LB_CONTEXT_MENU_REPLACE_MISSPELLING, index)
                }
                ContextMenuAction::IgnoreSpelling => (sys::LB_CONTEXT_MENU_IGNORE_SPELLING, 0),
                ContextMenuAction::LearnSpelling => (sys::LB_CONTEXT_MENU_LEARN_SPELLING, 0),
                ContextMenuAction::Media(action) => (
                    match action {
                        MediaToggle::Play => sys::LB_CONTEXT_MENU_MEDIA_TOGGLE_PLAY,
                        MediaToggle::Mute => sys::LB_CONTEXT_MENU_MEDIA_TOGGLE_MUTE,
                        MediaToggle::Controls => sys::LB_CONTEXT_MENU_MEDIA_TOGGLE_CONTROLS,
                        MediaToggle::Loop => sys::LB_CONTEXT_MENU_MEDIA_TOGGLE_LOOP,
                        MediaToggle::PictureInPicture => {
                            sys::LB_CONTEXT_MENU_MEDIA_TOGGLE_PICTURE_IN_PICTURE
                        }
                        MediaToggle::Fullscreen => sys::LB_CONTEXT_MENU_MEDIA_TOGGLE_FULLSCREEN,
                    },
                    0,
                ),
                ContextMenuAction::SetPlaybackRate(hundredths) => {
                    (sys::LB_CONTEXT_MENU_MEDIA_SET_PLAYBACK_RATE, hundredths)
                }
                ContextMenuAction::InspectElement => (sys::LB_CONTEXT_MENU_INSPECT_ELEMENT, 0),
                ContextMenuAction::CopyLinkToHighlight => {
                    (sys::LB_CONTEXT_MENU_COPY_LINK_TO_HIGHLIGHT, 0)
                }
                ContextMenuAction::LookUp => (sys::LB_CONTEXT_MENU_LOOK_UP, 0),
            };
            sys::lb_tab_context_menu_action(tab, action, argument);
        }
        Command::ClickExtensionMenuItem {
            tab,
            item,
            modifiers,
        } => sys::lb_tab_click_extension_menu_item(tab, item, modifiers),
        Command::SelectDropdownClosed { tab, request, item } => sys::lb_tab_select_dropdown_closed(
            tab,
            request,
            item.is_some(),
            item.unwrap_or_default(),
        ),
        Command::ClipboardRead { request, text } => {
            let (characters, length) = text.as_ref().map_or((std::ptr::null(), 0), |text| {
                (text.as_ptr().cast::<c_char>(), text.len())
            });
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe { sys::lb_engine_clipboard_read(request, characters, length) };
        }
        Command::SavePathChosen { request, path } => {
            let path = path
                .as_ref()
                .map(|path| path.as_os_str().as_encoded_bytes());
            let (characters, length) = path.map_or((std::ptr::null(), 0), |path| {
                (path.as_ptr().cast::<c_char>(), path.len())
            });
            // SAFETY: The path is valid for the call. The call copies it.
            unsafe { sys::lb_engine_save_path_chosen(request, characters, length) };
        }
        Command::DialogClosed {
            tab,
            accepted,
            text,
        } => {
            let (characters, length) = text.as_deref().map_or((std::ptr::null(), 0), |text| {
                (text.as_ptr().cast(), text.len())
            });
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe { sys::lb_tab_dialog_closed(tab, accepted, characters, length) };
        }
        Command::SetMarkedText { tab, text } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe { sys::lb_tab_set_marked_text(tab, text.as_ptr().cast(), text.len()) };
        }
        Command::CommitText { tab, text } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe { sys::lb_tab_commit_text(tab, text.as_ptr().cast(), text.len()) };
        }
        Command::UnmarkText(tab) => sys::lb_tab_unmark_text(tab),
        Command::PermissionPromptShown { tab, request } => {
            sys::lb_tab_permission_prompt_shown(tab, request)
        }
        Command::AnswerPermissionPrompt {
            tab,
            request,
            outcome,
            device,
            open_system_settings,
        } => {
            let outcome = match outcome {
                PermissionOutcome::AllowAlways => sys::LB_PERMISSION_ALLOW_ALWAYS,
                PermissionOutcome::AllowOnce => sys::LB_PERMISSION_ALLOW_ONCE,
                PermissionOutcome::Block => sys::LB_PERMISSION_BLOCK,
                PermissionOutcome::Dismissed => sys::LB_PERMISSION_DISMISSED,
            };
            let device = device.unwrap_or_default();
            // SAFETY: The device's ID is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_answer_permission_prompt(
                    tab,
                    request,
                    outcome,
                    device.as_ptr().cast(),
                    device.len(),
                    open_system_settings,
                )
            };
        }
        Command::FilePickerClosed { tab, paths } => {
            let strings = path_strings(&paths);
            // SAFETY: The paths are valid for the call. The call copies them.
            unsafe { sys::lb_tab_file_picker_closed(tab, strings.as_ptr(), strings.len()) };
        }
        Command::DatePickerClosed { tab, value } => {
            let (characters, length) = value.as_deref().map_or((std::ptr::null(), 0), |value| {
                (value.as_ptr().cast(), value.len())
            });
            // SAFETY: The value is valid for the call. The call copies it.
            unsafe { sys::lb_tab_date_picker_closed(tab, value.is_some(), characters, length) };
        }
        Command::ColorPickerUpdate { tab, color, closed } => {
            let packed = color.map_or(0, |color| {
                let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
                (channel(color.r) << 24)
                    | (channel(color.g) << 16)
                    | (channel(color.b) << 8)
                    | channel(color.a)
            });
            sys::lb_tab_color_picker_update(tab, color.is_some(), packed, closed);
        }
        Command::QuerySuggestions { query, text } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe { sys::lb_engine_query_suggestions(query, text.as_ptr().cast(), text.len()) };
        }
        Command::CancelSuggestions => sys::lb_engine_cancel_suggestions(),
        Command::RecordLocationBarUse(used) => {
            let kind = match used.destination_kind {
                LocationBarDestination::Url => sys::LB_LOCATION_BAR_DESTINATION_URL,
                LocationBarDestination::Search => sys::LB_LOCATION_BAR_DESTINATION_SEARCH,
                LocationBarDestination::TypedText => sys::LB_LOCATION_BAR_DESTINATION_TYPED_TEXT,
            };
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_engine_record_location_bar_use(
                    used.input.as_ptr().cast(),
                    used.input.len(),
                    used.destination.as_ptr().cast(),
                    used.destination.len(),
                    kind,
                    used.was_explicit,
                )
            };
        }
        Command::InstallExtension(path) => {
            let path = path.as_os_str().as_encoded_bytes();
            // SAFETY: The path is valid for the call. The call copies it.
            unsafe { sys::lb_engine_install_extension(path.as_ptr().cast(), path.len()) };
        }
        Command::AnswerExtensionPrompt {
            kind,
            request,
            accepted,
        } => {
            let kind = match kind {
                ExtensionPromptKind::Install => sys::LB_EXTENSION_PROMPT_INSTALL,
                ExtensionPromptKind::Permissions => sys::LB_EXTENSION_PROMPT_PERMISSIONS,
            };
            sys::lb_engine_answer_extension_prompt(kind, request, accepted);
        }
        Command::QueryTopSites { limit } => sys::lb_engine_query_top_sites(0, limit),
        Command::SetSystemAppearance { dark } => sys::lb_engine_set_system_appearance(dark),
        Command::SetShowBookmarksBar(show) => sys::lb_engine_set_show_bookmarks_bar(match show {
            ShowBookmarksBar::Always => sys::LB_SHOW_BOOKMARKS_BAR_ALWAYS,
            ShowBookmarksBar::Never => sys::LB_SHOW_BOOKMARKS_BAR_NEVER,
            ShowBookmarksBar::OnHover => sys::LB_SHOW_BOOKMARKS_BAR_ON_HOVER,
            ShowBookmarksBar::OnNewTabPage => sys::LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE,
        }),
        Command::ClickExtensionAction { tab, extension_id } => {
            // SAFETY: The ID is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_click_extension_action(
                    tab,
                    extension_id.as_ptr().cast(),
                    extension_id.len(),
                )
            };
        }
        Command::OpenExtensionOptions { tab, extension_id } => {
            // SAFETY: The ID is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_open_extension_options(
                    tab,
                    extension_id.as_ptr().cast(),
                    extension_id.len(),
                )
            };
        }
        Command::SetExtensionPinned {
            extension_id,
            pinned,
        } => {
            // SAFETY: The ID is valid for the call. The call copies it.
            unsafe {
                sys::lb_engine_set_extension_pinned(
                    extension_id.as_ptr().cast(),
                    extension_id.len(),
                    pinned,
                )
            };
        }
        Command::ExtensionPopupShown(popup_tab) => sys::lb_engine_extension_popup_shown(popup_tab),
        Command::CloseExtensionPopup(owner_tab) => sys::lb_engine_close_extension_popup(owner_tab),
        Command::ToggleExtensionSidebar { tab, extension_id } => {
            // SAFETY: The ID is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_toggle_extension_sidebar(
                    tab,
                    extension_id.as_ptr().cast(),
                    extension_id.len(),
                )
            };
        }
        Command::ExtensionSidebarPlaced(sidebar_tab) => {
            sys::lb_extension_sidebar_placed(sidebar_tab)
        }
        Command::CloseExtensionSidebar(sidebar_tab) => sys::lb_extension_sidebar_close(sidebar_tab),
        Command::ClosePictureInPicture(tab) => sys::lb_picture_in_picture_close(tab),
        Command::RequestPreview(tab) => sys::lb_tab_request_preview(tab),
        Command::TakeScreenshot {
            tab,
            request,
            full_page,
        } => sys::lb_tab_take_screenshot(tab, request, full_page),
        Command::SetSplitTab { window, tab } => {
            sys::lb_engine_set_split_tab(window, tab.unwrap_or(0))
        }
        Command::DownloadAction { id, action } => sys::lb_engine_download_action(
            id,
            match action {
                DownloadAction::Pause => sys::LB_DOWNLOAD_PAUSE,
                DownloadAction::Resume => sys::LB_DOWNLOAD_RESUME,
                DownloadAction::Cancel => sys::LB_DOWNLOAD_CANCEL,
                DownloadAction::Retry => sys::LB_DOWNLOAD_RETRY,
                DownloadAction::Remove => sys::LB_DOWNLOAD_REMOVE,
            },
        ),
        Command::SendDownloads => sys::lb_engine_send_downloads(),
        Command::SetTabSettings(settings) => {
            let settings = settings.to_sys();
            // SAFETY: The settings live through the call. The call copies them.
            unsafe { sys::lb_engine_set_tab_settings(&settings) };
        }
        Command::SetSearchEngine { name, suggestions } => {
            let name = name.unwrap_or_default();
            // SAFETY: The name is valid for the call. The call copies it.
            unsafe {
                sys::lb_engine_set_search_engine(name.as_ptr().cast(), name.len(), suggestions)
            };
        }
        Command::SetContentBlocking(enabled) => sys::lb_engine_set_content_blocking(enabled),
        Command::SetFilterListEnabled {
            identifier,
            enabled,
        } => {
            // SAFETY: The identifier is valid for the call. The call copies it.
            unsafe {
                sys::lb_engine_set_filter_list_enabled(
                    identifier.as_ptr().cast(),
                    identifier.len(),
                    enabled,
                )
            };
        }
        Command::SetColorTheme(name) => {
            // SAFETY: The name is valid for the call. The call copies it.
            unsafe { sys::lb_engine_set_color_theme(name.as_ptr().cast(), name.len()) };
        }
        Command::CompleteFirstRun => sys::lb_engine_complete_first_run(),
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

/// The strings borrow the paths.
fn path_strings(paths: &[PathBuf]) -> Vec<sys::LbString> {
    paths
        .iter()
        .map(|path| {
            let bytes = path.as_os_str().as_encoded_bytes();
            sys::LbString {
                characters: bytes.as_ptr().cast(),
                length: bytes.len(),
            }
        })
        .collect()
}

/// Also ends the helper processes of the engine. Does nothing when the engine does not run.
pub fn quit() {
    sys::lb_engine_quit();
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

/// In an app bundle, Ladybird's helper processes are next to the executable, and its resources are in the bundle's
/// `Resources`. Otherwise they are in the Ladybird build that the bridge was built with.
fn ladybird_app_directory() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(Path::to_path_buf))
        .filter(|directory| directory.join("ladybird-render").exists())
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
