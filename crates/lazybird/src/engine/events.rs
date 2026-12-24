use std::{num::NonZeroU32, path::PathBuf, sync::Arc};

use gpui::CursorStyle;
use ladybird_sys as sys;

use super::{TabId, WindowId};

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
    /// An extension made the tab the current tab of its window. Its window stays where it is.
    ActivateTab(TabId),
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
    UrlChanged {
        tab: TabId,
        url: String,
        /// The URL as a person reads it, from Ladybird: the domain in Unicode, unless it could pass for another, and
        /// percent-encoded text decoded. Only the location bar shows it.
        address_text: String,
    },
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
    WelcomeSettings(WelcomeSettings),
    /// The page that a new tab of a normal window opens: about:newtab, or a page of an extension or of the user's
    /// choice. The engine sends this when it starts, and again each time it changes.
    NewTabPage(String),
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
    /// An extension opened its sidebar in the window. Its page is `tab`, which takes input and a size as a tab does. The
    /// shell answers with [`Engine::extension_sidebar_placed`] once the sidebar shows.
    ExtensionSidebarOpened {
        window: WindowId,
        tab: TabId,
        extension_id: String,
        name: String,
    },
    ExtensionSidebarVisibility {
        tab: TabId,
        visible: bool,
    },
    ExtensionSidebarClosed(TabId),
    ExtensionSidebarLayerChanged(WindowId, Option<NonZeroU32>),
    /// The extensions whose sidebar the user can show in the window.
    ExtensionSidebars {
        window: WindowId,
        sidebars: Vec<ExtensionSidebarChoice>,
    },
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
    /// What the tab shares changed. It shares nothing once the indicator goes off.
    DisplaySharing {
        tab: TabId,
        displays: Vec<SharedDisplay>,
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
    /// A server asks the user to sign in. The engine asks one at a time. The shell must answer with
    /// [`Engine::answer_authentication`], unless the engine cancels the request first.
    Authentication(TabId, AuthenticationRequest),
    AuthenticationCancelled {
        tab: TabId,
        request: u64,
    },
    /// The answer to [`Engine::look_up`] or to [`ContextMenuAction::LookUp`].
    DictionaryLookup(TabId, DictionaryLookup),
    /// The page's accessibility tree, after [`Engine::request_accessibility_tree`], and each change to it from then on.
    AccessibilityTree(TabId, AccessibilityTreeUpdate),
    /// The node of the accessibility tree that has the focus: the root when the page itself has it.
    AccessibilityFocus {
        tab: TabId,
        node: i64,
    },
    /// A live region of the page changed. The assistive technology announces `text`.
    AccessibilityAnnouncement {
        tab: TabId,
        text: String,
        assertive: bool,
    },
    /// The page asks to lock the pointer, with `locked`, or its lock ended. The shell answers a request with
    /// [`Engine::pointer_captured`] or [`Engine::exit_pointer_lock`].
    PointerLock {
        tab: TabId,
        locked: bool,
        /// The host of the page that locks the pointer, which the shell names to the user. `None` for an opaque origin,
        /// and when the lock ended.
        host: Option<String>,
    },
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

    pub(super) fn from_code(code: u32) -> Self {
        match code {
            sys::LB_AUTOPLAY_ALLOW => Self::Allow,
            sys::LB_AUTOPLAY_BLOCK => Self::Block,
            _ => Self::BlockAudio,
        }
    }

    pub(super) fn code(self) -> u32 {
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
    pub(super) fn from_modules(modules: &[u8]) -> Option<Self> {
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

#[derive(Clone, Debug)]
pub struct AuthenticationRequest {
    pub request: u64,
    /// The origin of the server that asks.
    pub origin: String,
    /// The server is of another site than the page of the tab.
    pub other_site: bool,
    /// The connection to the server is not secure.
    pub not_private: bool,
}

/// Each indicator stays on for a few seconds after the page stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabIndicators {
    pub playing_audio: bool,
    pub using_location: bool,
    pub using_microphone: bool,
    pub using_camera: bool,
    /// The page captures a screen or a window. [`EngineEvent::DisplaySharing`] says which, before this is set.
    pub sharing_display: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedDisplayKind {
    Screen,
    Window,
}

/// A screen or a window that the page of a tab captures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedDisplay {
    pub kind: SharedDisplayKind,
    /// The name of the screen or the title of the window, which can be empty.
    pub label: String,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionSidebarChoice {
    pub id: String,
    pub name: String,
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
    pub(super) fn from_sys(settings: &sys::LbTabSettings) -> Self {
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

    pub(super) fn to_sys(self) -> sys::LbTabSettings {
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchEngine {
    pub name: String,
    pub has_suggestions: bool,
}

/// A filter list of the content blocker that comes with Ladybird.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterList {
    pub identifier: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

/// The settings that the welcome screen shows, besides the appearance and tab settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WelcomeSettings {
    pub first_run_complete: bool,
    pub search_engines: Vec<SearchEngine>,
    /// `None` when the location bar does not search.
    pub search_engine: Option<String>,
    pub search_suggestions: bool,
    pub content_blocking: bool,
    /// The lists that come with Ladybird, without those for one language.
    pub filter_lists: Vec<FilterList>,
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
    /// The text that [`ContextMenuAction::LookUp`] shows the definition of. Always `None` outside macOS.
    pub look_up_text: Option<String>,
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
    OpenLinkInNewWindow,
    OpenLinkInPrivateWindow,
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
    /// Shows the definition of [`ContextMenu::look_up_text`].
    LookUp,
}

/// Text of the page to show the definition of, drawn over the text as the page draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct DictionaryLookup {
    pub text: String,
    /// `None` draws the text in the system's font.
    pub font: Option<LookUpFont>,
    /// The start of the text's baseline, in device pixels of the page.
    pub position: (f32, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LookUpFont {
    pub family: String,
    /// A CSS font weight.
    pub weight: u16,
    pub italic: bool,
    /// In points of the screen, with the zoom of the page.
    pub point_size: f32,
    /// `None` for the font's own optical size at `point_size`.
    pub optical_size: Option<f32>,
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

#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityTreeUpdate {
    /// `nodes` are the whole tree, in place of the one held. Otherwise, they are the nodes that are new or changed.
    pub whole_tree: bool,
    pub root: i64,
    pub nodes: Vec<AccessibilityNode>,
    /// The nodes no longer in the tree.
    pub removed: Vec<i64>,
}

/// A node of a page's accessibility tree, as Ladybird reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AccessibilityNode {
    pub id: i64,
    pub children: Vec<i64>,
    /// An ARIA role, such as `button`, or `text leaf` for text, or `document` for the root.
    pub role: String,
    pub name: String,
    pub description: String,
    pub value: String,
    pub url: String,
    pub keybinding: String,
    /// In CSS pixels, relative to the nearest ancestor that has bounds, and the root's to the viewport. `None` for a
    /// node without bounds.
    pub bounds: Option<AccessibilityBounds>,
    pub states: AccessibilityStates,
    pub checked: Option<Tristate>,
    pub expanded: Option<bool>,
    pub pressed: Option<Tristate>,
    pub heading_level: Option<u32>,
    pub hierarchical_level: Option<u32>,
    pub numeric_value: Option<f64>,
    pub minimum_value: Option<f64>,
    pub maximum_value: Option<f64>,
    pub value_step: Option<f64>,
    pub table_row_count: Option<u32>,
    pub table_column_count: Option<u32>,
    pub table_row_index: Option<u32>,
    pub cell_column_index: Option<u32>,
    pub row_span: u32,
    pub column_span: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AccessibilityBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AccessibilityStates {
    pub disabled: bool,
    pub selected: bool,
    pub editable: bool,
    pub multi_line: bool,
    pub password: bool,
    pub read_only: bool,
    pub required: bool,
    pub invalid: bool,
    pub multi_selectable: bool,
    pub visited: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tristate {
    Off,
    On,
    Mixed,
}

/// What [`Engine::accessibility_action`] does to a node of the page.
#[derive(Debug, Clone, PartialEq)]
pub enum AccessibilityAction {
    /// Clicks it.
    Press,
    /// Focuses it, or shows a focus ring on it when it can't take the focus.
    Focus,
    ScrollIntoView,
    /// Sets a slider.
    SetValue(f64),
    /// Replaces the text of a text field.
    SetText(String),
    ReplaceSelectedText(String),
}
