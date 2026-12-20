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

pub type TabId = sys::LbTabId;
pub type WindowId = sys::LbWindowId;

#[derive(Debug)]
pub enum EngineEvent {
    Ready(Result<(), String>),
    /// The engine's exit code.
    Stopped(i32),
    /// The engine opened the tab itself, for example for a link with `target=_blank`.
    TabOpened {
        tab: TabId,
        opener: Option<TabId>,
        /// The window of the opener, or else the focused window with the same privacy as the tab. `None` when no such
        /// window exists. Then the tab waits until a window opens for it.
        window: Option<WindowId>,
        activate: bool,
        is_private: bool,
    },
    TabClosed(TabId),
    /// The engine closed the tab's page to free memory. The tab stays, and its page comes back when
    /// [`Engine::create_tab`] creates it again.
    TabDiscarded(TabId),
    /// The user clicked a notification of the tab's page. The window brings the tab and itself to the front.
    ShowTab(TabId),
    /// The user asked about:downloads to open the file, or with `reveal`, to show it in the file manager.
    OpenDownloadedFile {
        path: PathBuf,
        reveal: bool,
    },
    /// Outside macOS, the engine wants the text on the clipboard. Answer with [`Engine::clipboard_read`] and the same
    /// request.
    ReadClipboard(u64),
    /// Outside macOS, the engine puts this on the clipboard.
    WriteClipboard(ClipboardContent),
    TitleChanged(TabId, String),
    UrlChanged(TabId, String),
    LoadingChanged(TabId, bool),
    NavigationChanged {
        tab: TabId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// The shell takes the frame with [`Engine::take_frame`].
    FrameReady(TabId),
    FaviconChanged(TabId, Option<Frame>),
    CursorChanged(TabId, PageCursor),
    /// The color of the page's canvas. The page area shows it where the page has no frame yet.
    PageBackgroundChanged(TabId, gpui::Hsla),
    LinkHovered(TabId, Option<String>),
    /// The CoreAnimation context that the engine commits the active tab's frames into. `None` when the frames come
    /// through [`EngineEvent::FrameReady`] instead.
    RemoteLayerChanged(WindowId, Option<NonZeroU32>),
    /// The CoreAnimation context of the tab in the second pane of the split.
    SplitLayerChanged(WindowId, Option<NonZeroU32>),
    ContextMenu(TabId, ContextMenu),
    /// The options of a `<select>`, or the suggestions of a text field.
    SelectDropdown(TabId, SelectDropdown),
    SelectDropdownClosed(TabId),
    /// The shell must answer with [`Engine::save_path_chosen`].
    ChooseSavePath {
        request: u64,
        suggested_path: PathBuf,
    },
    DownloadFinished {
        name: String,
        path: PathBuf,
    },
    Error(String),
    /// The engine sends this when it starts, and again each time the Appearance settings change.
    AppearanceSettings(AppearanceSettings),
    TabSettings(TabSettings),
    /// The page could not scroll with the touchpad gesture. So the tab can go back or forward in its history with it.
    SwipeAvailable {
        tab: TabId,
        gesture: u64,
        back: bool,
    },
    /// `match_count` is `None` when the page does not know the number of matches yet.
    FindResult {
        tab: TabId,
        current_match: usize,
        match_count: Option<usize>,
    },
    ScriptResult {
        tab: TabId,
        request_id: u64,
        text: Option<String>,
    },
    /// The answer to [`Engine::request_preview`].
    TabPreview(TabId, Option<Frame>),
    /// The toolbar buttons for the active tab of `window`. Without a window, the buttons show what the extensions set
    /// for every tab.
    ExtensionActions {
        window: Option<WindowId>,
        actions: Vec<ExtensionAction>,
        has_extensions: bool,
    },
    /// `width` and `height` are in CSS pixels. Input to the popup's page goes to `popup_tab`.
    ExtensionPopup(ExtensionPopupChange),
    ExtensionPopupLayerChanged(WindowId, Option<NonZeroU32>),
    PictureInPicture(PictureInPictureChange),
    DownloadChanged(Download),
    DownloadRemoved(u64),
    /// The shell must answer with [`Engine::dialog_closed`].
    Dialog(TabId, Dialog),
    /// The shell must answer with [`Engine::file_picker_closed`].
    FilePicker {
        tab: TabId,
        allow_multiple: bool,
        /// MIME types, such as `image/*`, or extensions, such as `.png`.
        accept: Vec<String>,
    },
    /// The shell must answer with [`Engine::date_picker_closed`].
    DatePicker(TabId, DatePickerRequest),
    /// The color is the initial color of the picker. The shell must answer with [`Engine::color_picker_update`].
    ColorPicker(TabId, gpui::Rgba),
    /// The answer to the [`Engine::query_suggestions`] call with the ID in `query`. The best suggestion is first.
    /// Better suggestions can come later and replace these.
    Suggestions {
        query: u64,
        suggestions: Vec<Suggestion>,
    },
    /// The answer to [`Engine::query_top_sites`].
    TopSites(Vec<HistoryPage>),
    /// The answer to [`Engine::query_session_history`]: the pages that the tab can go to in the direction of `back`,
    /// the nearest first.
    SessionHistory {
        tab: TabId,
        back: bool,
        entries: Vec<SessionHistoryEntry>,
    },
    /// The user asked to install an extension. The shell asks the user for the file and gives it to
    /// [`Engine::install_extension`].
    ChooseExtensionFile,
    /// The shell must answer with [`Engine::answer_extension_prompt`].
    ExtensionPrompt(ExtensionPrompt),
    Notice {
        title: String,
        text: String,
    },
    /// The shell must answer with [`Engine::answer_permission_prompt`].
    PermissionPrompt(TabId, PermissionPrompt),
    /// The page no longer asks, for example because it navigated away.
    PermissionPromptCancelled {
        tab: TabId,
        request: u64,
    },
    InputMethodState(TabId, InputMethodState),
    /// The zoom level is a factor of the size of the tab's pages.
    ZoomChanged(TabId, f64),
    /// A form control rejected what the user entered. The shell shows `message` next to the control. `position` is in
    /// device pixels of the page.
    ValidationMessage {
        tab: TabId,
        position: (f32, f32),
        message: String,
    },
    /// `position` is in device pixels of the page. `text` is `None` when the pointer left the element.
    TooltipChanged {
        tab: TabId,
        position: (f32, f32),
        text: Option<String>,
    },
    TabIndicators {
        tab: TabId,
        indicators: TabIndicators,
        muted: bool,
    },
    /// The page wants to open a link with another application. The shell must answer with
    /// [`Engine::answer_external_url`].
    ExternalUrlConfirmation(TabId, ExternalUrlRequest),
    /// The page wants to read the clipboard. The user allows it with a Paste button at `position`, in device pixels of
    /// the page. The shell must answer with [`Engine::answer_paste`].
    PasteConfirmation {
        tab: TabId,
        request: u64,
        position: (f32, f32),
    },
    PasteConfirmationCancelled {
        tab: TabId,
        request: u64,
    },
    /// The port of the developer tools' server, or `None` when the server stopped.
    DevToolsChanged(Option<u16>),
    /// A step of a WebAuthn ceremony, such as a sign-in with a passkey. Each step replaces the step before it.
    /// The shell must answer with [`Engine::answer_passkey_prompt`].
    PasskeyPrompt(TabId, PasskeyPrompt),
    /// The progress of the ceremony with a phone. The security key step shows it.
    PasskeyPhoneState(TabId, PhoneState),
    /// The ceremony continued or ended without the user. So the shell removes the step, unless the step is a message.
    PasskeyPromptDismissed(TabId),
    /// The engine sends this while [`Engine::watch_site_settings`] watches the tab. `None` for a page that is not
    /// from a website.
    SiteSettings(TabId, Option<SiteSettings>),
    /// The answer to the [`Engine::take_screenshot`] call with the ID in `request`. The image is in device pixels.
    /// `None` when the engine could not take the screenshot.
    Screenshot {
        tab: TabId,
        request: u64,
        image: Option<Frame>,
    },
    /// An extension asks to change the windows or their tabs. The shell does it, and then answers with
    /// [`Engine::window_request_done`].
    WindowRequest(WindowRequest),
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowRequest {
    pub id: u64,
    pub kind: WindowRequestKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WindowRequestKind {
    /// The moves, in order.
    MoveTabs(Vec<TabMove>),
    ActivateTab(TabId),
    SetTabPinned {
        tab: TabId,
        pinned: bool,
    },
    /// Opens a window with the tab moved to it, or else with the pages, or else with a new tab page.
    OpenWindow {
        tab: Option<TabId>,
        urls: Vec<String>,
        change: WindowChange,
        private: bool,
    },
    ChangeWindow {
        window: WindowId,
        change: WindowChange,
        draw_attention: bool,
    },
    /// Closes the window as the user does.
    RemoveWindow(WindowId),
}

/// A move of a tab to the window, which may be the tab's own window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabMove {
    pub tab: TabId,
    pub window: WindowId,
    /// Where the tab ends up in the window's tabs.
    pub index: usize,
}

/// What a request changes of a window. What it leaves `None` stays as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowChange {
    pub focused: Option<bool>,
    pub state: Option<RequestedWindowState>,
    /// In points of the screen, as [`WindowReport::bounds`] has them.
    pub left: Option<i32>,
    pub top: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

impl WindowChange {
    pub fn has_bounds(&self) -> bool {
        self.left.is_some() || self.top.is_some() || self.width.is_some() || self.height.is_some()
    }
}

/// Unlike [`WindowState`], a request can minimize a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestedWindowState {
    Normal,
    Minimized,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoplayPolicy {
    Allow,
    BlockAudio,
    Block,
}

impl AutoplayPolicy {
    pub const ALL: [Self; 3] = [Self::Allow, Self::BlockAudio, Self::Block];

    pub fn label(self) -> &'static str {
        match self {
            Self::Allow => "Allow",
            Self::BlockAudio => "Block audio",
            Self::Block => "Block",
        }
    }

    fn from_code(code: u32) -> Self {
        match code {
            sys::LB_AUTOPLAY_ALLOW => Self::Allow,
            sys::LB_AUTOPLAY_BLOCK => Self::Block,
            _ => Self::BlockAudio,
        }
    }

    fn code(self) -> u32 {
        match self {
            Self::Allow => sys::LB_AUTOPLAY_ALLOW,
            Self::BlockAudio => sys::LB_AUTOPLAY_BLOCK_AUDIO,
            Self::Block => sys::LB_AUTOPLAY_BLOCK,
        }
    }
}

/// When a site has no decision, the browser asks the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    /// The grant lasts while the user stays on the site.
    AllowOnce,
    Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SitePermission {
    pub permission: Permission,
    /// `None` when the page asked for the permission and the user did not decide.
    pub decision: Option<PermissionDecision>,
    /// A one-time grant still applies. The user can keep it from the site's settings, but cannot give it there.
    pub one_time_grant_is_live: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedResource {
    pub host: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteSettings {
    pub host: String,
    /// Others on the network can read the connection that the page came over.
    pub insecure: bool,
    pub autoplay: AutoplayPolicy,
    /// The policy for sites without a choice of their own.
    pub default_autoplay: AutoplayPolicy,
    pub autoplay_is_site_choice: bool,
    pub force_dark: bool,
    pub can_force_dark: bool,
    pub content_blocking: bool,
    pub can_toggle_content_blocking: bool,
    pub blocked_resources: Vec<BlockedResource>,
    pub permissions: Vec<SitePermission>,
    /// The site has a choice of its own, and [`Engine::reset_site_settings`] can forget it.
    pub can_reset: bool,
}

#[derive(Clone, Debug)]
pub struct PasskeyPrompt {
    pub request: u64,
    /// A host, such as `example.com`.
    pub site: String,
    pub step: PasskeyStep,
}

#[derive(Clone, Debug)]
pub enum PasskeyStep {
    /// An empty list of accounts means that the browser has no passkey for the site.
    Choice {
        kind: PasskeyChoiceKind,
        options: Vec<String>,
    },
    /// Touch a security key, or scan the QR code with a phone. Only a cancel answers this step.
    SecurityKey {
        creating: bool,
        qr_code: Option<QrCode>,
    },
    Pin(PinReason),
    /// Why the ceremony cannot continue. This step needs no answer.
    Message(PasskeyMessage),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasskeyChoiceKind {
    Account,
    /// The last option is a security key.
    AccountOrSecurityKey,
    /// The user can continue to type in the form field.
    AccountForFormControl,
    /// Where to create a passkey.
    Authenticator,
    /// The system did not verify the user. The options are other ways to continue.
    OtherWaysToSignIn,
    OtherWaysToCreate,
    /// The system did not read its passkeys. The options are other ways to continue.
    PasskeysNotRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinReason {
    SecurityKeyRequired,
    SecurityKeyWrong,
    /// The user sets a new PIN for the passkeys that the browser stores.
    NewBrowserPin,
    BrowserPinRequired,
    BrowserPinWrong,
}

impl PinReason {
    pub fn shortest_pin(self) -> usize {
        match self {
            PinReason::SecurityKeyRequired | PinReason::SecurityKeyWrong => 4,
            PinReason::NewBrowserPin
            | PinReason::BrowserPinRequired
            | PinReason::BrowserPinWrong => sys::LB_SHORTEST_BROWSER_PIN,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasskeyMessage {
    SecurityKeyHasNoPasskey,
    SecurityKeyAlreadyHasPasskey,
    SecurityKeyPinBlocked,
    SecurityKeyNotSupported,
    PhoneHasNoPasskey,
    PhoneAlreadyHasPasskey,
    PhoneNotSupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneState {
    ShowsQrCode,
    BluetoothIsOff,
    BluetoothIsNotAllowed,
    NoBluetooth,
    Connecting,
    WaitingForUser,
}

/// `modules` holds the modules row by row. `true` is a dark module.
#[derive(Clone, Debug)]
pub struct QrCode {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrCode {
    /// `None` when the modules do not make a square of a QR code size. A QR code has from 21 to 177 modules on a side.
    fn from_modules(modules: &[u8]) -> Option<Self> {
        let size = (21..=177)
            .step_by(4)
            .find(|size| size * size == modules.len())?;
        Some(Self {
            size,
            modules: modules.iter().map(|module| *module != 0).collect(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasskeyAnswer {
    /// The user cancelled or closed the step.
    Nothing,
    Choice(u32),
    Pin(String),
}

#[derive(Clone, Debug)]
pub struct ExternalUrlRequest {
    pub request: u64,
    pub url: String,
    /// The origin of the page that asks. `None` when the origin is opaque.
    pub initiator: Option<String>,
    /// `None` when the application that opens the link is not known.
    pub application: Option<String>,
}

/// Each indicator stays on for a few seconds after the page stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabIndicators {
    pub playing_audio: bool,
    pub using_location: bool,
    pub using_microphone: bool,
    pub using_camera: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputMethodState {
    /// The focused field accepts text.
    pub enabled: bool,
    pub sensitive: bool,
    /// In device pixels of the page: x, y, width and height.
    pub caret: Option<[i32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Geolocation,
    Microphone,
    Notifications,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionOutcome {
    /// Allowed while the user visits the site. For notifications, allowed permanently.
    AllowAlways,
    AllowOnce,
    Block,
    /// The user closed the prompt without an answer. So the permission stays undecided.
    Dismissed,
}

#[derive(Clone, Debug)]
pub struct PermissionDevice {
    pub id: String,
    pub label: String,
    pub is_default: bool,
}

#[derive(Clone, Debug)]
pub struct PermissionPrompt {
    pub request: u64,
    pub permission: Permission,
    /// The host of the site, or "This page", or "This file".
    pub requester: String,
    /// The system denies the feature to the browser. The prompt only tells the user.
    pub system_denied_notice: bool,
    /// After the user allows the permission, the system also asks the user.
    pub show_os_hint: bool,
    pub devices: Vec<PermissionDevice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionPromptKind {
    Install,
    Permissions,
}

/// All text is plain text.
#[derive(Clone, Debug)]
pub struct ExtensionPrompt {
    pub kind: ExtensionPromptKind,
    pub request: u64,
    pub title: String,
    pub subtitle: Option<String>,
    pub intro: String,
    /// `true` marks a heading. The lines after a heading go under it.
    pub lines: Vec<(bool, String)>,
    pub notice: Option<String>,
    pub accept_label: String,
}

#[derive(Clone)]
pub struct HistoryPage {
    pub url: String,
    pub title: String,
    pub favicon_png: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionHistoryEntry {
    /// What [`Engine::go_to_history_step`] takes.
    pub step: i32,
    pub url: String,
    /// `None` when the history has no title for the page, as in private windows.
    pub title: Option<String>,
}

impl std::fmt::Debug for HistoryPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HistoryPage({}, {:?})", self.url, self.title)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    Url,
    /// A page of the browser itself, such as `about:settings`.
    BrowserPage,
    History,
    Bookmark,
    Search,
    /// No search engine is set. So the suggestion offers to choose one.
    ChooseSearchEngine,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    /// The shell loads this text when the user picks the suggestion.
    pub text: String,
    /// The location bar shows this text.
    pub display_text: String,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    /// Ladybird lets the location bar complete the typed text to this suggestion, as to a site the user visits often.
    pub can_be_inline_completed: bool,
    pub favicon: Option<Arc<gpui::Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationBarDestination {
    Url,
    Search,
    /// The text as the user typed it. The engine decides whether it is a URL or a search.
    TypedText,
}

/// The user typed `input` in the location bar and went to `destination`. The engine learns from this what to complete
/// that input to next time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocationBarUse {
    pub input: String,
    pub destination: String,
    pub destination_kind: LocationBarDestination,
    /// The user chose the suggestion themselves, not by taking the completion or the first suggestion.
    pub was_explicit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    /// Asks whether to leave a page that has data the user can lose.
    BeforeUnload,
}

#[derive(Clone, Debug)]
pub struct Dialog {
    pub kind: DialogKind,
    pub message: String,
    /// The initial text in the field of a prompt.
    pub default_text: String,
}

/// `input_type` is `date`, `time`, `datetime-local`, `month` or `week`. The values have the format that the `<input>`
/// uses.
#[derive(Clone, Debug)]
pub struct DatePickerRequest {
    pub input_type: String,
    pub value: String,
    pub minimum: String,
    pub maximum: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowBookmarksBar {
    #[default]
    Always,
    Never,
    /// While the pointer is near the top of the window.
    OnHover,
    OnNewTabPage,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppearanceSettings {
    pub interface_theme: ThemePreference,
    pub website_color_scheme: ThemePreference,
    /// The name in the settings of one of Ladybird's color themes, such as "neutral" or "harbor". The theme tints the
    /// interface.
    pub color_theme: String,
    pub show_bookmarks_bar: ShowBookmarksBar,
    pub show_home_button: bool,
}

/// The values are for the active tab.
#[derive(Clone, Debug)]
pub struct ExtensionAction {
    pub id: String,
    pub name: String,
    pub title: String,
    pub badge_text: String,
    pub badge_background_color: Option<gpui::Hsla>,
    pub badge_text_color: Option<gpui::Hsla>,
    pub enabled: bool,
    /// The user put the button in the toolbar, not in the menu of the extensions button.
    pub pinned: bool,
    pub has_options_page: bool,
    pub icon: Option<Frame>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionPopupEvent {
    Open,
    Resize,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStatus {
    InProgress,
    Paused,
    Completed,
    Canceled,
    Failed,
}

impl DownloadStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::InProgress | Self::Paused)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub path: PathBuf,
    pub status: DownloadStatus,
    pub downloaded_size: u64,
    pub total_size: Option<u64>,
    pub bytes_per_second: Option<u64>,
    pub error: Option<String>,
    pub can_resume: bool,
    pub can_retry: bool,
    pub is_waiting_to_retry: bool,
    /// In seconds since the Unix epoch.
    pub created_time: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadAction {
    Pause,
    Resume,
    Cancel,
    Retry,
    /// Forgets a download that has ended.
    Remove,
}

/// The minimum width of a tab in the tab strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HorizontalTabWidth {
    #[default]
    Small,
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabSettings {
    pub horizontal_tab_width: HorizontalTabWidth,
    pub vertical_tabs: bool,
    pub vertical_tabs_expanded: bool,
    pub vertical_tabs_expand_on_hover: bool,
    pub vertical_tabs_on_right: bool,
    /// The open sidebar holds the buttons of the toolbar and the location bar. There is no toolbar row.
    pub everything_in_sidebar: bool,
    /// `None` when the open sidebar has the default width.
    pub vertical_tabs_width: Option<u32>,
    pub restore_previous_session: bool,
}

impl TabSettings {
    fn from_sys(settings: &sys::LbTabSettings) -> Self {
        let sys::LbTabSettings {
            horizontal_tab_width,
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width,
            restore_previous_session,
        } = *settings;
        Self {
            horizontal_tab_width: match horizontal_tab_width {
                sys::LB_HORIZONTAL_TAB_WIDTH_MEDIUM => HorizontalTabWidth::Medium,
                sys::LB_HORIZONTAL_TAB_WIDTH_LARGE => HorizontalTabWidth::Large,
                _ => HorizontalTabWidth::Small,
            },
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width: (vertical_tabs_width != 0).then_some(vertical_tabs_width),
            restore_previous_session,
        }
    }

    fn to_sys(self) -> sys::LbTabSettings {
        let Self {
            horizontal_tab_width,
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width,
            restore_previous_session,
        } = self;
        sys::LbTabSettings {
            horizontal_tab_width: match horizontal_tab_width {
                HorizontalTabWidth::Small => sys::LB_HORIZONTAL_TAB_WIDTH_SMALL,
                HorizontalTabWidth::Medium => sys::LB_HORIZONTAL_TAB_WIDTH_MEDIUM,
                HorizontalTabWidth::Large => sys::LB_HORIZONTAL_TAB_WIDTH_LARGE,
            },
            vertical_tabs,
            vertical_tabs_expanded,
            vertical_tabs_expand_on_hover,
            vertical_tabs_on_right,
            everything_in_sidebar,
            vertical_tabs_width: vertical_tabs_width.unwrap_or(0),
            restore_previous_session,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextMenuKind {
    #[default]
    Page,
    Link,
    Image,
    Media,
}

#[derive(Clone, Debug, Default)]
pub struct ContextMenu {
    pub kind: ContextMenuKind,
    /// In device pixels of the page.
    pub position: (f32, f32),
    pub is_editable: bool,
    pub selected_text: Option<String>,
    /// The selected text as a URL. `None` when the text is not a URL.
    pub selected_url: Option<String>,
    /// The label of a search for the selected text. `None` when there is no search engine.
    pub search_label: Option<String>,
    pub misspelled_word: Option<String>,
    pub spelling_guesses: Vec<String>,
    pub link: Option<Link>,
    /// The URL of the image or the media.
    pub source_url: Option<String>,
    pub image_can_be_copied: bool,
    pub media: Option<MediaState>,
    /// The developer tools can show the element only while a client is connected to them.
    pub can_inspect_element: bool,
    /// The menu can copy a link that scrolls to the selected text and highlights it.
    pub makes_link_to_highlight: bool,
    /// The items of each extension follow each other, and each item follows its parent.
    pub extension_items: Vec<ExtensionMenuItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtensionMenuItem {
    pub extension_id: String,
    pub extension_name: String,
    pub id: u64,
    pub parent: Option<u64>,
    pub kind: ExtensionMenuItemKind,
    pub title: String,
    pub enabled: bool,
    pub checked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionMenuItemKind {
    Normal,
    Checkbox,
    Radio,
    Separator,
}

#[derive(Clone, Debug)]
pub struct Link {
    /// "Link", "Email Address" or "Phone Number".
    pub noun: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MediaState {
    pub is_video: bool,
    pub is_playing: bool,
    pub is_muted: bool,
    pub has_controls: bool,
    pub is_looping: bool,
    pub is_fullscreen: bool,
    pub can_enter_picture_in_picture: bool,
    pub is_picture_in_picture: bool,
    /// 1 is the normal speed. `None` when the element ignores changes to its speed.
    pub playback_rate: Option<f64>,
}

/// The action applies to the element that the menu opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuAction {
    OpenLinkInNewTab,
    CopyLink,
    DownloadLink,
    SaveLinkAs,
    /// The source is the image or the media.
    OpenSourceInNewTab,
    OpenSource,
    CopySourceUrl,
    SaveSourceAs,
    CopyImage,
    OpenSelectedUrlInNewTab,
    SearchSelection,
    /// The index of the guess in [`ContextMenu::spelling_guesses`].
    ReplaceMisspelling(u32),
    IgnoreSpelling,
    LearnSpelling,
    Media(MediaToggle),
    /// The speed of the media in hundredths of its normal speed.
    SetPlaybackRate(u32),
    InspectElement,
    CopyLinkToHighlight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaToggle {
    Play,
    Mute,
    Controls,
    Loop,
    PictureInPicture,
    Fullscreen,
}

#[derive(Clone, Debug)]
pub struct SelectDropdown {
    pub request: u64,
    /// The rectangle of the element, in device pixels of the page: x, y, width and height.
    pub rect: (f32, f32, f32, f32),
    pub items: Vec<SelectItem>,
}

impl SelectDropdown {
    /// Suggestions belong to a text field. The user continues to type in the field while they show.
    pub fn is_suggestions(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, SelectItem::Suggestion { .. }))
    }
}

#[derive(Clone, Debug)]
pub enum SelectItem {
    Option {
        id: u32,
        label: String,
        selected: bool,
        disabled: bool,
        in_group: bool,
    },
    /// The options of the group follow it.
    Group(String),
    Separator,
    Suggestion {
        id: u32,
        label: String,
        value: String,
    },
}

/// Tightly packed BGRA pixels with straight alpha. GPUI paints this format.
#[derive(Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub device_pixel_ratio: f32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Frame({}x{} at {}x)",
            self.width, self.height, self.device_pixel_ratio
        )
    }
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardContent {
    Text(String),
    Png(Vec<u8>),
}

/// `width` and `height` are in CSS pixels. Input to the popup's page goes to `popup_tab`.
#[derive(Clone, Debug)]
pub struct ExtensionPopupChange {
    pub event: ExtensionPopupEvent,
    pub popup_tab: TabId,
    pub owner_tab: TabId,
    pub extension_id: String,
    pub width: u32,
    pub height: u32,
}

/// A picture-in-picture window, which floats above the other windows and shows the video of `owner_tab`'s page. Input to
/// the window's page goes to `tab`, as for a tab, and so does the window's size.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureInPictureChange {
    pub tab: TabId,
    pub owner_tab: TabId,
    pub event: PictureInPictureEvent,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PictureInPictureEvent {
    /// `layer` is the CoreAnimation context that shows the window's page. `None` when its frames come through
    /// [`EngineEvent::FrameReady`].
    Open {
        size: PictureInPictureSize,
        layer: Option<NonZeroU32>,
    },
    /// The video changed its shape. The window takes the new size.
    Resize(PictureInPictureSize),
    LayerChanged(Option<NonZeroU32>),
    /// The user asked to watch the video in its tab again. The window closes with [`PictureInPictureEvent::Close`].
    BackToTab,
    /// The page handled the press of the primary button. A drag of a press that the page did not claim moves the window.
    PressHandled {
        page_claimed_press: bool,
    },
    Close,
}

/// In CSS pixels. The window keeps the aspect ratio of `size`, between `minimum` and `maximum`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureInPictureSize {
    pub size: gpui::Size<f32>,
    pub minimum: gpui::Size<f32>,
    pub maximum: gpui::Size<f32>,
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
    SetMuted {
        tab: TabId,
        muted: bool,
    },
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

/// The cursor that a page shows over itself.
#[derive(Clone, Debug, PartialEq)]
pub enum PageCursor {
    Standard(CursorStyle),
    /// CSS `cursor: none`.
    Hidden,
    Image(Arc<CursorImage>),
}

impl Default for PageCursor {
    fn default() -> Self {
        Self::Standard(CursorStyle::Arrow)
    }
}

impl PageCursor {
    /// GPUI has no hidden cursor and no cursor images. So where GPUI sets the cursor, those show the arrow.
    pub fn style(&self) -> CursorStyle {
        match self {
            Self::Standard(style) => *style,
            Self::Hidden | Self::Image(_) => CursorStyle::Arrow,
        }
    }
}

/// An image that a page shows as its cursor, one pixel to a point.
#[derive(Debug, PartialEq)]
pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    /// Not premultiplied.
    pub bgra: Vec<u8>,
    pub hotspot_x: i32,
    pub hotspot_y: i32,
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
            let paths: Vec<&[u8]> = paths
                .iter()
                .map(|path| path.as_os_str().as_encoded_bytes())
                .collect();
            let strings: Vec<sys::LbString> = paths
                .iter()
                .map(|path| sys::LbString {
                    characters: path.as_ptr().cast(),
                    length: path.len(),
                })
                .collect();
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
pub enum KeyEventKind {
    Down,
    Up,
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

pub fn profile_directory() -> Result<PathBuf> {
    if let Some(directory) = std::env::var_os("LAZYBIRD_PROFILE_DIR") {
        return Ok(PathBuf::from(directory));
    }
    Ok(application_data_directory()?.join("Lazybird/Profile"))
}

/// The system's directory for the data of applications.
/// In an app bundle, Ladybird's helper processes are next to the executable, and its resources are in the bundle's
/// `Resources`. Otherwise they are in the Ladybird build that the bridge was built with.
fn ladybird_app_directory() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(Path::to_path_buf))
        .filter(|directory| directory.join("ladybird-render").exists())
        .unwrap_or_else(|| PathBuf::from(sys::LADYBIRD_APP_DIRECTORY))
}

pub fn application_data_directory() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    Ok(std::cfg_select! {
        target_os = "macos" => home.join("Library/Application Support"),
        _ => std::env::var_os("XDG_DATA_HOME")
            .filter(|directory| !directory.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share")),
    })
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

fn callbacks(context: *mut c_void) -> sys::LbCallbacks {
    sys::LbCallbacks {
        context,
        ready: on_ready,
        tab_opened: on_tab_opened,
        tab_closed: on_tab_closed,
        title_changed: on_title_changed,
        url_changed: on_url_changed,
        loading_changed: on_loading_changed,
        navigation_changed: on_navigation_changed,
        frame: on_frame,
        favicon_changed: on_favicon_changed,
        cursor_changed: on_cursor_changed,
        link_hovered: on_link_hovered,
        remote_layer_changed: on_remote_layer_changed,
        context_menu: on_context_menu,
        select_dropdown: on_select_dropdown,
        select_dropdown_closed: on_select_dropdown_closed,
        choose_save_path: on_choose_save_path,
        download_finished: on_download_finished,
        error: on_error,
        appearance_settings_changed: on_appearance_settings_changed,
        dialog: on_dialog,
        file_picker: on_file_picker,
        date_picker: on_date_picker,
        color_picker: on_color_picker,
        suggestions: on_suggestions,
        top_sites: on_top_sites,
        choose_extension_file: on_choose_extension_file,
        extension_prompt: on_extension_prompt,
        notice: on_notice,
        tab_settings_changed: on_tab_settings_changed,
        swipe_available: on_swipe_available,
        find_result: on_find_result,
        script_result: on_script_result,
        download_changed: on_download_changed,
        download_removed: on_download_removed,
        permission_prompt: on_permission_prompt,
        permission_prompt_cancelled: on_permission_prompt_cancelled,
        input_method_state: on_input_method_state,
        zoom_changed: on_zoom_changed,
        validation_message: on_validation_message,
        tooltip_changed: on_tooltip_changed,
        tab_indicators_changed: on_tab_indicators_changed,
        external_url_confirmation: on_external_url_confirmation,
        paste_confirmation: on_paste_confirmation,
        paste_confirmation_cancelled: on_paste_confirmation_cancelled,
        devtools_changed: on_devtools_changed,
        passkey_prompt: on_passkey_prompt,
        passkey_phone_state: on_passkey_phone_state,
        passkey_prompt_dismissed: on_passkey_prompt_dismissed,
        site_settings: on_site_settings,
        screenshot: on_screenshot,
        tab_discarded: on_tab_discarded,
        open_downloaded_file: on_open_downloaded_file,
        read_clipboard: on_read_clipboard,
        write_clipboard: on_write_clipboard,
        image_cursor_changed: on_image_cursor_changed,
        tab_preview: on_tab_preview,
        extension_actions_changed: on_extension_actions_changed,
        extension_popup: on_extension_popup,
        window_request: on_window_request,
        page_background_changed: on_page_background_changed,
        picture_in_picture: on_picture_in_picture,
        session_history: on_session_history,
        show_tab: on_show_tab,
    }
}

unsafe extern "C" fn on_session_history(
    context: *mut c_void,
    tab: TabId,
    back: bool,
    entries: *const sys::LbSessionHistoryEntry,
    entry_count: usize,
) {
    // SAFETY: The engine calls back with its context and `entry_count` entries that are valid for the call.
    let (shared, entries) = unsafe {
        (
            shared(context),
            if entries.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(entries, entry_count)
            },
        )
    };
    let entries = entries
        .iter()
        .map(|entry| SessionHistoryEntry {
            step: entry.step,
            // SAFETY: The strings of the entry are valid for the call.
            url: unsafe { lb_string(entry.url) }.unwrap_or_default(),
            title: unsafe { lb_string(entry.title) }.filter(|title| !title.is_empty()),
        })
        .collect();
    shared.send(EngineEvent::SessionHistory { tab, back, entries });
}

unsafe extern "C" fn on_picture_in_picture(
    context: *mut c_void,
    update: *const sys::LbPictureInPicture,
) {
    // SAFETY: The engine calls back with its context and an update that is valid for the call.
    let (shared, update) = unsafe { (shared(context), &*update) };
    let layer = NonZeroU32::new(update.context_id);
    let size = PictureInPictureSize {
        size: gpui::size(update.width as f32, update.height as f32),
        minimum: gpui::size(update.minimum_width as f32, update.minimum_height as f32),
        maximum: gpui::size(update.maximum_width as f32, update.maximum_height as f32),
    };
    let event = match update.event {
        sys::LB_PICTURE_IN_PICTURE_OPEN => PictureInPictureEvent::Open { size, layer },
        sys::LB_PICTURE_IN_PICTURE_RESIZE => PictureInPictureEvent::Resize(size),
        sys::LB_PICTURE_IN_PICTURE_REMOTE_LAYER => PictureInPictureEvent::LayerChanged(layer),
        sys::LB_PICTURE_IN_PICTURE_BACK_TO_TAB => PictureInPictureEvent::BackToTab,
        sys::LB_PICTURE_IN_PICTURE_PRESS_HANDLED => PictureInPictureEvent::PressHandled {
            page_claimed_press: update.page_claimed_press,
        },
        _ => PictureInPictureEvent::Close,
    };
    shared.send(EngineEvent::PictureInPicture(PictureInPictureChange {
        tab: update.tab,
        owner_tab: update.owner_tab,
        event,
    }));
}

unsafe extern "C" fn on_page_background_changed(context: *mut c_void, tab: TabId, color: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PageBackgroundChanged(
        tab,
        gpui::rgba(color).into(),
    ));
}

unsafe extern "C" fn on_window_request(context: *mut c_void, request: *const sys::LbWindowRequest) {
    // SAFETY: The engine calls back with its context and a request whose moves and URLs are valid for the call.
    let (shared, request) = unsafe { (shared(context), &*request) };
    // SAFETY: As above.
    let moves = unsafe { slice_or_empty(request.moves, request.move_count) };
    // SAFETY: As above.
    let urls = unsafe { slice_or_empty(request.urls, request.url_count) }
        .iter()
        // SAFETY: As above.
        .filter_map(|url| unsafe { lb_string(*url) })
        .collect();
    let change = WindowChange {
        focused: request.has_focused.then_some(request.focused),
        state: request.has_state.then_some(match request.state {
            sys::LB_WINDOW_STATE_MINIMIZED => RequestedWindowState::Minimized,
            sys::LB_WINDOW_STATE_MAXIMIZED => RequestedWindowState::Maximized,
            sys::LB_WINDOW_STATE_FULLSCREEN => RequestedWindowState::Fullscreen,
            _ => RequestedWindowState::Normal,
        }),
        left: request.has_left.then_some(request.left),
        top: request.has_top.then_some(request.top),
        width: request.has_width.then_some(request.width),
        height: request.has_height.then_some(request.height),
    };
    let kind = match request.kind {
        sys::LB_WINDOW_REQUEST_MOVE_TABS => WindowRequestKind::MoveTabs(
            moves
                .iter()
                .map(|tab_move| TabMove {
                    tab: tab_move.tab,
                    window: tab_move.window,
                    index: tab_move.index as usize,
                })
                .collect(),
        ),
        sys::LB_WINDOW_REQUEST_ACTIVATE_TAB => WindowRequestKind::ActivateTab(request.tab),
        sys::LB_WINDOW_REQUEST_SET_TAB_PINNED => WindowRequestKind::SetTabPinned {
            tab: request.tab,
            pinned: request.pinned,
        },
        sys::LB_WINDOW_REQUEST_OPEN_WINDOW => WindowRequestKind::OpenWindow {
            tab: (request.tab != 0).then_some(request.tab),
            urls,
            change,
            private: request.is_private,
        },
        sys::LB_WINDOW_REQUEST_CHANGE_WINDOW => WindowRequestKind::ChangeWindow {
            window: request.window,
            change,
            draw_attention: request.draw_attention,
        },
        sys::LB_WINDOW_REQUEST_REMOVE_WINDOW => WindowRequestKind::RemoveWindow(request.window),
        kind => {
            let error = format!("The browser cannot do request {kind}");
            // SAFETY: The error is valid for the call. The call copies it.
            unsafe {
                sys::lb_window_request_done(request.id, error.as_ptr().cast(), error.len(), 0)
            };
            return;
        }
    };
    shared.send(EngineEvent::WindowRequest(WindowRequest {
        id: request.id,
        kind,
    }));
}

/// # Safety
///
/// When `items` is not null, it points to `count` valid items.
unsafe fn slice_or_empty<'a, T>(items: *const T, count: usize) -> &'a [T] {
    if items.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: The caller passes valid items.
        unsafe { slice::from_raw_parts(items, count) }
    }
}

unsafe extern "C" fn on_extension_actions_changed(
    context: *mut c_void,
    window: WindowId,
    actions: *const sys::LbExtensionAction,
    action_count: usize,
    has_extensions: bool,
) {
    // SAFETY: The engine calls back with its context and `action_count` actions. Their strings and icons are valid for
    // the call.
    let (shared, actions) = unsafe {
        (
            shared(context),
            if actions.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(actions, action_count)
            },
        )
    };
    let color = |rgba: u32| (rgba != 0).then(|| gpui::Hsla::from(gpui::rgba(rgba)));
    let actions = actions
        .iter()
        .map(|action| {
            // SAFETY: As above.
            let text = |string| unsafe { lb_string(string) }.unwrap_or_default();
            let icon =
                (!action.icon_bgra.is_null() && action.icon_width != 0 && action.icon_height != 0)
                    .then(|| {
                        Frame {
                            width: action.icon_width,
                            height: action.icon_height,
                            device_pixel_ratio: 1.,
                            // SAFETY: As above.
                            bgra: unsafe {
                                copy_pixels(
                                    action.icon_width,
                                    action.icon_height,
                                    action.icon_stride,
                                    action.icon_bgra,
                                    false,
                                )
                            },
                        }
                    });
            ExtensionAction {
                id: text(action.id),
                name: text(action.name),
                title: text(action.title),
                badge_text: text(action.badge_text),
                badge_background_color: color(action.badge_background_color),
                badge_text_color: color(action.badge_text_color),
                enabled: action.enabled,
                pinned: action.pinned,
                has_options_page: action.has_options_page,
                icon,
            }
        })
        .collect();
    shared.send(EngineEvent::ExtensionActions {
        window: (window != 0).then_some(window),
        actions,
        has_extensions,
    });
}

unsafe extern "C" fn on_extension_popup(
    context: *mut c_void,
    event: u32,
    popup_tab: TabId,
    owner_tab: TabId,
    extension_id: sys::LbString,
    width: u32,
    height: u32,
) {
    // SAFETY: The engine calls back with its context and the ID, which is valid for the call.
    let (shared, extension_id) = unsafe { (shared(context), lb_string(extension_id)) };
    shared.send(EngineEvent::ExtensionPopup(ExtensionPopupChange {
        event: match event {
            sys::LB_EXTENSION_POPUP_OPEN => ExtensionPopupEvent::Open,
            sys::LB_EXTENSION_POPUP_RESIZE => ExtensionPopupEvent::Resize,
            _ => ExtensionPopupEvent::Close,
        },
        popup_tab,
        owner_tab,
        extension_id: extension_id.unwrap_or_default(),
        width,
        height,
    }));
}

unsafe extern "C" fn on_tab_preview(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let preview = (width != 0 && height != 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.,
        // SAFETY: The engine passes `height` rows of pixels, `stride` bytes apart. They are valid for the call.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, true) },
    });
    shared.send(EngineEvent::TabPreview(tab, preview));
}

unsafe extern "C" fn on_screenshot(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let image = (width != 0 && height != 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.,
        // SAFETY: The engine passes `height` rows of pixels, `stride` bytes apart. They are valid for the call. The
        // frames of a page are opaque, whatever their format says. The page paints its canvas color under them.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, true) },
    });
    shared.send(EngineEvent::Screenshot {
        tab,
        request,
        image,
    });
}

unsafe extern "C" fn on_download_changed(context: *mut c_void, download: *const sys::LbDownload) {
    // SAFETY: The engine calls back with its context and a download. Its strings are valid for the call.
    let (shared, download) = unsafe { (shared(context), &*download) };
    // SAFETY: As above.
    let text = |string| unsafe { lb_string(string) };
    let download = Download {
        id: download.id,
        url: text(download.url).unwrap_or_default(),
        path: text(download.path).unwrap_or_default().into(),
        status: match download.status {
            sys::LB_DOWNLOAD_PAUSED => DownloadStatus::Paused,
            sys::LB_DOWNLOAD_COMPLETED => DownloadStatus::Completed,
            sys::LB_DOWNLOAD_CANCELED => DownloadStatus::Canceled,
            sys::LB_DOWNLOAD_FAILED => DownloadStatus::Failed,
            _ => DownloadStatus::InProgress,
        },
        downloaded_size: download.downloaded_size,
        total_size: u64::try_from(download.total_size).ok(),
        bytes_per_second: u64::try_from(download.bytes_per_second).ok(),
        error: text(download.error),
        can_resume: download.can_resume,
        can_retry: download.can_retry,
        is_waiting_to_retry: download.is_waiting_to_retry,
        created_time: download.created_time,
    };
    shared.send(EngineEvent::DownloadChanged(download));
}

unsafe extern "C" fn on_permission_prompt(
    context: *mut c_void,
    tab: TabId,
    prompt: *const sys::LbPermissionPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt. Its strings and devices are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let devices = if prompt.devices.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `device_count` devices.
        unsafe { slice::from_raw_parts(prompt.devices, prompt.device_count) }
    };
    let permission = match prompt.permission {
        sys::LB_PERMISSION_CAMERA => Permission::Camera,
        sys::LB_PERMISSION_MICROPHONE => Permission::Microphone,
        sys::LB_PERMISSION_NOTIFICATIONS => Permission::Notifications,
        _ => Permission::Geolocation,
    };
    shared.send(EngineEvent::PermissionPrompt(
        tab,
        PermissionPrompt {
            request: prompt.request_id,
            permission,
            // SAFETY: The strings are valid for the call.
            requester: unsafe { lb_string(prompt.requester) }.unwrap_or_default(),
            system_denied_notice: prompt.system_denied_notice,
            show_os_hint: prompt.show_os_hint,
            devices: devices
                .iter()
                .map(|device| PermissionDevice {
                    // SAFETY: The strings are valid for the call.
                    id: unsafe { lb_string(device.id) }.unwrap_or_default(),
                    // SAFETY: The strings are valid for the call.
                    label: unsafe { lb_string(device.label) }.unwrap_or_default(),
                    is_default: device.is_default,
                })
                .collect(),
        },
    ));
}

unsafe extern "C" fn on_input_method_state(
    context: *mut c_void,
    tab: TabId,
    state: *const sys::LbInputMethodState,
) {
    // SAFETY: The engine calls back with its context and a state that is valid for the call.
    let (shared, state) = unsafe { (shared(context), &*state) };
    shared.send(EngineEvent::InputMethodState(
        tab,
        InputMethodState {
            enabled: state.enabled,
            sensitive: state.sensitive,
            caret: state.has_caret.then_some([
                state.caret_x,
                state.caret_y,
                state.caret_width,
                state.caret_height,
            ]),
        },
    ));
}

unsafe extern "C" fn on_permission_prompt_cancelled(
    context: *mut c_void,
    tab: TabId,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PermissionPromptCancelled { tab, request });
}

unsafe extern "C" fn on_download_removed(context: *mut c_void, id: u64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::DownloadRemoved(id));
}

unsafe extern "C" fn on_find_result(
    context: *mut c_void,
    tab: TabId,
    current_match: u64,
    match_count: i64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::FindResult {
        tab,
        current_match: current_match as usize,
        match_count: usize::try_from(match_count).ok(),
    });
}

unsafe extern "C" fn on_script_result(
    context: *mut c_void,
    tab: TabId,
    request_id: u64,
    text: *const c_char,
    text_length: usize,
) {
    // SAFETY: The engine calls back with its context and a string that is valid for the call. The string can be null.
    let (shared, text) = unsafe { (shared(context), string(text, text_length)) };
    shared.send(EngineEvent::ScriptResult {
        tab,
        request_id,
        text,
    });
}

unsafe extern "C" fn on_swipe_available(
    context: *mut c_void,
    tab: TabId,
    gesture: u64,
    back: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::SwipeAvailable { tab, gesture, back });
}

unsafe extern "C" fn on_tab_settings_changed(
    context: *mut c_void,
    settings: *const sys::LbTabSettings,
) {
    // SAFETY: The engine calls back with its context and settings that are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    shared.send(EngineEvent::TabSettings(TabSettings::from_sys(settings)));
}

unsafe extern "C" fn on_choose_extension_file(context: *mut c_void) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ChooseExtensionFile);
}

unsafe extern "C" fn on_extension_prompt(
    context: *mut c_void,
    prompt: *const sys::LbExtensionPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt. Its strings and lines are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let lines = if prompt.lines.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `line_count` lines.
        unsafe { slice::from_raw_parts(prompt.lines, prompt.line_count) }
    };
    // SAFETY: Every string of the prompt is valid for the call.
    let string = |string| unsafe { lb_string(string) }.filter(|string| !string.is_empty());
    shared.send(EngineEvent::ExtensionPrompt(ExtensionPrompt {
        kind: if prompt.kind == sys::LB_EXTENSION_PROMPT_PERMISSIONS {
            ExtensionPromptKind::Permissions
        } else {
            ExtensionPromptKind::Install
        },
        request: prompt.request_id,
        title: string(prompt.title).unwrap_or_default(),
        subtitle: string(prompt.subtitle),
        intro: string(prompt.intro).unwrap_or_default(),
        lines: lines
            .iter()
            .map(|line| (line.is_heading, string(line.text).unwrap_or_default()))
            .collect(),
        notice: string(prompt.notice),
        accept_label: string(prompt.accept_label).unwrap_or_else(|| "OK".into()),
    }));
}

unsafe extern "C" fn on_notice(context: *mut c_void, title: sys::LbString, text: sys::LbString) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, title, text) = unsafe { (shared(context), lb_string(title), lb_string(text)) };
    shared.send(EngineEvent::Notice {
        title: title.unwrap_or_default(),
        text: text.unwrap_or_default(),
    });
}

unsafe extern "C" fn on_top_sites(
    context: *mut c_void,
    _request_id: u64,
    pages: *const sys::LbPage,
    page_count: usize,
) {
    // SAFETY: The engine calls back with its context and `page_count` pages that are valid for the call.
    let (shared, pages) = unsafe {
        (
            shared(context),
            if pages.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(pages, page_count)
            },
        )
    };
    let pages = pages
        .iter()
        .map(|page| HistoryPage {
            // SAFETY: The strings and the favicon of the page are valid for the call.
            url: unsafe { lb_string(page.url) }.unwrap_or_default(),
            title: unsafe { lb_string(page.title) }.unwrap_or_default(),
            favicon_png: (!page.favicon_png.is_null() && page.favicon_png_length > 0).then(|| {
                // SAFETY: The favicon is `favicon_png_length` bytes.
                unsafe { slice::from_raw_parts(page.favicon_png, page.favicon_png_length) }.to_vec()
            }),
        })
        .collect();
    shared.send(EngineEvent::TopSites(pages));
}

unsafe extern "C" fn on_suggestions(
    context: *mut c_void,
    query: u64,
    suggestions: *const sys::LbSuggestion,
    suggestion_count: usize,
    _is_final: bool,
) {
    // SAFETY: The engine calls back with its context and `suggestion_count` suggestions that are valid for the call.
    let (shared, suggestions) = unsafe {
        (
            shared(context),
            if suggestions.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(suggestions, suggestion_count)
            },
        )
    };
    let suggestions = suggestions
        .iter()
        .map(|suggestion| {
            // SAFETY: The strings of the suggestion are valid for the call.
            let string = |string| unsafe { lb_string(string) }.filter(|string| !string.is_empty());
            Suggestion {
                kind: match suggestion.kind {
                    sys::LB_SUGGESTION_BROWSER_PAGE => SuggestionKind::BrowserPage,
                    sys::LB_SUGGESTION_HISTORY => SuggestionKind::History,
                    sys::LB_SUGGESTION_BOOKMARK => SuggestionKind::Bookmark,
                    sys::LB_SUGGESTION_SEARCH => SuggestionKind::Search,
                    sys::LB_SUGGESTION_CHOOSE_SEARCH_ENGINE => SuggestionKind::ChooseSearchEngine,
                    _ => SuggestionKind::Url,
                },
                text: string(suggestion.text).unwrap_or_default(),
                display_text: string(suggestion.display_text).unwrap_or_default(),
                title: string(suggestion.title),
                subtitle: string(suggestion.subtitle),
                can_be_inline_completed: suggestion.can_be_inline_completed,
                favicon: (!suggestion.favicon_png.is_null() && suggestion.favicon_png_length > 0)
                    .then(|| {
                        // SAFETY: The favicon is `favicon_png_length` bytes, valid for the call.
                        let png = unsafe {
                            slice::from_raw_parts(
                                suggestion.favicon_png,
                                suggestion.favicon_png_length,
                            )
                        };
                        Arc::new(gpui::Image::from_bytes(
                            gpui::ImageFormat::PNG,
                            crate::favicon::shrink_favicon_png(
                                png.to_vec(),
                                crate::favicon::SMALL_FAVICON,
                            ),
                        ))
                    }),
            }
        })
        .collect();
    shared.send(EngineEvent::Suggestions { query, suggestions });
}

unsafe extern "C" fn on_dialog(
    context: *mut c_void,
    tab: TabId,
    kind: u32,
    message: sys::LbString,
    default_text: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, message, default_text) =
        unsafe { (shared(context), lb_string(message), lb_string(default_text)) };
    let kind = match kind {
        sys::LB_DIALOG_CONFIRM => DialogKind::Confirm,
        sys::LB_DIALOG_PROMPT => DialogKind::Prompt,
        sys::LB_DIALOG_BEFORE_UNLOAD => DialogKind::BeforeUnload,
        _ => DialogKind::Alert,
    };
    shared.send(EngineEvent::Dialog(
        tab,
        Dialog {
            kind,
            message: message.unwrap_or_default(),
            default_text: default_text.unwrap_or_default(),
        },
    ));
}

unsafe extern "C" fn on_file_picker(
    context: *mut c_void,
    tab: TabId,
    allow_multiple: bool,
    accept: *const sys::LbString,
    accept_count: usize,
) {
    // SAFETY: The engine calls back with its context and `accept_count` strings that are valid for the call.
    let (shared, accept) = unsafe {
        (
            shared(context),
            if accept.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(accept, accept_count)
            },
        )
    };
    let accept = accept
        .iter()
        // SAFETY: Each string is valid for the call.
        .filter_map(|string| unsafe { lb_string(*string) })
        .collect();
    shared.send(EngineEvent::FilePicker {
        tab,
        allow_multiple,
        accept,
    });
}

unsafe extern "C" fn on_date_picker(
    context: *mut c_void,
    tab: TabId,
    input_type: sys::LbString,
    value: sys::LbString,
    minimum: sys::LbString,
    maximum: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, request) = unsafe {
        (
            shared(context),
            DatePickerRequest {
                input_type: lb_string(input_type).unwrap_or_default(),
                value: lb_string(value).unwrap_or_default(),
                minimum: lb_string(minimum).unwrap_or_default(),
                maximum: lb_string(maximum).unwrap_or_default(),
            },
        )
    };
    shared.send(EngineEvent::DatePicker(tab, request));
}

unsafe extern "C" fn on_color_picker(context: *mut c_void, tab: TabId, color: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ColorPicker(tab, gpui::rgba(color)));
}

/// # Safety
///
/// `context` must be the pointer to [`Shared`] that [`Engine::start`] passed to the engine.
unsafe fn shared<'a>(context: *mut c_void) -> &'a Shared {
    // SAFETY: The caller passes the context that the engine started with. The context outlives the engine.
    unsafe { &*(context as *const Shared) }
}

/// # Safety
///
/// `characters` must point to `length` bytes, or be null.
unsafe fn string(characters: *const c_char, length: usize) -> Option<String> {
    if characters.is_null() {
        return None;
    }
    // SAFETY: The caller passes `length` valid bytes.
    let bytes = unsafe { slice::from_raw_parts(characters.cast::<u8>(), length) };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// # Safety
///
/// `bgra` must point to `height` rows of at least `width * 4` bytes, `stride` bytes apart.
unsafe fn copy_pixels(
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
) -> Vec<u8> {
    let row_length = width as usize * 4;
    let height = height as usize;
    let mut pixels = Vec::with_capacity(row_length * height);
    if stride == row_length {
        // SAFETY: The rows are contiguous, so the whole image is `row_length * height` bytes.
        pixels.extend_from_slice(unsafe { slice::from_raw_parts(bgra, row_length * height) });
    } else {
        for row in 0..height {
            // SAFETY: Each row starts `stride` bytes after the row before it. Each row holds `row_length` bytes.
            pixels.extend_from_slice(unsafe {
                slice::from_raw_parts(bgra.add(row * stride), row_length)
            });
        }
    }
    if opaque {
        // SAFETY: Any four bytes are a valid u32.
        let (head, words, tail) = unsafe { pixels.align_to_mut::<u32>() };
        debug_assert!(
            head.is_empty() && tail.is_empty(),
            "a Vec<u8> of pixels is aligned for u32"
        );
        for word in words {
            *word |= u32::from_le_bytes([0, 0, 0, 0xff]);
        }
    }
    pixels
}

unsafe extern "C" fn on_ready(
    context: *mut c_void,
    ok: bool,
    error: *const c_char,
    error_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, error) = unsafe { (shared(context), string(error, error_length)) };
    let result = if ok {
        Ok(())
    } else {
        Err(error.unwrap_or_else(|| "unknown error".into()))
    };
    shared.send(EngineEvent::Ready(result));
}

unsafe extern "C" fn on_tab_opened(
    context: *mut c_void,
    tab: TabId,
    opener: TabId,
    window: WindowId,
    activate: bool,
    is_private: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabOpened {
        tab,
        opener: (opener != 0).then_some(opener),
        window: (window != 0).then_some(window),
        activate,
        is_private,
    });
}

unsafe extern "C" fn on_zoom_changed(context: *mut c_void, tab: TabId, zoom_level: f64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ZoomChanged(tab, zoom_level));
}

unsafe extern "C" fn on_validation_message(
    context: *mut c_void,
    tab: TabId,
    x: i32,
    y: i32,
    message: *const c_char,
    message_length: usize,
) {
    // SAFETY: The engine calls back with its context and a message that is valid for the call.
    let (shared, message) = unsafe { (shared(context), string(message, message_length)) };
    shared.send(EngineEvent::ValidationMessage {
        tab,
        position: (x as f32, y as f32),
        message: message.unwrap_or_default(),
    });
}

unsafe extern "C" fn on_tooltip_changed(
    context: *mut c_void,
    tab: TabId,
    x: i32,
    y: i32,
    text: *const c_char,
    text_length: usize,
) {
    // SAFETY: The engine calls back with its context and a text that is valid for the call. The text can be null.
    let (shared, text) = unsafe { (shared(context), string(text, text_length)) };
    shared.send(EngineEvent::TooltipChanged {
        tab,
        position: (x as f32, y as f32),
        text: text.filter(|text| !text.trim().is_empty()),
    });
}

unsafe extern "C" fn on_tab_indicators_changed(
    context: *mut c_void,
    tab: TabId,
    indicators: u32,
    muted: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::TabIndicators {
        tab,
        indicators: TabIndicators {
            playing_audio: indicators & sys::LB_TAB_INDICATOR_PLAYING_AUDIO != 0,
            using_location: indicators & sys::LB_TAB_INDICATOR_USING_LOCATION != 0,
            using_microphone: indicators & sys::LB_TAB_INDICATOR_USING_MICROPHONE != 0,
            using_camera: indicators & sys::LB_TAB_INDICATOR_USING_CAMERA != 0,
        },
        muted,
    });
}

unsafe extern "C" fn on_external_url_confirmation(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    url: sys::LbString,
    initiator: sys::LbString,
    application: sys::LbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let shared = unsafe { shared(context) };
    // SAFETY: As above.
    let text = |string| unsafe { lb_string(string) }.filter(|text| !text.is_empty());
    shared.send(EngineEvent::ExternalUrlConfirmation(
        tab,
        ExternalUrlRequest {
            request,
            url: text(url).unwrap_or_default(),
            initiator: text(initiator),
            application: text(application),
        },
    ));
}

unsafe extern "C" fn on_paste_confirmation(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    x: i32,
    y: i32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasteConfirmation {
        tab,
        request,
        position: (x as f32, y as f32),
    });
}

unsafe extern "C" fn on_paste_confirmation_cancelled(
    context: *mut c_void,
    tab: TabId,
    request: u64,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasteConfirmationCancelled { tab, request });
}

unsafe extern "C" fn on_passkey_prompt(
    context: *mut c_void,
    tab: TabId,
    prompt: *const sys::LbPasskeyPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt. Its strings and QR code are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let options = if prompt.options.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `option_count` options.
        unsafe { slice::from_raw_parts(prompt.options, prompt.option_count) }
    };
    let qr_code = if prompt.qr_code.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `qr_code_length` bytes of QR code.
        unsafe { slice::from_raw_parts(prompt.qr_code, prompt.qr_code_length) }
    };
    let step = match prompt.step {
        sys::LB_PASSKEY_STEP_CHOICE => PasskeyStep::Choice {
            kind: match prompt.kind {
                sys::LB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY => {
                    PasskeyChoiceKind::AccountOrSecurityKey
                }
                sys::LB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL => {
                    PasskeyChoiceKind::AccountForFormControl
                }
                sys::LB_PASSKEY_CHOICE_AUTHENTICATOR => PasskeyChoiceKind::Authenticator,
                sys::LB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN => {
                    PasskeyChoiceKind::OtherWaysToSignIn
                }
                sys::LB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE => PasskeyChoiceKind::OtherWaysToCreate,
                sys::LB_PASSKEY_CHOICE_PASSKEYS_NOT_READ => PasskeyChoiceKind::PasskeysNotRead,
                _ => PasskeyChoiceKind::Account,
            },
            options: options
                .iter()
                // SAFETY: The strings are valid for the call.
                .map(|option| unsafe { lb_string(*option) }.unwrap_or_default())
                .collect(),
        },
        sys::LB_PASSKEY_STEP_SECURITY_KEY => PasskeyStep::SecurityKey {
            creating: prompt.kind == sys::LB_SECURITY_KEY_CREATE_PASSKEY,
            qr_code: QrCode::from_modules(qr_code),
        },
        sys::LB_PASSKEY_STEP_PIN => PasskeyStep::Pin(match prompt.kind {
            sys::LB_PIN_SECURITY_KEY_WRONG => PinReason::SecurityKeyWrong,
            sys::LB_PIN_NEW_BROWSER_PIN => PinReason::NewBrowserPin,
            sys::LB_PIN_BROWSER_PIN_REQUIRED => PinReason::BrowserPinRequired,
            sys::LB_PIN_BROWSER_PIN_WRONG => PinReason::BrowserPinWrong,
            _ => PinReason::SecurityKeyRequired,
        }),
        _ => PasskeyStep::Message(match prompt.kind {
            sys::LB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY => {
                PasskeyMessage::SecurityKeyAlreadyHasPasskey
            }
            sys::LB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED => {
                PasskeyMessage::SecurityKeyPinBlocked
            }
            sys::LB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED => {
                PasskeyMessage::SecurityKeyNotSupported
            }
            sys::LB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY => PasskeyMessage::PhoneHasNoPasskey,
            sys::LB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY => {
                PasskeyMessage::PhoneAlreadyHasPasskey
            }
            sys::LB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED => PasskeyMessage::PhoneNotSupported,
            _ => PasskeyMessage::SecurityKeyHasNoPasskey,
        }),
    };
    shared.send(EngineEvent::PasskeyPrompt(
        tab,
        PasskeyPrompt {
            request: prompt.request_id,
            // SAFETY: The strings are valid for the call.
            site: unsafe { lb_string(prompt.site) }.unwrap_or_default(),
            step,
        },
    ));
}

unsafe extern "C" fn on_passkey_phone_state(context: *mut c_void, tab: TabId, state: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let state = match state {
        sys::LB_PHONE_BLUETOOTH_IS_OFF => PhoneState::BluetoothIsOff,
        sys::LB_PHONE_BLUETOOTH_IS_NOT_ALLOWED => PhoneState::BluetoothIsNotAllowed,
        sys::LB_PHONE_NO_BLUETOOTH => PhoneState::NoBluetooth,
        sys::LB_PHONE_CONNECTING => PhoneState::Connecting,
        sys::LB_PHONE_WAITING_FOR_USER => PhoneState::WaitingForUser,
        _ => PhoneState::ShowsQrCode,
    };
    shared.send(EngineEvent::PasskeyPhoneState(tab, state));
}

unsafe extern "C" fn on_passkey_prompt_dismissed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::PasskeyPromptDismissed(tab));
}

unsafe extern "C" fn on_site_settings(
    context: *mut c_void,
    tab: TabId,
    settings: *const sys::LbSiteSettings,
) {
    // SAFETY: The engine calls back with its context and settings. Their strings and arrays are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    if !settings.has_site {
        shared.send(EngineEvent::SiteSettings(tab, None));
        return;
    }
    let blocked_resources = if settings.blocked_resources.is_null() {
        &[][..]
    } else {
        // SAFETY: The settings have `blocked_resource_count` blocked resources.
        unsafe {
            slice::from_raw_parts(settings.blocked_resources, settings.blocked_resource_count)
        }
    };
    let permissions = if settings.permissions.is_null() {
        &[][..]
    } else {
        // SAFETY: The settings have `permission_count` permissions.
        unsafe { slice::from_raw_parts(settings.permissions, settings.permission_count) }
    };
    let site_settings = SiteSettings {
        // SAFETY: The string is valid for the call.
        host: unsafe { lb_string(settings.host) }.unwrap_or_default(),
        insecure: settings.insecure,
        autoplay: AutoplayPolicy::from_code(settings.autoplay),
        default_autoplay: AutoplayPolicy::from_code(settings.default_autoplay),
        autoplay_is_site_choice: settings.autoplay_is_site_choice,
        force_dark: settings.force_dark,
        can_force_dark: settings.can_force_dark,
        content_blocking: settings.content_blocking,
        can_toggle_content_blocking: settings.can_toggle_content_blocking,
        blocked_resources: blocked_resources
            .iter()
            .map(|resource| BlockedResource {
                // SAFETY: The strings are valid for the call.
                host: unsafe { lb_string(resource.host) }.unwrap_or_default(),
                kind: unsafe { lb_string(resource.kind) }.unwrap_or_default(),
            })
            .collect(),
        permissions: permissions
            .iter()
            .map(|permission| SitePermission {
                permission: match permission.permission {
                    sys::LB_PERMISSION_CAMERA => Permission::Camera,
                    sys::LB_PERMISSION_MICROPHONE => Permission::Microphone,
                    sys::LB_PERMISSION_NOTIFICATIONS => Permission::Notifications,
                    _ => Permission::Geolocation,
                },
                decision: match permission.decision {
                    sys::LB_PERMISSION_DECISION_ALLOW => Some(PermissionDecision::Allow),
                    sys::LB_PERMISSION_DECISION_ALLOW_ONCE => Some(PermissionDecision::AllowOnce),
                    sys::LB_PERMISSION_DECISION_BLOCK => Some(PermissionDecision::Block),
                    _ => None,
                },
                one_time_grant_is_live: permission.one_time_grant_is_live,
            })
            .collect(),
        can_reset: settings.can_reset,
    };
    shared.send(EngineEvent::SiteSettings(tab, Some(site_settings)));
}

unsafe extern "C" fn on_devtools_changed(context: *mut c_void, enabled: bool, port: u16) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::DevToolsChanged(enabled.then_some(port)));
}

unsafe extern "C" fn on_tab_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.frames.lock().remove(&tab);
    shared.send(EngineEvent::TabClosed(tab));
}

unsafe extern "C" fn on_read_clipboard(context: *mut c_void, request: u64) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ReadClipboard(request));
}

unsafe extern "C" fn on_write_clipboard(
    context: *mut c_void,
    data: *const u8,
    length: usize,
    is_png: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let data = if data.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `length` bytes at `data`, valid for the call.
        unsafe { slice::from_raw_parts(data, length) }
    };
    shared.send(EngineEvent::WriteClipboard(if is_png {
        ClipboardContent::Png(data.to_vec())
    } else {
        ClipboardContent::Text(String::from_utf8_lossy(data).into_owned())
    }));
}

unsafe extern "C" fn on_open_downloaded_file(
    context: *mut c_void,
    path: sys::LbString,
    reveal: bool,
) {
    // SAFETY: The engine calls back with its context, and the path is valid for the call.
    let (shared, path) = unsafe { (shared(context), lb_string(path)) };
    if let Some(path) = path {
        shared.send(EngineEvent::OpenDownloadedFile {
            path: path.into(),
            reveal,
        });
    }
}

unsafe extern "C" fn on_show_tab(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ShowTab(tab));
}

unsafe extern "C" fn on_tab_discarded(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.frames.lock().remove(&tab);
    shared.send(EngineEvent::TabDiscarded(tab));
}

unsafe extern "C" fn on_title_changed(
    context: *mut c_void,
    tab: TabId,
    title: *const c_char,
    title_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, title) = unsafe { (shared(context), string(title, title_length)) };
    shared.send(EngineEvent::TitleChanged(tab, title.unwrap_or_default()));
}

unsafe extern "C" fn on_url_changed(
    context: *mut c_void,
    tab: TabId,
    url: *const c_char,
    url_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, url) = unsafe { (shared(context), string(url, url_length)) };
    shared.send(EngineEvent::UrlChanged(tab, url.unwrap_or_default()));
}

unsafe extern "C" fn on_loading_changed(context: *mut c_void, tab: TabId, is_loading: bool) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::LoadingChanged(tab, is_loading));
}

unsafe extern "C" fn on_navigation_changed(
    context: *mut c_void,
    tab: TabId,
    can_go_back: bool,
    can_go_forward: bool,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::NavigationChanged {
        tab,
        can_go_back,
        can_go_forward,
    });
}

#[allow(clippy::too_many_arguments, reason = "the signature of the C callback")]
unsafe extern "C" fn on_frame(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
    opaque: bool,
    device_pixel_ratio: f64,
) {
    if width == 0 || height == 0 || bgra.is_null() {
        return;
    }
    // SAFETY: The engine calls back with its context and a frame of `height` rows, `stride` bytes apart.
    let (shared, bgra) = unsafe {
        (
            shared(context),
            copy_pixels(width, height, stride, bgra, opaque),
        )
    };
    let frame = Frame {
        width,
        height,
        device_pixel_ratio: device_pixel_ratio as f32,
        bgra,
    };
    // Send `FrameReady` only for an empty slot. For a full slot, the engine already sent it, and the shell did not take
    // the frame yet.
    if shared.frames.lock().insert(tab, frame).is_none() {
        shared.send(EngineEvent::FrameReady(tab));
    }
}

unsafe extern "C" fn on_favicon_changed(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    stride: usize,
    bgra: *const u8,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let favicon = (width > 0 && height > 0 && !bgra.is_null()).then(|| Frame {
        width,
        height,
        device_pixel_ratio: 1.0,
        // SAFETY: The engine passes an image of `height` rows, `stride` bytes apart.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, false) },
    });
    shared.send(EngineEvent::FaviconChanged(tab, favicon));
}

unsafe extern "C" fn on_cursor_changed(context: *mut c_void, tab: TabId, cursor: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let style = match cursor {
        sys::LB_CURSOR_HIDDEN => {
            shared.send(EngineEvent::CursorChanged(tab, PageCursor::Hidden));
            return;
        }
        sys::LB_CURSOR_HAND => CursorStyle::PointingHand,
        sys::LB_CURSOR_IBEAM => CursorStyle::IBeam,
        sys::LB_CURSOR_CROSSHAIR => CursorStyle::Crosshair,
        sys::LB_CURSOR_RESIZE_HORIZONTAL => CursorStyle::ResizeLeftRight,
        sys::LB_CURSOR_RESIZE_VERTICAL => CursorStyle::ResizeUpDown,
        sys::LB_CURSOR_RESIZE_DIAGONAL_TLBR => CursorStyle::ResizeUpLeftDownRight,
        sys::LB_CURSOR_RESIZE_DIAGONAL_BLTR => CursorStyle::ResizeUpRightDownLeft,
        sys::LB_CURSOR_RESIZE_COLUMN => CursorStyle::ResizeColumn,
        sys::LB_CURSOR_RESIZE_ROW => CursorStyle::ResizeRow,
        sys::LB_CURSOR_OPEN_HAND => CursorStyle::OpenHand,
        sys::LB_CURSOR_CLOSED_HAND => CursorStyle::ClosedHand,
        sys::LB_CURSOR_NOT_ALLOWED => CursorStyle::OperationNotAllowed,
        sys::LB_CURSOR_DRAG_COPY => CursorStyle::DragCopy,
        sys::LB_CURSOR_DRAG_LINK => CursorStyle::DragLink,
        _ => CursorStyle::Arrow,
    };
    shared.send(EngineEvent::CursorChanged(tab, PageCursor::Standard(style)));
}

unsafe extern "C" fn on_image_cursor_changed(
    context: *mut c_void,
    tab: TabId,
    width: u32,
    height: u32,
    bgra: *const u8,
    hotspot_x: i32,
    hotspot_y: i32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    if width == 0 || height == 0 || bgra.is_null() {
        return;
    }
    let image = CursorImage {
        width,
        height,
        // SAFETY: The engine passes an image of `height` rows of `width * 4` bytes.
        bgra: unsafe { copy_pixels(width, height, width as usize * 4, bgra, false) },
        hotspot_x,
        hotspot_y,
    };
    shared.send(EngineEvent::CursorChanged(
        tab,
        PageCursor::Image(Arc::new(image)),
    ));
}

unsafe extern "C" fn on_link_hovered(
    context: *mut c_void,
    tab: TabId,
    url: *const c_char,
    url_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, url) = unsafe { (shared(context), string(url, url_length)) };
    shared.send(EngineEvent::LinkHovered(tab, url));
}

unsafe extern "C" fn on_remote_layer_changed(
    context: *mut c_void,
    window: WindowId,
    pane: u32,
    context_id: u32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let context_id = NonZeroU32::new(context_id);
    shared.send(match pane {
        sys::LB_PANE_SPLIT => EngineEvent::SplitLayerChanged(window, context_id),
        sys::LB_PANE_EXTENSION_POPUP => EngineEvent::ExtensionPopupLayerChanged(window, context_id),
        _ => EngineEvent::RemoteLayerChanged(window, context_id),
    });
}

/// # Safety
///
/// The characters of the string must be `length` valid bytes, or null.
unsafe fn lb_string(string: sys::LbString) -> Option<String> {
    // SAFETY: The caller passes a valid string.
    unsafe { self::string(string.characters, string.length) }
}

unsafe extern "C" fn on_context_menu(
    context: *mut c_void,
    tab: TabId,
    menu: *const sys::LbContextMenu,
) {
    // SAFETY: The engine calls back with its context and a menu. Its strings are valid for the call.
    let (shared, menu) = unsafe { (shared(context), &*menu) };
    let spelling_guesses = if menu.spelling_guesses.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `spelling_guess_count` guesses.
        unsafe { slice::from_raw_parts(menu.spelling_guesses, menu.spelling_guess_count) }
    };
    let extension_items = if menu.extension_items.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `extension_item_count` items.
        unsafe { slice::from_raw_parts(menu.extension_items, menu.extension_item_count) }
    };
    // SAFETY: Every string of the menu is valid for the call.
    let menu = unsafe {
        ContextMenu {
            kind: match menu.kind {
                sys::LB_CONTEXT_MENU_LINK => ContextMenuKind::Link,
                sys::LB_CONTEXT_MENU_IMAGE => ContextMenuKind::Image,
                sys::LB_CONTEXT_MENU_MEDIA => ContextMenuKind::Media,
                _ => ContextMenuKind::Page,
            },
            position: (menu.x, menu.y),
            is_editable: menu.is_editable,
            selected_text: lb_string(menu.selected_text),
            selected_url: lb_string(menu.selected_url),
            search_label: lb_string(menu.search_label),
            misspelled_word: lb_string(menu.misspelled_word),
            spelling_guesses: spelling_guesses
                .iter()
                .filter_map(|guess| lb_string(*guess))
                .collect(),
            link: lb_string(menu.link_url).map(|_| Link {
                noun: lb_string(menu.link_noun).unwrap_or_else(|| "Link".into()),
            }),
            source_url: lb_string(menu.source_url),
            image_can_be_copied: menu.image_can_be_copied,
            media: (menu.kind == sys::LB_CONTEXT_MENU_MEDIA).then_some(MediaState {
                is_video: menu.media_is_video,
                is_playing: menu.media_is_playing,
                is_muted: menu.media_is_muted,
                has_controls: menu.media_has_controls,
                is_looping: menu.media_is_looping,
                is_fullscreen: menu.media_is_fullscreen,
                can_enter_picture_in_picture: menu.media_can_enter_picture_in_picture,
                is_picture_in_picture: menu.media_is_picture_in_picture,
                playback_rate: (menu.media_playback_rate > 0.).then_some(menu.media_playback_rate),
            }),
            can_inspect_element: menu.can_inspect_element,
            makes_link_to_highlight: menu.makes_link_to_highlight,
            extension_items: extension_items
                .iter()
                .map(|item| ExtensionMenuItem {
                    extension_id: lb_string(item.extension_id).unwrap_or_default(),
                    extension_name: lb_string(item.extension_name).unwrap_or_default(),
                    id: item.id,
                    parent: item.has_parent.then_some(item.parent_id),
                    kind: match item.kind {
                        sys::LB_EXTENSION_MENU_ITEM_CHECKBOX => ExtensionMenuItemKind::Checkbox,
                        sys::LB_EXTENSION_MENU_ITEM_RADIO => ExtensionMenuItemKind::Radio,
                        sys::LB_EXTENSION_MENU_ITEM_SEPARATOR => ExtensionMenuItemKind::Separator,
                        _ => ExtensionMenuItemKind::Normal,
                    },
                    title: lb_string(item.title).unwrap_or_default(),
                    enabled: item.enabled,
                    checked: item.checked,
                })
                .collect(),
        }
    };
    shared.send(EngineEvent::ContextMenu(tab, menu));
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn on_select_dropdown(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    items: *const sys::LbSelectItem,
    item_count: usize,
) {
    // SAFETY: The engine calls back with its context and `item_count` items. Their strings are valid for the call.
    let (shared, items) = unsafe {
        (
            shared(context),
            if items.is_null() {
                &[][..]
            } else {
                slice::from_raw_parts(items, item_count)
            },
        )
    };
    let items = items
        .iter()
        .map(|item| {
            // SAFETY: The strings of the item are valid for the call.
            let (label, value) = unsafe {
                (
                    lb_string(item.label).unwrap_or_default(),
                    lb_string(item.value).unwrap_or_default(),
                )
            };
            match item.kind {
                sys::LB_SELECT_ITEM_GROUP => SelectItem::Group(label),
                sys::LB_SELECT_ITEM_SEPARATOR => SelectItem::Separator,
                sys::LB_SELECT_ITEM_SUGGESTION => SelectItem::Suggestion {
                    id: item.id,
                    label,
                    value,
                },
                _ => SelectItem::Option {
                    id: item.id,
                    label,
                    selected: item.selected,
                    disabled: item.disabled,
                    in_group: item.in_group,
                },
            }
        })
        .collect();
    shared.send(EngineEvent::SelectDropdown(
        tab,
        SelectDropdown {
            request,
            rect: (x, y, width, height),
            items,
        },
    ));
}

unsafe extern "C" fn on_select_dropdown_closed(context: *mut c_void, tab: TabId) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::SelectDropdownClosed(tab));
}

unsafe extern "C" fn on_choose_save_path(
    context: *mut c_void,
    request: u64,
    suggested_path: *const c_char,
    suggested_path_length: usize,
) {
    // SAFETY: The engine calls back with its context and a valid string.
    let (shared, suggested_path) = unsafe {
        (
            shared(context),
            string(suggested_path, suggested_path_length),
        )
    };
    shared.send(EngineEvent::ChooseSavePath {
        request,
        suggested_path: suggested_path.unwrap_or_default().into(),
    });
}

unsafe extern "C" fn on_download_finished(
    context: *mut c_void,
    name: *const c_char,
    name_length: usize,
    path: *const c_char,
    path_length: usize,
) {
    // SAFETY: The engine calls back with its context and valid strings.
    let (shared, name, path) = unsafe {
        (
            shared(context),
            string(name, name_length),
            string(path, path_length),
        )
    };
    shared.send(EngineEvent::DownloadFinished {
        name: name.unwrap_or_default(),
        path: path.unwrap_or_default().into(),
    });
}

unsafe extern "C" fn on_appearance_settings_changed(
    context: *mut c_void,
    settings: *const sys::LbAppearanceSettings,
) {
    // SAFETY: The engine calls back with its context and settings. Their strings are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    let theme_preference = |value| match value {
        sys::LB_THEME_PREFERENCE_LIGHT => ThemePreference::Light,
        sys::LB_THEME_PREFERENCE_DARK => ThemePreference::Dark,
        _ => ThemePreference::System,
    };
    let settings = AppearanceSettings {
        interface_theme: theme_preference(settings.interface_theme),
        website_color_scheme: theme_preference(settings.website_color_scheme),
        // SAFETY: The string is valid for the call.
        color_theme: unsafe { lb_string(settings.color_theme) }.unwrap_or_default(),
        show_bookmarks_bar: match settings.show_bookmarks_bar {
            sys::LB_SHOW_BOOKMARKS_BAR_NEVER => ShowBookmarksBar::Never,
            sys::LB_SHOW_BOOKMARKS_BAR_ON_HOVER => ShowBookmarksBar::OnHover,
            sys::LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE => ShowBookmarksBar::OnNewTabPage,
            _ => ShowBookmarksBar::Always,
        },
        show_home_button: settings.show_home_button,
    };
    shared.send(EngineEvent::AppearanceSettings(settings));
}

unsafe extern "C" fn on_error(context: *mut c_void, message: *const c_char, message_length: usize) {
    // SAFETY: The engine calls back with its context and a valid string.
    let (shared, message) = unsafe { (shared(context), string(message, message_length)) };
    shared.send(EngineEvent::Error(message.unwrap_or_default()));
}
