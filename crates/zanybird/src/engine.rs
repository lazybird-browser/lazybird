//! A safe handle to the Ladybird engine, which runs on a dedicated thread of its own.
//!
//! Commands go to the engine through [`Engine`], from any thread. What the engine reports comes back as
//! [`EngineEvent`]s, in order, except for frames: a tab's newest frame waits in a slot until the shell takes it with
//! [`Engine::take_frame`], so that a shell that falls behind skips frames instead of queueing them.

use std::{
    collections::HashMap,
    ffi::{CString, c_char, c_void},
    num::NonZeroU32,
    path::PathBuf,
    slice,
    sync::Arc,
};

use anyhow::{Context as _, Result};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{App, CursorStyle};
use ladybird_sys as sys;
use parking_lot::Mutex;

pub type TabId = sys::ZbTabId;
/// A window of the shell, which shows its own tabs.
pub type WindowId = sys::ZbWindowId;

#[derive(Debug)]
pub enum EngineEvent {
    Ready(Result<(), String>),
    /// The engine stopped, with this exit code.
    Stopped(i32),
    /// The engine opened a tab for a page, as for a link with `target=_blank`.
    TabOpened {
        tab: TabId,
        opener: Option<TabId>,
        /// The window that the tab is in: its opener's, or the focused one, as private as the tab. None is when no
        /// window is, and the tab waits for a window to be opened for it.
        window: Option<WindowId>,
        activate: bool,
        is_private: bool,
    },
    TabClosed(TabId),
    TitleChanged(TabId, String),
    UrlChanged(TabId, String),
    LoadingChanged(TabId, bool),
    NavigationChanged {
        tab: TabId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// A new frame of the tab waits in its slot.
    FrameReady(TabId),
    FaviconChanged(TabId, Option<Frame>),
    CursorChanged(TabId, CursorStyle),
    LinkHovered(TabId, Option<String>),
    /// The CoreAnimation context that the active tab's frames are committed into, or `None` when the frames come
    /// through [`EngineEvent::FrameReady`] instead.
    RemoteLayerChanged(WindowId, Option<NonZeroU32>),
    /// The CoreAnimation context that shows the tab in the split's second pane.
    SplitLayerChanged(WindowId, Option<NonZeroU32>),
    /// The user asked for a context menu in the tab's page.
    ContextMenu(TabId, ContextMenu),
    /// The tab's page wants the options of a `<select>`, or the suggestions of a text field, shown.
    SelectDropdown(TabId, SelectDropdown),
    /// The tab's page closed the options it asked to show.
    SelectDropdownClosed(TabId),
    /// The engine asks where to save a download, which [`Engine::save_path_chosen`] answers.
    ChooseSavePath {
        request: u64,
        suggested_path: PathBuf,
    },
    DownloadFinished {
        name: String,
        path: PathBuf,
    },
    Error(String),
    /// The Appearance section of the settings, once the engine starts and each time it changes.
    AppearanceSettings(AppearanceSettings),
    TabSettings(TabSettings),
    /// The tab may go back or forward through its history with the touchpad gesture, which it could not scroll by.
    SwipeAvailable {
        tab: TabId,
        gesture: u64,
        back: bool,
    },
    /// Which match of the text the tab's page found it shows, of how many, if it knows yet.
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
    /// A picture of what the tab's page last showed, which `Engine::request_preview` asked for.
    TabPreview(TabId, Option<Frame>),
    /// The toolbar buttons of the extensions, and whether any extension is loaded.
    ExtensionActions {
        actions: Vec<ExtensionAction>,
        has_extensions: bool,
    },
    /// An extension's popup opened, changed its size, in CSS pixels, or closed. Its page's input goes to `popup_tab`.
    ExtensionPopup {
        event: ExtensionPopupEvent,
        popup_tab: TabId,
        owner_tab: TabId,
        width: u32,
        height: u32,
    },
    /// The CoreAnimation context that shows the extension's popup.
    ExtensionPopupLayerChanged(WindowId, Option<NonZeroU32>),
    DownloadChanged(Download),
    DownloadRemoved(u64),
    /// The page asks the user something, which [`Engine::dialog_closed`] answers.
    Dialog(TabId, Dialog),
    /// The page wants files picked, which [`Engine::file_picker_closed`] answers.
    FilePicker {
        tab: TabId,
        allow_multiple: bool,
        /// What the page accepts: MIME types such as `image/*`, or extensions such as `.png`.
        accept: Vec<String>,
    },
    /// The page wants a date or a time picked, which [`Engine::date_picker_closed`] answers.
    DatePicker(TabId, DatePickerRequest),
    /// The page wants a color picked, starting from this one, which [`Engine::color_picker_update`] answers.
    ColorPicker(TabId, gpui::Rgba),
    /// Suggestions for what [`Engine::query_suggestions`] was given with this ID, best first. Better ones may follow,
    /// which replace them.
    Suggestions {
        query: u64,
        suggestions: Vec<Suggestion>,
    },
    /// The sites the user visits most, which [`Engine::query_top_sites`] asked for.
    TopSites(Vec<HistoryPage>),
    /// The user asked to install an extension, from a file that the shell asks for.
    ChooseExtensionFile,
    /// Asks the user about an extension, which [`Engine::answer_extension_prompt`] answers.
    ExtensionPrompt(ExtensionPrompt),
    /// Something the user should know, as about their extensions.
    Notice {
        title: String,
        text: String,
    },
    /// The tab's page asks for a permission, which [`Engine::answer_permission_prompt`] answers.
    PermissionPrompt(TabId, PermissionPrompt),
    /// The tab's page no longer asks, as when it navigated away.
    PermissionPromptCancelled {
        tab: TabId,
        request: u64,
    },
    /// The page's focused field changed what it tells an input method.
    InputMethodState(TabId, InputMethodState),
    /// The tab's zoom level changed, as a factor of its pages' size.
    ZoomChanged(TabId, f64),
    /// A form control of the tab's page did not take what the user entered, which the message says, to be shown next to
    /// the control, at this position in device pixels of the page.
    ValidationMessage {
        tab: TabId,
        position: (f32, f32),
        message: String,
    },
    /// The pointer rests on an element of the tab's page with a title, at this position in device pixels of the page,
    /// or left it.
    TooltipChanged {
        tab: TabId,
        position: (f32, f32),
        text: Option<String>,
    },
    /// What the tab shows that its page does, and whether its sound is muted.
    TabIndicators {
        tab: TabId,
        indicators: TabIndicators,
        muted: bool,
    },
    /// The page wants to open a link with another application, which [`Engine::answer_external_url`] answers.
    ExternalUrlConfirmation(TabId, ExternalUrlRequest),
    /// The page wants to read the clipboard, which the user allows with a Paste button at this position in device
    /// pixels of the page, and [`Engine::answer_paste`] answers.
    PasteConfirmation {
        tab: TabId,
        request: u64,
        position: (f32, f32),
    },
    PasteConfirmationCancelled {
        tab: TabId,
        request: u64,
    },
    /// The developer tools' server started, listening on this port, or stopped.
    DevToolsChanged(Option<u16>),
    /// A step of a WebAuthn ceremony of the tab's page, as signing in with a passkey, which takes the place of the step
    /// before it, and which [`Engine::answer_passkey_prompt`] answers.
    PasskeyPrompt(TabId, PasskeyPrompt),
    /// How far the ceremony is with a phone, for the security key step that shows.
    PasskeyPhoneState(TabId, PhoneState),
    /// The ceremony went on or ended without the user, which takes its step away, unless the step is a message.
    PasskeyPromptDismissed(TabId),
    /// The settings of the site of the tab's page, while [`Engine::watch_site_settings`] watches them, or none for a page
    /// that is not from a website.
    SiteSettings(TabId, Option<SiteSettings>),
    /// The screenshot that [`Engine::take_screenshot`] asked for with the ID, in device pixels, or none when the engine
    /// could not take it.
    Screenshot {
        tab: TabId,
        request: u64,
        image: Option<Frame>,
    },
}

/// Whether media may play on its own, with sound or at all.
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
            sys::ZB_AUTOPLAY_ALLOW => Self::Allow,
            sys::ZB_AUTOPLAY_BLOCK => Self::Block,
            _ => Self::BlockAudio,
        }
    }

    fn code(self) -> u32 {
        match self {
            Self::Allow => sys::ZB_AUTOPLAY_ALLOW,
            Self::BlockAudio => sys::ZB_AUTOPLAY_BLOCK_AUDIO,
            Self::Block => sys::ZB_AUTOPLAY_BLOCK,
        }
    }
}

/// What the user decided about a permission of a site. A site without a decision is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    /// A one-time grant, which lasts while the user is on the site.
    AllowOnce,
    Block,
}

/// A permission of a site that the user decided, or that its page asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SitePermission {
    pub permission: Permission,
    pub decision: Option<PermissionDecision>,
    /// A one-time grant still holds, which the user can keep but not give from the site's settings.
    pub one_time_grant_is_live: bool,
}

/// What content blocking kept the page from loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedResource {
    pub host: String,
    pub kind: String,
}

/// The settings of a site, as Ladybird's site settings panel shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteSettings {
    pub host: String,
    /// The page came over a connection that others on the network can read.
    pub insecure: bool,
    /// The policy that applies to the site, and the one that applies to sites without a choice of their own.
    pub autoplay: AutoplayPolicy,
    pub default_autoplay: AutoplayPolicy,
    pub autoplay_is_site_choice: bool,
    pub force_dark: bool,
    pub can_force_dark: bool,
    pub content_blocking: bool,
    pub can_toggle_content_blocking: bool,
    pub blocked_resources: Vec<BlockedResource>,
    pub permissions: Vec<SitePermission>,
    /// The site has a choice of its own that [`Engine::reset_site_settings`] would forget.
    pub can_reset: bool,
}

/// A step of a WebAuthn ceremony that the user is shown or asked.
#[derive(Clone, Debug)]
pub struct PasskeyPrompt {
    pub request: u64,
    /// The site that asks, as `example.com`.
    pub site: String,
    pub step: PasskeyStep,
}

#[derive(Clone, Debug)]
pub enum PasskeyStep {
    /// Choose one of the options: accounts to sign in as, or where to create a passkey. No accounts means the browser
    /// has no passkey for the site.
    Choice {
        kind: PasskeyChoiceKind,
        options: Vec<String>,
    },
    /// Touch a security key, or scan the QR code with a phone. Only cancelling answers it.
    SecurityKey {
        creating: bool,
        qr_code: Option<QrCode>,
    },
    Pin(PinReason),
    /// Why the ceremony can't go on, which needs no answer.
    Message(PasskeyMessage),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasskeyChoiceKind {
    Account,
    /// The accounts, and a security key as the last option.
    AccountOrSecurityKey,
    /// The accounts, for a form field that the user is in and can go on typing in.
    AccountForFormControl,
    /// Where to create a passkey.
    Authenticator,
    /// How to go on after the system didn't confirm that it is the user.
    OtherWaysToSignIn,
    OtherWaysToCreate,
    /// How to go on after the system didn't read the passkeys it has.
    PasskeysNotRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinReason {
    SecurityKeyRequired,
    SecurityKeyWrong,
    /// A new PIN for the passkeys that the browser keeps.
    NewBrowserPin,
    BrowserPinRequired,
    BrowserPinWrong,
}

impl PinReason {
    /// The fewest characters that the PIN has.
    pub fn shortest_pin(self) -> usize {
        match self {
            PinReason::SecurityKeyRequired | PinReason::SecurityKeyWrong => 4,
            PinReason::NewBrowserPin
            | PinReason::BrowserPinRequired
            | PinReason::BrowserPinWrong => sys::ZB_SHORTEST_BROWSER_PIN,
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

/// The modules of a QR code, row by row, `true` for a dark one.
#[derive(Clone, Debug)]
pub struct QrCode {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrCode {
    /// The QR code that the modules make, if they make a square that one can be: from 21 to 177 modules on a side.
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

/// How the user answered a step of a WebAuthn ceremony.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasskeyAnswer {
    /// Cancelled, or closed the step.
    Nothing,
    Choice(u32),
    Pin(String),
}

/// A page's request to open a link with another application.
#[derive(Clone, Debug)]
pub struct ExternalUrlRequest {
    pub request: u64,
    pub url: String,
    /// The origin of the page that asks, unless it is opaque.
    pub initiator: Option<String>,
    /// The application that would open the link, if known.
    pub application: Option<String>,
}

/// What a tab shows that its page does. Each lingers a few seconds after the page stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabIndicators {
    pub playing_audio: bool,
    pub using_location: bool,
    pub using_microphone: bool,
    pub using_camera: bool,
}

/// What the page's focused field tells an input method.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputMethodState {
    /// Whether the field takes text.
    pub enabled: bool,
    /// The field holds sensitive data, such as a password.
    pub sensitive: bool,
    /// Where the caret is, in device pixels of the page: x, y, width and height.
    pub caret: Option<[i32; 4]>,
}

/// What a site asks to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Geolocation,
    Microphone,
    Notifications,
}

/// How the user answered a permission prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionOutcome {
    /// Allowed while the user visits the site, or for good for notifications.
    AllowAlways,
    AllowOnce,
    Block,
    /// Closed without an answer, which leaves the permission undecided.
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
    /// Who asks: the site's host, or "This page" or "This file".
    pub requester: String,
    /// The system keeps the feature from the browser, which the prompt only says.
    pub system_denied_notice: bool,
    /// The system asks the user too once they allow it.
    pub show_os_hint: bool,
    pub devices: Vec<PermissionDevice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionPromptKind {
    Install,
    Permissions,
}

/// What the user is asked before an extension is installed or gets more permissions, as plain text.
#[derive(Clone, Debug)]
pub struct ExtensionPrompt {
    pub kind: ExtensionPromptKind,
    pub request: u64,
    pub title: String,
    pub subtitle: Option<String>,
    pub intro: String,
    /// Headings, and the lines under them.
    pub lines: Vec<(bool, String)>,
    pub notice: Option<String>,
    pub accept_label: String,
}

/// A page from the history.
#[derive(Clone)]
pub struct HistoryPage {
    pub url: String,
    pub title: String,
    pub favicon_png: Option<Vec<u8>>,
}

impl std::fmt::Debug for HistoryPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HistoryPage({}, {:?})", self.url, self.title)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    Url,
    /// One of the browser's own pages, such as about:settings.
    BrowserPage,
    History,
    Bookmark,
    Search,
    /// There is no search engine, so a search offers to choose one.
    ChooseSearchEngine,
}

/// A suggestion for what the user is typing in the location bar.
#[derive(Clone, Debug)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    /// What to load when the user picks it.
    pub text: String,
    /// What the location bar shows for it.
    pub display_text: String,
    pub title: Option<String>,
    pub subtitle: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    /// Whether to leave a page that has something the user may lose.
    BeforeUnload,
}

#[derive(Clone, Debug)]
pub struct Dialog {
    pub kind: DialogKind,
    pub message: String,
    /// What a prompt's field starts with.
    pub default_text: String,
}

/// What an `<input>` asks to have picked: its type (`date`, `time`, `datetime-local`, `month` or `week`), and the
/// values as it holds them.
#[derive(Clone, Debug)]
pub struct DatePickerRequest {
    pub input_type: String,
    pub value: String,
    pub minimum: String,
    pub maximum: String,
}

/// Whether something follows the system's light or dark appearance, or always uses one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

/// When the bookmarks bar shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowBookmarksBar {
    #[default]
    Always,
    Never,
    /// While the pointer is near the top of the window.
    OnHover,
    OnNewTabPage,
}

/// What the Appearance section of about:settings holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppearanceSettings {
    pub interface_theme: ThemePreference,
    pub website_color_scheme: ThemePreference,
    /// Which of Ladybird's color themes tints the interface, by its name in the settings: "neutral", "harbor", ...
    pub color_theme: String,
    pub show_bookmarks_bar: ShowBookmarksBar,
    pub show_home_button: bool,
}

/// The toolbar button of an extension, as it shows for the active tab.
#[derive(Clone, Debug)]
pub struct ExtensionAction {
    pub id: String,
    pub name: String,
    pub title: String,
    pub badge_text: String,
    pub badge_background_color: Option<gpui::Hsla>,
    pub badge_text_color: Option<gpui::Hsla>,
    pub enabled: bool,
    /// Whether the user put the button in the toolbar, rather than in the menu of the extensions button.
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
    /// When the download started, in seconds since the Unix epoch.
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

/// How wide a tab of the tab strip gets at least.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HorizontalTabWidth {
    #[default]
    Small,
    Medium,
    Large,
}

/// What the Tabs section of about:settings holds: where the tabs are, and how the sidebar of vertical tabs behaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabSettings {
    pub horizontal_tab_width: HorizontalTabWidth,
    pub vertical_tabs: bool,
    pub vertical_tabs_expanded: bool,
    pub vertical_tabs_expand_on_hover: bool,
    pub vertical_tabs_on_right: bool,
    /// The open sidebar holds the toolbar's buttons and the location bar, and there is no toolbar row.
    pub everything_in_sidebar: bool,
    /// The width of the open sidebar, unless it has the default one.
    pub vertical_tabs_width: Option<u32>,
    /// Whether the shell opens the windows and tabs of the last session when it starts.
    pub restore_previous_session: bool,
}

impl TabSettings {
    fn from_sys(settings: &sys::ZbTabSettings) -> Self {
        let sys::ZbTabSettings {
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
                sys::ZB_HORIZONTAL_TAB_WIDTH_MEDIUM => HorizontalTabWidth::Medium,
                sys::ZB_HORIZONTAL_TAB_WIDTH_LARGE => HorizontalTabWidth::Large,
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

    fn to_sys(self) -> sys::ZbTabSettings {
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
        sys::ZbTabSettings {
            horizontal_tab_width: match horizontal_tab_width {
                HorizontalTabWidth::Small => sys::ZB_HORIZONTAL_TAB_WIDTH_SMALL,
                HorizontalTabWidth::Medium => sys::ZB_HORIZONTAL_TAB_WIDTH_MEDIUM,
                HorizontalTabWidth::Large => sys::ZB_HORIZONTAL_TAB_WIDTH_LARGE,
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

/// What the user asked for a context menu on.
#[derive(Clone, Debug, Default)]
pub struct ContextMenu {
    pub kind: ContextMenuKind,
    /// Where the menu was asked for, in device pixels of the page.
    pub position: (f32, f32),
    pub is_editable: bool,
    pub selected_text: Option<String>,
    /// The selected text, as a URL, when it is one.
    pub selected_url: Option<String>,
    /// What searching for the selected text is called, when there is a search engine.
    pub search_label: Option<String>,
    pub misspelled_word: Option<String>,
    pub spelling_guesses: Vec<String>,
    pub link: Option<Link>,
    /// The URL of the image or the media.
    pub source_url: Option<String>,
    pub image_can_be_copied: bool,
    pub media: Option<MediaState>,
    /// The developer tools can show the element, as they can while a client is connected.
    pub can_inspect_element: bool,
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
}

/// What the user picked from a context menu, which acts on the element the menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuAction {
    OpenLinkInNewTab,
    CopyLink,
    DownloadLink,
    SaveLinkAs,
    /// Of the image or the media.
    OpenSourceInNewTab,
    OpenSource,
    CopySourceUrl,
    SaveSourceAs,
    CopyImage,
    OpenSelectedUrlInNewTab,
    SearchSelection,
    /// With the guess at this index.
    ReplaceMisspelling(u32),
    IgnoreSpelling,
    LearnSpelling,
    Media(MediaToggle),
    /// Shows the element in the developer tools.
    InspectElement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// What a media element's context menu switches on or off.
pub enum MediaToggle {
    Play,
    Mute,
    Controls,
    Loop,
    PictureInPicture,
    Fullscreen,
}

/// The options a page asks to show under one of its elements.
#[derive(Clone, Debug)]
pub struct SelectDropdown {
    pub request: u64,
    /// The element's rectangle in device pixels of the page: x, y, width and height.
    pub rect: (f32, f32, f32, f32),
    pub items: Vec<SelectItem>,
}

impl SelectDropdown {
    /// Whether these are suggestions for a text field, which the user goes on typing in.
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
    /// The label of a group, whose options follow it.
    Group(String),
    Separator,
    Suggestion {
        id: u32,
        label: String,
        value: String,
    },
}

/// Tightly packed BGRA pixels with straight alpha, as GPUI paints them.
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

/// What the engine's callbacks reach, which lives as long as the engine runs.
struct Shared {
    events: UnboundedSender<EngineEvent>,
    frames: Mutex<HashMap<TabId, Frame>>,
}

impl Shared {
    fn send(&self, event: EngineEvent) {
        // The shell is gone once nothing receives, and the engine stops right after.
        self.events.unbounded_send(event).ok();
    }
}

/// What the shell has the engine do. Each of [`Engine`]'s commands is one of these, which the engine's thread carries
/// out, or which a test records.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    OpenWindow {
        window: WindowId,
        is_private: bool,
    },
    CloseWindow(WindowId),
    SetFocusedWindow(WindowId),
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
    CloseTab(TabId),
    SetTabActive {
        tab: TabId,
        active: bool,
    },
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
    },
    GoBack(TabId),
    GoForward(TabId),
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
        event: sys::ZbMouseEvent,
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
    SelectDropdownClosed {
        tab: TabId,
        request: u64,
        item: Option<u32>,
    },
    SavePathChosen {
        request: u64,
        path: Option<PathBuf>,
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

/// Where the commands go.
#[derive(Clone)]
enum Backend {
    /// The Ladybird engine, on its own thread.
    Ladybird(Arc<Shared>),
    /// A test, which reads what the shell asked for.
    #[cfg(test)]
    Recorder(Arc<Recorder>),
}

#[derive(Clone)]
pub struct Engine {
    backend: Backend,
}

/// The commands that a test's engine was given, oldest first, and the tab IDs it gives out.
#[cfg(test)]
#[derive(Default)]
pub struct Recorder {
    commands: Mutex<Vec<Command>>,
    next_tab: std::sync::atomic::AtomicU64,
}

#[cfg(test)]
impl Recorder {
    /// The commands given since the last time this was called.
    pub fn take(&self) -> Vec<Command> {
        std::mem::take(&mut self.commands.lock())
    }
}

/// A position or size of the page, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSize {
    pub width: u32,
    pub height: u32,
}

impl Engine {
    /// Starts the engine, which reports [`EngineEvent::Ready`] once it can take commands. `urls` are what the browser
    /// was asked to open, which a Zanybird that has the profile already opens instead of this one.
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

        let app_directory = CString::new(sys::LADYBIRD_APP_DIRECTORY)
            .context("the Ladybird directory has a NUL")?;
        let profile_directory =
            CString::new(profile_directory.into_os_string().into_encoded_bytes())
                .context("the profile directory has a NUL")?;
        let mut extra_arguments: Vec<CString> = std::env::var("ZANYBIRD_LADYBIRD_ARGS")
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|argument| CString::new(argument).ok())
            .collect();
        // NB: Ladybird only reads the URLs to hand them to the browser that has the profile, if one does.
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
                let config = sys::ZbConfig {
                    ladybird_app_directory: app_directory.as_ptr(),
                    profile_directory: profile_directory.as_ptr(),
                    extra_arguments: extra_argument_pointers.as_ptr(),
                    extra_argument_count: extra_argument_pointers.len(),
                };
                let callbacks = callbacks(context as *mut c_void);
                // SAFETY: The config's strings and the context outlive the call, which only returns once the engine
                // has stopped and will not call back again.
                let exit_code = unsafe { sys::zb_engine_run(&config, &callbacks) };
                // SAFETY: The context came from Arc::into_raw above, and the engine no longer uses it.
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

    /// An engine that records the commands it is given, for a test to read, and runs nothing.
    #[cfg(test)]
    pub fn recording() -> (Self, Arc<Recorder>) {
        let recorder = Arc::new(Recorder {
            commands: Mutex::default(),
            next_tab: 1.into(),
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
            Backend::Ladybird(_) => sys::zb_allocate_tab_id(),
            #[cfg(test)]
            Backend::Recorder(recorder) => recorder
                .next_tab
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    /// A window of the shell opened, which tabs can go in. The tabs of a private window are in the private session.
    pub fn open_window(&self, window: WindowId, is_private: bool) {
        self.send(Command::OpenWindow { window, is_private });
    }

    /// The window closed, after its tabs did.
    pub fn close_window(&self, window: WindowId) {
        self.send(Command::CloseWindow(window));
    }

    /// The user works in the window, where the tabs that come from elsewhere go.
    pub fn set_focused_window(&self, window: WindowId) {
        self.send(Command::SetFocusedWindow(window));
    }

    /// Moves the tab to another window, hidden until that window shows it.
    pub fn move_tab_to_window(&self, tab: TabId, window: WindowId) {
        self.send(Command::MoveTabToWindow { tab, window });
    }

    /// Opens a tab in the window that loads `text`, a URL or a search, or the new tab page when it is empty.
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

    pub fn close_tab(&self, tab: TabId) {
        self.send(Command::CloseTab(tab));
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
        });
    }

    pub fn go_back(&self, tab: TabId) {
        self.send(Command::GoBack(tab));
    }

    pub fn go_forward(&self, tab: TabId) {
        self.send(Command::GoForward(tab));
    }

    pub fn reload(&self, tab: TabId) {
        self.send(Command::Reload(tab));
    }

    /// Finds the text in the tab's page, which highlights the matches and shows the first; `FindResult` says which.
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

    /// Runs the script in the tab's page, as its console would, which `ScriptResult` answers with the same ID.
    pub fn evaluate(&self, tab: TabId, request_id: u64, script: &str) {
        self.send(Command::Evaluate {
            tab,
            request: request_id,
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

    /// Opens the source of the tab's page in a new tab.
    pub fn view_source(&self, tab: TabId) {
        self.send(Command::ViewSource(tab));
    }

    /// Starts the developer tools' server, unless it runs, and opens Firefox as its client.
    pub fn open_devtools(&self) {
        self.send(Command::OpenDevTools);
    }

    pub fn close_devtools(&self) {
        self.send(Command::CloseDevTools);
    }

    pub fn set_muted(&self, tab: TabId, muted: bool) {
        self.send(Command::SetMuted { tab, muted });
    }

    /// Starts or stops sending [`EngineEvent::SiteSettings`] for the tab, once now and again whenever they change.
    pub fn watch_site_settings(&self, tab: TabId, watch: bool) {
        self.send(Command::WatchSiteSettings { tab, watch });
    }

    /// Sets the autoplay policy of the site of the tab's page, or puts it back to the default.
    pub fn set_site_autoplay(&self, tab: TabId, policy: Option<AutoplayPolicy>) {
        self.send(Command::SetSiteAutoplay { tab, policy });
    }

    pub fn set_site_force_dark(&self, tab: TabId, enabled: bool) {
        self.send(Command::SetSiteForceDark { tab, enabled });
    }

    /// Turns content blocking on or off for the site of the tab's page, and reloads the page.
    pub fn set_site_content_blocking(&self, tab: TabId, enabled: bool) {
        self.send(Command::SetSiteContentBlocking { tab, enabled });
    }

    /// Decides a permission of the site of the tab's page, or has the site asked again.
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

    pub fn mouse_event(&self, tab: TabId, event: &sys::ZbMouseEvent) {
        self.send(Command::MouseEvent { tab, event: *event });
    }

    /// Sends a step of a touchpad pinch to the page, centered at a point in device pixels. The page's scale grows by
    /// `scale_delta`, which the first step of each pinch says by `continues_gesture` being false.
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

    /// Sends a key to the page: `key` as GPUI names it, and the text it types.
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

    /// Tells the page which of the options of its request the user picked, if any.
    pub fn select_dropdown_closed(&self, tab: TabId, request: u64, item: Option<u32>) {
        self.send(Command::SelectDropdownClosed { tab, request, item });
    }

    /// Answers [`EngineEvent::ChooseSavePath`], with `None` when the user chose not to save.
    pub fn save_path_chosen(&self, request: u64, path: Option<&std::path::Path>) {
        self.send(Command::SavePathChosen {
            request,
            path: path.map(std::path::Path::to_path_buf),
        });
    }

    /// Answers the tab's dialog: whether the user accepted it, and for a prompt, what they typed.
    pub fn dialog_closed(&self, tab: TabId, accepted: bool, text: Option<&str>) {
        self.send(Command::DialogClosed {
            tab,
            accepted,
            text: text.map(str::to_owned),
        });
    }

    /// An input method's text so far, which the page's focused field shows marked.
    pub fn set_marked_text(&self, tab: TabId, text: &str) {
        self.send(Command::SetMarkedText {
            tab,
            text: text.to_owned(),
        });
    }

    /// The text an input method settled on, which replaces what it marked.
    pub fn commit_text(&self, tab: TabId, text: &str) {
        self.send(Command::CommitText {
            tab,
            text: text.to_owned(),
        });
    }

    /// Ends the input method's composition, keeping what it marked.
    pub fn unmark_text(&self, tab: TabId) {
        self.send(Command::UnmarkText(tab));
    }

    /// The prompt shows, as each time its tab is shown again.
    pub fn permission_prompt_shown(&self, tab: TabId, request: u64) {
        self.send(Command::PermissionPromptShown { tab, request });
    }

    /// Answers the permission prompt, with the device the user chose, if it offered a choice. `open_system_settings`
    /// opens the system's privacy settings, for a notice that the system keeps the feature from the browser.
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

    /// The files the user picked, or none when they cancelled.
    pub fn file_picker_closed(&self, tab: TabId, paths: &[std::path::PathBuf]) {
        self.send(Command::FilePickerClosed {
            tab,
            paths: paths.to_vec(),
        });
    }

    /// The value the user picked, in the input's format, or none when they cancelled.
    pub fn date_picker_closed(&self, tab: TabId, value: Option<&str>) {
        self.send(Command::DatePickerClosed {
            tab,
            value: value.map(str::to_owned),
        });
    }

    /// The color the user is choosing, or none, and whether they are done.
    pub fn color_picker_update(&self, tab: TabId, color: Option<gpui::Rgba>, closed: bool) {
        self.send(Command::ColorPickerUpdate { tab, color, closed });
    }

    /// Asks for suggestions for what the user typed in the location bar, which come back as
    /// [`EngineEvent::Suggestions`] with the same ID.
    pub fn query_suggestions(&self, query: u64, text: &str) {
        self.send(Command::QuerySuggestions {
            query,
            text: text.to_owned(),
        });
    }

    pub fn cancel_suggestions(&self) {
        self.send(Command::CancelSuggestions);
    }

    /// Installs the extension packed in the file, once the user accepts the prompt this shows.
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

    /// Asks for the sites the user visits most, which come back as [`EngineEvent::TopSites`].
    pub fn query_top_sites(&self, limit: usize) {
        self.send(Command::QueryTopSites { limit });
    }

    /// Tells the engine whether the system's appearance is dark, which pages follow unless the settings say otherwise.
    pub fn set_system_appearance(&self, dark: bool) {
        self.send(Command::SetSystemAppearance { dark });
    }

    pub fn set_show_bookmarks_bar(&self, show: ShowBookmarksBar) {
        self.send(Command::SetShowBookmarksBar(show));
    }

    /// Clicks the toolbar button of the extension for the tab, which opens its popup or tells the extension.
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

    /// The shell shows the extension's popup, which takes input from then on.
    pub fn extension_popup_shown(&self, popup_tab: TabId) {
        self.send(Command::ExtensionPopupShown(popup_tab));
    }

    pub fn close_extension_popup(&self, owner_tab: TabId) {
        self.send(Command::CloseExtensionPopup(owner_tab));
    }

    /// Asks for a picture of what the tab's page last showed, which comes as `TabPreview`.
    pub fn request_preview(&self, tab: TabId) {
        self.send(Command::RequestPreview(tab));
    }

    /// Asks for a screenshot of what the tab's page shows, or of the whole page, which comes as `Screenshot` with the
    /// request's ID.
    pub fn take_screenshot(&self, tab: TabId, request: u64, full_page: bool) {
        self.send(Command::TakeScreenshot {
            tab,
            request,
            full_page,
        });
    }

    /// Shows the tab in the second pane of a split, beside the active tab, or ends the split.
    pub fn set_split_tab(&self, window: WindowId, tab: Option<TabId>) {
        self.send(Command::SetSplitTab { window, tab });
    }

    pub fn download_action(&self, id: u64, action: DownloadAction) {
        self.send(Command::DownloadAction { id, action });
    }

    /// Asks for every download the engine knows of, which come as `DownloadChanged`.
    pub fn send_downloads(&self) {
        self.send(Command::SendDownloads);
    }

    pub fn set_tab_settings(&self, settings: TabSettings) {
        self.send(Command::SetTabSettings(settings));
    }

    /// The tab's newest frame, if it sent one since the last time this was called.
    pub fn take_frame(&self, tab: TabId) -> Option<Frame> {
        match &self.backend {
            Backend::Ladybird(shared) => shared.frames.lock().remove(&tab),
            #[cfg(test)]
            Backend::Recorder(_) => None,
        }
    }
}

/// Has the engine carry out the command, on its own thread.
fn run(shared: &Shared, command: Command) {
    match command {
        Command::OpenWindow { window, is_private } => sys::zb_window_open(window, is_private),
        Command::CloseWindow(window) => sys::zb_window_close(window),
        Command::SetFocusedWindow(window) => sys::zb_window_set_focused(window),
        Command::MoveTabToWindow { tab, window } => sys::zb_tab_move_to_window(tab, window),
        Command::CreateTab {
            tab,
            window,
            text,
            size,
            scale_factor,
            active,
        } => {
            // SAFETY: The text is valid for the call, which copies it.
            unsafe {
                sys::zb_tab_create(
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
        Command::CloseTab(tab) => {
            shared.frames.lock().remove(&tab);
            sys::zb_tab_close(tab);
        }
        Command::SetTabActive { tab, active } => sys::zb_tab_set_active(tab, active),
        Command::SetTabFocused { tab, focused } => sys::zb_tab_set_focused(tab, focused),
        Command::ResizeTab {
            tab,
            size,
            scale_factor,
        } => sys::zb_tab_resize(tab, size.width, size.height, scale_factor as f64),
        Command::Load { tab, text } => {
            // SAFETY: The text is valid for the call, which copies it.
            unsafe { sys::zb_tab_load(tab, text.as_ptr().cast(), text.len()) };
        }
        Command::GoBack(tab) => sys::zb_tab_go_back(tab),
        Command::GoForward(tab) => sys::zb_tab_go_forward(tab),
        Command::Reload(tab) => sys::zb_tab_reload(tab),
        Command::Find {
            tab,
            text,
            case_sensitive,
        } => {
            // SAFETY: The text is valid for the call, which copies it.
            unsafe { sys::zb_tab_find(tab, text.as_ptr().cast(), text.len(), case_sensitive) };
        }
        Command::FindNext(tab) => sys::zb_tab_find_next(tab),
        Command::FindPrevious(tab) => sys::zb_tab_find_previous(tab),
        Command::FindEnd(tab) => sys::zb_tab_find_end(tab),
        Command::Evaluate {
            tab,
            request,
            script,
        } => {
            // SAFETY: The script is valid for the call, which copies it.
            unsafe { sys::zb_tab_evaluate(tab, request, script.as_ptr().cast(), script.len()) };
        }
        Command::Stop(tab) => sys::zb_tab_stop(tab),
        Command::AnswerExternalUrl {
            tab,
            request,
            accepted,
        } => sys::zb_tab_answer_external_url(tab, request, accepted),
        Command::AnswerPaste {
            tab,
            request,
            accepted,
        } => sys::zb_tab_answer_paste(tab, request, accepted),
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
            // SAFETY: The PIN is valid for the call, which copies it.
            unsafe {
                sys::zb_tab_answer_passkey_prompt(tab, request, answered, choice, pin, pin_length)
            };
        }
        Command::ViewSource(tab) => sys::zb_tab_view_source(tab),
        Command::OpenDevTools => sys::zb_engine_open_devtools(),
        Command::CloseDevTools => sys::zb_engine_close_devtools(),
        Command::SetMuted { tab, muted } => sys::zb_tab_set_muted(tab, muted),
        Command::WatchSiteSettings { tab, watch } => sys::zb_tab_watch_site_settings(tab, watch),
        Command::SetSiteAutoplay { tab, policy } => sys::zb_tab_set_site_autoplay(
            tab,
            policy.is_some(),
            policy.map_or(0, AutoplayPolicy::code),
        ),
        Command::SetSiteForceDark { tab, enabled } => sys::zb_tab_set_site_force_dark(tab, enabled),
        Command::SetSiteContentBlocking { tab, enabled } => {
            sys::zb_tab_set_site_content_blocking(tab, enabled)
        }
        Command::SetSitePermission {
            tab,
            permission,
            decision,
        } => sys::zb_tab_set_site_permission(
            tab,
            match permission {
                Permission::Camera => sys::ZB_PERMISSION_CAMERA,
                Permission::Geolocation => sys::ZB_PERMISSION_GEOLOCATION,
                Permission::Microphone => sys::ZB_PERMISSION_MICROPHONE,
                Permission::Notifications => sys::ZB_PERMISSION_NOTIFICATIONS,
            },
            match decision {
                Some(PermissionDecision::Allow) => sys::ZB_PERMISSION_DECISION_ALLOW,
                Some(PermissionDecision::AllowOnce) => sys::ZB_PERMISSION_DECISION_ALLOW_ONCE,
                Some(PermissionDecision::Block) => sys::ZB_PERMISSION_DECISION_BLOCK,
                None => sys::ZB_PERMISSION_DECISION_ASK,
            },
        ),
        Command::ResetSiteSettings(tab) => sys::zb_tab_reset_site_settings(tab),
        Command::Zoom { tab, zoom } => sys::zb_tab_zoom(
            tab,
            match zoom {
                Zoom::In => sys::ZB_ZOOM_IN,
                Zoom::Out => sys::ZB_ZOOM_OUT,
                Zoom::Reset => sys::ZB_ZOOM_RESET,
            },
        ),
        Command::Edit { tab, command } => sys::zb_tab_edit(
            tab,
            match command {
                EditCommand::Cut => sys::ZB_EDIT_CUT,
                EditCommand::Copy => sys::ZB_EDIT_COPY,
                EditCommand::Paste => sys::ZB_EDIT_PASTE,
                EditCommand::SelectAll => sys::ZB_EDIT_SELECT_ALL,
                EditCommand::Undo => sys::ZB_EDIT_UNDO,
                EditCommand::Redo => sys::ZB_EDIT_REDO,
            },
        ),
        Command::MouseEvent { tab, event } => {
            // SAFETY: The event is valid for the call, which copies it.
            unsafe { sys::zb_tab_mouse_event(tab, &event) };
        }
        Command::PinchEvent {
            tab,
            position: (x, y),
            scale_delta,
            modifiers,
            continues_gesture,
        } => sys::zb_tab_pinch_event(tab, x, y, scale_delta, modifiers, continues_gesture),
        Command::KeyEvent {
            tab,
            kind,
            key,
            text,
            modifiers,
            repeat,
        } => {
            let text = text.unwrap_or_default();
            let event = sys::ZbKeyEvent {
                r#type: match kind {
                    KeyEventKind::Down => sys::ZB_KEY_DOWN,
                    KeyEventKind::Up => sys::ZB_KEY_UP,
                },
                modifiers,
                repeat,
                key: key.as_ptr().cast(),
                key_length: key.len(),
                text: text.as_ptr().cast(),
                text_length: text.len(),
            };
            // SAFETY: The event and its strings are valid for the call, which copies them.
            unsafe { sys::zb_tab_key_event(tab, &event) };
        }
        Command::ContextMenuAction { tab, action } => {
            let (action, argument) = match action {
                ContextMenuAction::OpenLinkInNewTab => {
                    (sys::ZB_CONTEXT_MENU_OPEN_LINK_IN_NEW_TAB, 0)
                }
                ContextMenuAction::CopyLink => (sys::ZB_CONTEXT_MENU_COPY_LINK, 0),
                ContextMenuAction::DownloadLink => (sys::ZB_CONTEXT_MENU_DOWNLOAD_LINK, 0),
                ContextMenuAction::SaveLinkAs => (sys::ZB_CONTEXT_MENU_SAVE_LINK_AS, 0),
                ContextMenuAction::OpenSourceInNewTab => {
                    (sys::ZB_CONTEXT_MENU_OPEN_SOURCE_IN_NEW_TAB, 0)
                }
                ContextMenuAction::OpenSource => (sys::ZB_CONTEXT_MENU_OPEN_SOURCE, 0),
                ContextMenuAction::CopySourceUrl => (sys::ZB_CONTEXT_MENU_COPY_SOURCE_URL, 0),
                ContextMenuAction::SaveSourceAs => (sys::ZB_CONTEXT_MENU_SAVE_SOURCE_AS, 0),
                ContextMenuAction::CopyImage => (sys::ZB_CONTEXT_MENU_COPY_IMAGE, 0),
                ContextMenuAction::OpenSelectedUrlInNewTab => {
                    (sys::ZB_CONTEXT_MENU_OPEN_SELECTED_URL_IN_NEW_TAB, 0)
                }
                ContextMenuAction::SearchSelection => (sys::ZB_CONTEXT_MENU_SEARCH_SELECTION, 0),
                ContextMenuAction::ReplaceMisspelling(index) => {
                    (sys::ZB_CONTEXT_MENU_REPLACE_MISSPELLING, index)
                }
                ContextMenuAction::IgnoreSpelling => (sys::ZB_CONTEXT_MENU_IGNORE_SPELLING, 0),
                ContextMenuAction::LearnSpelling => (sys::ZB_CONTEXT_MENU_LEARN_SPELLING, 0),
                ContextMenuAction::Media(action) => (
                    match action {
                        MediaToggle::Play => sys::ZB_CONTEXT_MENU_MEDIA_TOGGLE_PLAY,
                        MediaToggle::Mute => sys::ZB_CONTEXT_MENU_MEDIA_TOGGLE_MUTE,
                        MediaToggle::Controls => sys::ZB_CONTEXT_MENU_MEDIA_TOGGLE_CONTROLS,
                        MediaToggle::Loop => sys::ZB_CONTEXT_MENU_MEDIA_TOGGLE_LOOP,
                        MediaToggle::PictureInPicture => {
                            sys::ZB_CONTEXT_MENU_MEDIA_TOGGLE_PICTURE_IN_PICTURE
                        }
                        MediaToggle::Fullscreen => sys::ZB_CONTEXT_MENU_MEDIA_TOGGLE_FULLSCREEN,
                    },
                    0,
                ),
                ContextMenuAction::InspectElement => (sys::ZB_CONTEXT_MENU_INSPECT_ELEMENT, 0),
            };
            sys::zb_tab_context_menu_action(tab, action, argument);
        }
        Command::SelectDropdownClosed { tab, request, item } => sys::zb_tab_select_dropdown_closed(
            tab,
            request,
            item.is_some(),
            item.unwrap_or_default(),
        ),
        Command::SavePathChosen { request, path } => {
            let path = path
                .as_ref()
                .map(|path| path.as_os_str().as_encoded_bytes());
            let (characters, length) = path.map_or((std::ptr::null(), 0), |path| {
                (path.as_ptr().cast::<c_char>(), path.len())
            });
            // SAFETY: The path is valid for the call, which copies it.
            unsafe { sys::zb_engine_save_path_chosen(request, characters, length) };
        }
        Command::DialogClosed {
            tab,
            accepted,
            text,
        } => {
            let (characters, length) = text.as_deref().map_or((std::ptr::null(), 0), |text| {
                (text.as_ptr().cast(), text.len())
            });
            // SAFETY: The text is valid for the call, which copies it.
            unsafe { sys::zb_tab_dialog_closed(tab, accepted, characters, length) };
        }
        Command::SetMarkedText { tab, text } => {
            // SAFETY: The text is valid for the call, which copies it.
            unsafe { sys::zb_tab_set_marked_text(tab, text.as_ptr().cast(), text.len()) };
        }
        Command::CommitText { tab, text } => {
            // SAFETY: The text is valid for the call, which copies it.
            unsafe { sys::zb_tab_commit_text(tab, text.as_ptr().cast(), text.len()) };
        }
        Command::UnmarkText(tab) => sys::zb_tab_unmark_text(tab),
        Command::PermissionPromptShown { tab, request } => {
            sys::zb_tab_permission_prompt_shown(tab, request)
        }
        Command::AnswerPermissionPrompt {
            tab,
            request,
            outcome,
            device,
            open_system_settings,
        } => {
            let outcome = match outcome {
                PermissionOutcome::AllowAlways => sys::ZB_PERMISSION_ALLOW_ALWAYS,
                PermissionOutcome::AllowOnce => sys::ZB_PERMISSION_ALLOW_ONCE,
                PermissionOutcome::Block => sys::ZB_PERMISSION_BLOCK,
                PermissionOutcome::Dismissed => sys::ZB_PERMISSION_DISMISSED,
            };
            let device = device.unwrap_or_default();
            // SAFETY: The device's ID is valid for the call, which copies it.
            unsafe {
                sys::zb_tab_answer_permission_prompt(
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
            let strings: Vec<sys::ZbString> = paths
                .iter()
                .map(|path| sys::ZbString {
                    characters: path.as_ptr().cast(),
                    length: path.len(),
                })
                .collect();
            // SAFETY: The paths are valid for the call, which copies them.
            unsafe { sys::zb_tab_file_picker_closed(tab, strings.as_ptr(), strings.len()) };
        }
        Command::DatePickerClosed { tab, value } => {
            let (characters, length) = value.as_deref().map_or((std::ptr::null(), 0), |value| {
                (value.as_ptr().cast(), value.len())
            });
            // SAFETY: The value is valid for the call, which copies it.
            unsafe { sys::zb_tab_date_picker_closed(tab, value.is_some(), characters, length) };
        }
        Command::ColorPickerUpdate { tab, color, closed } => {
            let packed = color.map_or(0, |color| {
                let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
                (channel(color.r) << 24)
                    | (channel(color.g) << 16)
                    | (channel(color.b) << 8)
                    | channel(color.a)
            });
            sys::zb_tab_color_picker_update(tab, color.is_some(), packed, closed);
        }
        Command::QuerySuggestions { query, text } => {
            // SAFETY: The text is valid for the call, which copies it.
            unsafe { sys::zb_engine_query_suggestions(query, text.as_ptr().cast(), text.len()) };
        }
        Command::CancelSuggestions => sys::zb_engine_cancel_suggestions(),
        Command::InstallExtension(path) => {
            let path = path.as_os_str().as_encoded_bytes();
            // SAFETY: The path is valid for the call, which copies it.
            unsafe { sys::zb_engine_install_extension(path.as_ptr().cast(), path.len()) };
        }
        Command::AnswerExtensionPrompt {
            kind,
            request,
            accepted,
        } => {
            let kind = match kind {
                ExtensionPromptKind::Install => sys::ZB_EXTENSION_PROMPT_INSTALL,
                ExtensionPromptKind::Permissions => sys::ZB_EXTENSION_PROMPT_PERMISSIONS,
            };
            sys::zb_engine_answer_extension_prompt(kind, request, accepted);
        }
        Command::QueryTopSites { limit } => sys::zb_engine_query_top_sites(0, limit),
        Command::SetSystemAppearance { dark } => sys::zb_engine_set_system_appearance(dark),
        Command::SetShowBookmarksBar(show) => sys::zb_engine_set_show_bookmarks_bar(match show {
            ShowBookmarksBar::Always => sys::ZB_SHOW_BOOKMARKS_BAR_ALWAYS,
            ShowBookmarksBar::Never => sys::ZB_SHOW_BOOKMARKS_BAR_NEVER,
            ShowBookmarksBar::OnHover => sys::ZB_SHOW_BOOKMARKS_BAR_ON_HOVER,
            ShowBookmarksBar::OnNewTabPage => sys::ZB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE,
        }),
        Command::ClickExtensionAction { tab, extension_id } => {
            // SAFETY: The ID is valid for the call, which copies it.
            unsafe {
                sys::zb_tab_click_extension_action(
                    tab,
                    extension_id.as_ptr().cast(),
                    extension_id.len(),
                )
            };
        }
        Command::OpenExtensionOptions { tab, extension_id } => {
            // SAFETY: The ID is valid for the call, which copies it.
            unsafe {
                sys::zb_tab_open_extension_options(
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
            // SAFETY: The ID is valid for the call, which copies it.
            unsafe {
                sys::zb_engine_set_extension_pinned(
                    extension_id.as_ptr().cast(),
                    extension_id.len(),
                    pinned,
                )
            };
        }
        Command::ExtensionPopupShown(popup_tab) => sys::zb_engine_extension_popup_shown(popup_tab),
        Command::CloseExtensionPopup(owner_tab) => sys::zb_engine_close_extension_popup(owner_tab),
        Command::RequestPreview(tab) => sys::zb_tab_request_preview(tab),
        Command::TakeScreenshot {
            tab,
            request,
            full_page,
        } => sys::zb_tab_take_screenshot(tab, request, full_page),
        Command::SetSplitTab { window, tab } => {
            sys::zb_engine_set_split_tab(window, tab.unwrap_or(0))
        }
        Command::DownloadAction { id, action } => sys::zb_engine_download_action(
            id,
            match action {
                DownloadAction::Pause => sys::ZB_DOWNLOAD_PAUSE,
                DownloadAction::Resume => sys::ZB_DOWNLOAD_RESUME,
                DownloadAction::Cancel => sys::ZB_DOWNLOAD_CANCEL,
                DownloadAction::Retry => sys::ZB_DOWNLOAD_RETRY,
                DownloadAction::Remove => sys::ZB_DOWNLOAD_REMOVE,
            },
        ),
        Command::SendDownloads => sys::zb_engine_send_downloads(),
        Command::SetTabSettings(settings) => {
            let settings = settings.to_sys();
            // SAFETY: The settings live through the call, which copies them.
            unsafe { sys::zb_engine_set_tab_settings(&settings) };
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

/// Stops the engine, if it runs, which ends its helper processes.
pub fn quit() {
    sys::zb_engine_quit();
}

/// The user's accent color, from the system's settings.
pub fn system_accent_color() -> gpui::Hsla {
    gpui::rgba(sys::zb_system_accent_color()).into()
}

pub fn profile_directory() -> Result<PathBuf> {
    if let Some(directory) = std::env::var_os("ZANYBIRD_PROFILE_DIR") {
        return Ok(PathBuf::from(directory));
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/Application Support/Zanybird/Profile"))
}

/// Puts the other editions of Firefox on the `PATH`, after what it holds, where there is no `/Applications/Firefox.app`.
/// Ladybird's developer tools open Firefox as their client, and look for it only there and on the `PATH`.
///
/// # Safety
///
/// Changes the environment, so no other thread may run yet.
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

/// The browser's former names, newest first, as its profile's directory and the prefix of its files had them.
const FORMER_NAMES: [(&str, &str); 2] = [("Zadybird", "zadybird-"), ("Zedbird", "zedbird-")];

/// Moves the profile of the browser from when it had one of its former names to where it is now, and gives its files
/// their new names, unless it moved already. Runs before anything reads the profile.
pub fn migrate_profile_from_former_names() {
    const NEW_PREFIX: &str = "zanybird-";

    if std::env::var_os("ZANYBIRD_PROFILE_DIR").is_none()
        && let Some(home) = std::env::var_os("HOME")
    {
        let support = PathBuf::from(home).join("Library/Application Support");
        let new = support.join("Zanybird");
        // NB: Only the newest profile moves, as the others were moved on from before.
        if let Some(old) = FORMER_NAMES
            .iter()
            .map(|(name, _)| support.join(name))
            .find(|old| old.is_dir())
            && !new.exists()
        {
            match std::fs::rename(&old, &new) {
                Ok(()) => log::info!(
                    "Moved the profile from {} to {}",
                    old.display(),
                    new.display()
                ),
                Err(error) => {
                    log::error!("Unable to move the profile from {}: {error}", old.display())
                }
            }
        }
    }

    let Ok(directory) = profile_directory() else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(rest) = name.to_str().and_then(|name| {
            FORMER_NAMES
                .iter()
                .find_map(|(_, prefix)| name.strip_prefix(prefix))
        }) else {
            continue;
        };
        let target = directory.join(format!("{NEW_PREFIX}{rest}"));
        if target.exists() {
            continue;
        }
        if let Err(error) = std::fs::rename(entry.path(), &target) {
            log::error!("Unable to rename {}: {error}", entry.path().display());
        }
    }
}

fn callbacks(context: *mut c_void) -> sys::ZbCallbacks {
    sys::ZbCallbacks {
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
        tab_preview: on_tab_preview,
        extension_actions_changed: on_extension_actions_changed,
        extension_popup: on_extension_popup,
    }
}

unsafe extern "C" fn on_extension_actions_changed(
    context: *mut c_void,
    actions: *const sys::ZbExtensionAction,
    action_count: usize,
    has_extensions: bool,
) {
    // SAFETY: The engine calls back with its context and `action_count` actions whose strings and icons are valid for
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
            let text = |string| unsafe { zb_string(string) }.unwrap_or_default();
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
        actions,
        has_extensions,
    });
}

unsafe extern "C" fn on_extension_popup(
    context: *mut c_void,
    event: u32,
    popup_tab: TabId,
    owner_tab: TabId,
    _extension_id: sys::ZbString,
    width: u32,
    height: u32,
) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    shared.send(EngineEvent::ExtensionPopup {
        event: match event {
            sys::ZB_EXTENSION_POPUP_OPEN => ExtensionPopupEvent::Open,
            sys::ZB_EXTENSION_POPUP_RESIZE => ExtensionPopupEvent::Resize,
            _ => ExtensionPopupEvent::Close,
        },
        popup_tab,
        owner_tab,
        width,
        height,
    });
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
        // SAFETY: The engine passes `height` rows of pixels `stride` bytes apart, valid for the call.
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
        // SAFETY: The engine passes `height` rows of pixels `stride` bytes apart, valid for the call. A page's frames
        // are opaque, whatever their format says, as the page paints its canvas color under them.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, true) },
    });
    shared.send(EngineEvent::Screenshot {
        tab,
        request,
        image,
    });
}

unsafe extern "C" fn on_download_changed(context: *mut c_void, download: *const sys::ZbDownload) {
    // SAFETY: The engine calls back with its context and a download whose strings are valid for the call.
    let (shared, download) = unsafe { (shared(context), &*download) };
    // SAFETY: As above.
    let text = |string| unsafe { zb_string(string) };
    let download = Download {
        id: download.id,
        url: text(download.url).unwrap_or_default(),
        path: text(download.path).unwrap_or_default().into(),
        status: match download.status {
            sys::ZB_DOWNLOAD_PAUSED => DownloadStatus::Paused,
            sys::ZB_DOWNLOAD_COMPLETED => DownloadStatus::Completed,
            sys::ZB_DOWNLOAD_CANCELED => DownloadStatus::Canceled,
            sys::ZB_DOWNLOAD_FAILED => DownloadStatus::Failed,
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
    prompt: *const sys::ZbPermissionPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt whose strings and devices are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let devices = if prompt.devices.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `device_count` devices.
        unsafe { slice::from_raw_parts(prompt.devices, prompt.device_count) }
    };
    let permission = match prompt.permission {
        sys::ZB_PERMISSION_CAMERA => Permission::Camera,
        sys::ZB_PERMISSION_MICROPHONE => Permission::Microphone,
        sys::ZB_PERMISSION_NOTIFICATIONS => Permission::Notifications,
        _ => Permission::Geolocation,
    };
    shared.send(EngineEvent::PermissionPrompt(
        tab,
        PermissionPrompt {
            request: prompt.request_id,
            permission,
            // SAFETY: The strings are valid for the call.
            requester: unsafe { zb_string(prompt.requester) }.unwrap_or_default(),
            system_denied_notice: prompt.system_denied_notice,
            show_os_hint: prompt.show_os_hint,
            devices: devices
                .iter()
                .map(|device| PermissionDevice {
                    // SAFETY: The strings are valid for the call.
                    id: unsafe { zb_string(device.id) }.unwrap_or_default(),
                    // SAFETY: The strings are valid for the call.
                    label: unsafe { zb_string(device.label) }.unwrap_or_default(),
                    is_default: device.is_default,
                })
                .collect(),
        },
    ));
}

unsafe extern "C" fn on_input_method_state(
    context: *mut c_void,
    tab: TabId,
    state: *const sys::ZbInputMethodState,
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
    // SAFETY: The engine calls back with its context and a string that is valid for the call, if any.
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
    settings: *const sys::ZbTabSettings,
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
    prompt: *const sys::ZbExtensionPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt whose strings and lines are valid for the call.
    let (shared, prompt) = unsafe { (shared(context), &*prompt) };
    let lines = if prompt.lines.is_null() {
        &[][..]
    } else {
        // SAFETY: The prompt has `line_count` lines.
        unsafe { slice::from_raw_parts(prompt.lines, prompt.line_count) }
    };
    // SAFETY: Every string of the prompt is valid for the call.
    let string = |string| unsafe { zb_string(string) }.filter(|string| !string.is_empty());
    shared.send(EngineEvent::ExtensionPrompt(ExtensionPrompt {
        kind: if prompt.kind == sys::ZB_EXTENSION_PROMPT_PERMISSIONS {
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

unsafe extern "C" fn on_notice(context: *mut c_void, title: sys::ZbString, text: sys::ZbString) {
    // SAFETY: The engine calls back with its context and strings valid for the call.
    let (shared, title, text) = unsafe { (shared(context), zb_string(title), zb_string(text)) };
    shared.send(EngineEvent::Notice {
        title: title.unwrap_or_default(),
        text: text.unwrap_or_default(),
    });
}

unsafe extern "C" fn on_top_sites(
    context: *mut c_void,
    _request_id: u64,
    pages: *const sys::ZbPage,
    page_count: usize,
) {
    // SAFETY: The engine calls back with its context and `page_count` pages valid for the call.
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
            // SAFETY: The page's strings and favicon are valid for the call.
            url: unsafe { zb_string(page.url) }.unwrap_or_default(),
            title: unsafe { zb_string(page.title) }.unwrap_or_default(),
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
    suggestions: *const sys::ZbSuggestion,
    suggestion_count: usize,
    _is_final: bool,
) {
    // SAFETY: The engine calls back with its context and `suggestion_count` suggestions valid for the call.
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
            // SAFETY: The suggestion's strings are valid for the call.
            let string = |string| unsafe { zb_string(string) }.filter(|string| !string.is_empty());
            Suggestion {
                kind: match suggestion.kind {
                    sys::ZB_SUGGESTION_BROWSER_PAGE => SuggestionKind::BrowserPage,
                    sys::ZB_SUGGESTION_HISTORY => SuggestionKind::History,
                    sys::ZB_SUGGESTION_BOOKMARK => SuggestionKind::Bookmark,
                    sys::ZB_SUGGESTION_SEARCH => SuggestionKind::Search,
                    sys::ZB_SUGGESTION_CHOOSE_SEARCH_ENGINE => SuggestionKind::ChooseSearchEngine,
                    _ => SuggestionKind::Url,
                },
                text: string(suggestion.text).unwrap_or_default(),
                display_text: string(suggestion.display_text).unwrap_or_default(),
                title: string(suggestion.title),
                subtitle: string(suggestion.subtitle),
            }
        })
        .collect();
    shared.send(EngineEvent::Suggestions { query, suggestions });
}

unsafe extern "C" fn on_dialog(
    context: *mut c_void,
    tab: TabId,
    kind: u32,
    message: sys::ZbString,
    default_text: sys::ZbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, message, default_text) =
        unsafe { (shared(context), zb_string(message), zb_string(default_text)) };
    let kind = match kind {
        sys::ZB_DIALOG_CONFIRM => DialogKind::Confirm,
        sys::ZB_DIALOG_PROMPT => DialogKind::Prompt,
        sys::ZB_DIALOG_BEFORE_UNLOAD => DialogKind::BeforeUnload,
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
    accept: *const sys::ZbString,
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
        .filter_map(|string| unsafe { zb_string(*string) })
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
    input_type: sys::ZbString,
    value: sys::ZbString,
    minimum: sys::ZbString,
    maximum: sys::ZbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let (shared, request) = unsafe {
        (
            shared(context),
            DatePickerRequest {
                input_type: zb_string(input_type).unwrap_or_default(),
                value: zb_string(value).unwrap_or_default(),
                minimum: zb_string(minimum).unwrap_or_default(),
                maximum: zb_string(maximum).unwrap_or_default(),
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
    // SAFETY: The caller passes the context the engine was started with, which outlives the engine.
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

/// Copies `height` rows of `width` BGRA pixels, `stride` bytes apart, into a tightly packed buffer.
///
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
            // SAFETY: Each row starts `stride` bytes after the last and holds `row_length` bytes.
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
    // SAFETY: The engine calls back with its context and a text that is valid for the call, or null.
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
            playing_audio: indicators & sys::ZB_TAB_INDICATOR_PLAYING_AUDIO != 0,
            using_location: indicators & sys::ZB_TAB_INDICATOR_USING_LOCATION != 0,
            using_microphone: indicators & sys::ZB_TAB_INDICATOR_USING_MICROPHONE != 0,
            using_camera: indicators & sys::ZB_TAB_INDICATOR_USING_CAMERA != 0,
        },
        muted,
    });
}

unsafe extern "C" fn on_external_url_confirmation(
    context: *mut c_void,
    tab: TabId,
    request: u64,
    url: sys::ZbString,
    initiator: sys::ZbString,
    application: sys::ZbString,
) {
    // SAFETY: The engine calls back with its context and strings that are valid for the call.
    let shared = unsafe { shared(context) };
    // SAFETY: As above.
    let text = |string| unsafe { zb_string(string) }.filter(|text| !text.is_empty());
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
    prompt: *const sys::ZbPasskeyPrompt,
) {
    // SAFETY: The engine calls back with its context and a prompt whose strings and QR code are valid for the call.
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
        sys::ZB_PASSKEY_STEP_CHOICE => PasskeyStep::Choice {
            kind: match prompt.kind {
                sys::ZB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY => {
                    PasskeyChoiceKind::AccountOrSecurityKey
                }
                sys::ZB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL => {
                    PasskeyChoiceKind::AccountForFormControl
                }
                sys::ZB_PASSKEY_CHOICE_AUTHENTICATOR => PasskeyChoiceKind::Authenticator,
                sys::ZB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN => {
                    PasskeyChoiceKind::OtherWaysToSignIn
                }
                sys::ZB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE => PasskeyChoiceKind::OtherWaysToCreate,
                sys::ZB_PASSKEY_CHOICE_PASSKEYS_NOT_READ => PasskeyChoiceKind::PasskeysNotRead,
                _ => PasskeyChoiceKind::Account,
            },
            options: options
                .iter()
                // SAFETY: The strings are valid for the call.
                .map(|option| unsafe { zb_string(*option) }.unwrap_or_default())
                .collect(),
        },
        sys::ZB_PASSKEY_STEP_SECURITY_KEY => PasskeyStep::SecurityKey {
            creating: prompt.kind == sys::ZB_SECURITY_KEY_CREATE_PASSKEY,
            qr_code: QrCode::from_modules(qr_code),
        },
        sys::ZB_PASSKEY_STEP_PIN => PasskeyStep::Pin(match prompt.kind {
            sys::ZB_PIN_SECURITY_KEY_WRONG => PinReason::SecurityKeyWrong,
            sys::ZB_PIN_NEW_BROWSER_PIN => PinReason::NewBrowserPin,
            sys::ZB_PIN_BROWSER_PIN_REQUIRED => PinReason::BrowserPinRequired,
            sys::ZB_PIN_BROWSER_PIN_WRONG => PinReason::BrowserPinWrong,
            _ => PinReason::SecurityKeyRequired,
        }),
        _ => PasskeyStep::Message(match prompt.kind {
            sys::ZB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY => {
                PasskeyMessage::SecurityKeyAlreadyHasPasskey
            }
            sys::ZB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED => {
                PasskeyMessage::SecurityKeyPinBlocked
            }
            sys::ZB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED => {
                PasskeyMessage::SecurityKeyNotSupported
            }
            sys::ZB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY => PasskeyMessage::PhoneHasNoPasskey,
            sys::ZB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY => {
                PasskeyMessage::PhoneAlreadyHasPasskey
            }
            sys::ZB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED => PasskeyMessage::PhoneNotSupported,
            _ => PasskeyMessage::SecurityKeyHasNoPasskey,
        }),
    };
    shared.send(EngineEvent::PasskeyPrompt(
        tab,
        PasskeyPrompt {
            request: prompt.request_id,
            // SAFETY: The strings are valid for the call.
            site: unsafe { zb_string(prompt.site) }.unwrap_or_default(),
            step,
        },
    ));
}

unsafe extern "C" fn on_passkey_phone_state(context: *mut c_void, tab: TabId, state: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let state = match state {
        sys::ZB_PHONE_BLUETOOTH_IS_OFF => PhoneState::BluetoothIsOff,
        sys::ZB_PHONE_BLUETOOTH_IS_NOT_ALLOWED => PhoneState::BluetoothIsNotAllowed,
        sys::ZB_PHONE_NO_BLUETOOTH => PhoneState::NoBluetooth,
        sys::ZB_PHONE_CONNECTING => PhoneState::Connecting,
        sys::ZB_PHONE_WAITING_FOR_USER => PhoneState::WaitingForUser,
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
    settings: *const sys::ZbSiteSettings,
) {
    // SAFETY: The engine calls back with its context and settings whose strings and arrays are valid for the call.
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
        host: unsafe { zb_string(settings.host) }.unwrap_or_default(),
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
                host: unsafe { zb_string(resource.host) }.unwrap_or_default(),
                kind: unsafe { zb_string(resource.kind) }.unwrap_or_default(),
            })
            .collect(),
        permissions: permissions
            .iter()
            .map(|permission| SitePermission {
                permission: match permission.permission {
                    sys::ZB_PERMISSION_CAMERA => Permission::Camera,
                    sys::ZB_PERMISSION_MICROPHONE => Permission::Microphone,
                    sys::ZB_PERMISSION_NOTIFICATIONS => Permission::Notifications,
                    _ => Permission::Geolocation,
                },
                decision: match permission.decision {
                    sys::ZB_PERMISSION_DECISION_ALLOW => Some(PermissionDecision::Allow),
                    sys::ZB_PERMISSION_DECISION_ALLOW_ONCE => Some(PermissionDecision::AllowOnce),
                    sys::ZB_PERMISSION_DECISION_BLOCK => Some(PermissionDecision::Block),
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
    // SAFETY: The engine calls back with its context, and a frame of `height` rows `stride` bytes apart.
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
    // Only an empty slot needs a wakeup. A full one was already announced, and the shell has yet to take it.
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
        // SAFETY: The engine passes an image of `height` rows `stride` bytes apart.
        bgra: unsafe { copy_pixels(width, height, stride, bgra, false) },
    });
    shared.send(EngineEvent::FaviconChanged(tab, favicon));
}

unsafe extern "C" fn on_cursor_changed(context: *mut c_void, tab: TabId, cursor: u32) {
    // SAFETY: The engine calls back with its context.
    let shared = unsafe { shared(context) };
    let cursor = match cursor {
        sys::ZB_CURSOR_HAND => CursorStyle::PointingHand,
        sys::ZB_CURSOR_IBEAM => CursorStyle::IBeam,
        sys::ZB_CURSOR_CROSSHAIR => CursorStyle::Crosshair,
        sys::ZB_CURSOR_RESIZE_HORIZONTAL => CursorStyle::ResizeLeftRight,
        sys::ZB_CURSOR_RESIZE_VERTICAL => CursorStyle::ResizeUpDown,
        sys::ZB_CURSOR_RESIZE_DIAGONAL_TLBR => CursorStyle::ResizeUpLeftDownRight,
        sys::ZB_CURSOR_RESIZE_DIAGONAL_BLTR => CursorStyle::ResizeUpRightDownLeft,
        sys::ZB_CURSOR_RESIZE_COLUMN => CursorStyle::ResizeColumn,
        sys::ZB_CURSOR_RESIZE_ROW => CursorStyle::ResizeRow,
        sys::ZB_CURSOR_OPEN_HAND => CursorStyle::OpenHand,
        sys::ZB_CURSOR_CLOSED_HAND => CursorStyle::ClosedHand,
        sys::ZB_CURSOR_NOT_ALLOWED => CursorStyle::OperationNotAllowed,
        // FIXME: Hide the cursor over the page.
        _ => CursorStyle::Arrow,
    };
    shared.send(EngineEvent::CursorChanged(tab, cursor));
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
        sys::ZB_PANE_SPLIT => EngineEvent::SplitLayerChanged(window, context_id),
        sys::ZB_PANE_EXTENSION_POPUP => EngineEvent::ExtensionPopupLayerChanged(window, context_id),
        _ => EngineEvent::RemoteLayerChanged(window, context_id),
    });
}

/// # Safety
///
/// The string's characters must be `length` valid bytes, or null.
unsafe fn zb_string(string: sys::ZbString) -> Option<String> {
    // SAFETY: The caller passes a valid string.
    unsafe { self::string(string.characters, string.length) }
}

unsafe extern "C" fn on_context_menu(
    context: *mut c_void,
    tab: TabId,
    menu: *const sys::ZbContextMenu,
) {
    // SAFETY: The engine calls back with its context and a menu whose strings are valid for the call.
    let (shared, menu) = unsafe { (shared(context), &*menu) };
    let spelling_guesses = if menu.spelling_guesses.is_null() {
        &[][..]
    } else {
        // SAFETY: The engine passes `spelling_guess_count` guesses.
        unsafe { slice::from_raw_parts(menu.spelling_guesses, menu.spelling_guess_count) }
    };
    // SAFETY: Every string of the menu is valid for the call.
    let menu = unsafe {
        ContextMenu {
            kind: match menu.kind {
                sys::ZB_CONTEXT_MENU_LINK => ContextMenuKind::Link,
                sys::ZB_CONTEXT_MENU_IMAGE => ContextMenuKind::Image,
                sys::ZB_CONTEXT_MENU_MEDIA => ContextMenuKind::Media,
                _ => ContextMenuKind::Page,
            },
            position: (menu.x, menu.y),
            is_editable: menu.is_editable,
            selected_text: zb_string(menu.selected_text),
            selected_url: zb_string(menu.selected_url),
            search_label: zb_string(menu.search_label),
            misspelled_word: zb_string(menu.misspelled_word),
            spelling_guesses: spelling_guesses
                .iter()
                .filter_map(|guess| zb_string(*guess))
                .collect(),
            link: zb_string(menu.link_url).map(|_| Link {
                noun: zb_string(menu.link_noun).unwrap_or_else(|| "Link".into()),
            }),
            source_url: zb_string(menu.source_url),
            image_can_be_copied: menu.image_can_be_copied,
            media: (menu.kind == sys::ZB_CONTEXT_MENU_MEDIA).then_some(MediaState {
                is_video: menu.media_is_video,
                is_playing: menu.media_is_playing,
                is_muted: menu.media_is_muted,
                has_controls: menu.media_has_controls,
                is_looping: menu.media_is_looping,
                is_fullscreen: menu.media_is_fullscreen,
                can_enter_picture_in_picture: menu.media_can_enter_picture_in_picture,
                is_picture_in_picture: menu.media_is_picture_in_picture,
            }),
            can_inspect_element: menu.can_inspect_element,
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
    items: *const sys::ZbSelectItem,
    item_count: usize,
) {
    // SAFETY: The engine calls back with its context and `item_count` items, whose strings are valid for the call.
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
            // SAFETY: The item's strings are valid for the call.
            let (label, value) = unsafe {
                (
                    zb_string(item.label).unwrap_or_default(),
                    zb_string(item.value).unwrap_or_default(),
                )
            };
            match item.kind {
                sys::ZB_SELECT_ITEM_GROUP => SelectItem::Group(label),
                sys::ZB_SELECT_ITEM_SEPARATOR => SelectItem::Separator,
                sys::ZB_SELECT_ITEM_SUGGESTION => SelectItem::Suggestion {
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
    settings: *const sys::ZbAppearanceSettings,
) {
    // SAFETY: The engine calls back with its context and settings whose strings are valid for the call.
    let (shared, settings) = unsafe { (shared(context), &*settings) };
    let theme_preference = |value| match value {
        sys::ZB_THEME_PREFERENCE_LIGHT => ThemePreference::Light,
        sys::ZB_THEME_PREFERENCE_DARK => ThemePreference::Dark,
        _ => ThemePreference::System,
    };
    let settings = AppearanceSettings {
        interface_theme: theme_preference(settings.interface_theme),
        website_color_scheme: theme_preference(settings.website_color_scheme),
        // SAFETY: The string is valid for the call.
        color_theme: unsafe { zb_string(settings.color_theme) }.unwrap_or_default(),
        show_bookmarks_bar: match settings.show_bookmarks_bar {
            sys::ZB_SHOW_BOOKMARKS_BAR_NEVER => ShowBookmarksBar::Never,
            sys::ZB_SHOW_BOOKMARKS_BAR_ON_HOVER => ShowBookmarksBar::OnHover,
            sys::ZB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE => ShowBookmarksBar::OnNewTabPage,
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
