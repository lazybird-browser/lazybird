use std::{num::NonZeroU32, path::PathBuf, sync::Arc};

use gpui::{CursorStyle, Image, SharedString};
use ladybird_sys as sys;

mod accessibility;
mod bookmarks;
mod downloads;
mod extensions;
mod location_bar;
mod menus;
mod page;
mod passkeys;
mod picture_in_picture;
mod prompts;
mod settings;
mod windows;

pub use accessibility::*;
pub use bookmarks::*;
pub use downloads::*;
pub use extensions::*;
pub use location_bar::*;
pub use menus::*;
pub use page::*;
pub use passkeys::*;
pub use picture_in_picture::*;
pub use prompts::*;
pub use settings::*;
pub use windows::*;

use super::{TabId, WindowId};
use crate::{
    bookmarks::BookmarkNode, extension_colors::ExtensionColors, sync::history::VisitedPage,
};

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
    /// The answer to [`Engine::ask_to_close_tab`].
    CloseAnswered {
        tab: TabId,
        /// `false` when the user chose to stay on the page.
        may_close: bool,
    },
    /// The engine closed the tab's page to free memory. The tab stays, and its page comes back when
    /// [`Engine::create_tab`] creates it again.
    TabDiscarded(TabId),
    /// The user clicked a notification of the tab's page. The window brings the tab and itself to the front.
    ShowTab(TabId),
    /// An extension made the tab the current tab of its window. Its window stays where it is.
    ActivateTab(TabId),
    /// An extension chose the tab that becomes active when this one closes while it is active.
    TabSuccessor {
        tab: TabId,
        successor: Option<TabId>,
    },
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
        address: PageAddress,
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
    /// The tab's page crashed, or the tab shows a page again.
    PageCrashChanged(TabId, Option<PageCrash>),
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
    /// The colors that an extension gives the window. They are empty when the window has its own.
    ExtensionColors {
        window: WindowId,
        colors: ExtensionColors,
    },
    PictureInPicture(PictureInPictureChange),
    /// All the bookmarks: once at the start, and then after each change.
    BookmarksChanged(Vec<BookmarkNode>),
    /// The same bookmarks as JSON, with all that Ladybird keeps of them.
    BookmarksToSync(String),
    /// The answer to [`Engine::query_history`].
    HistoryPages {
        query: u64,
        pages: Vec<VisitedPage>,
    },
    /// The user removed the pages. With `cleared_since`, the user cleared all pages visited since that time.
    HistoryRemoved {
        urls: Vec<String>,
        cleared_since: Option<i64>,
    },
    /// An icon that bookmarks name with the hash. It comes only once, before the bookmarks do.
    BookmarkIcon {
        hash: SharedString,
        icon: Arc<Image>,
    },
    BookmarksPage(BookmarksPageId, BookmarksPageMessage),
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
    /// The page or the frame that asked is gone. The shell closes the question, and must not answer it.
    QuestionWithdrawn(TabId, PageQuestion),
    /// The ID and the initial color of the picker. The shell must answer with [`Engine::color_picker_update`].
    ColorPicker(TabId, u64, gpui::Rgba),
    /// The keywords of all extensions.
    ExtensionKeywords(Vec<ExtensionKeyword>),
    /// All that the extension suggests so far for the [`Engine::change_extension_input`] call with the ID in `query`.
    ExtensionSuggestions {
        tab: TabId,
        extension_load: u64,
        query: u64,
        suggestions: Vec<ExtensionSuggestion>,
    },
    /// The answer to the [`Engine::query_suggestions`] call with the ID in `query`. The best suggestion is first.
    /// Until `is_final`, better suggestions come later and replace these.
    Suggestions {
        query: u64,
        suggestions: Vec<Suggestion>,
        is_final: bool,
    },
    /// The answer to [`Engine::query_top_sites`].
    TopSites(Vec<HistoryPage>),
    /// What the history knows about the page at `address`: the answer to [`Engine::query_site_details`], where `page` is
    /// `None` when the address is not a URL. It also comes when a page outside private windows gets its favicon, for the
    /// page's URL and for each URL that redirected to it.
    SiteDetails {
        address: String,
        page: Option<HistoryPage>,
    },
    /// The answer to [`Engine::query_session_history`]: the pages that the tab can go to in the direction of `back`,
    /// the nearest first.
    SessionHistory {
        tab: TabId,
        back: bool,
        entries: Vec<SessionHistoryEntry>,
    },
    /// `items` are all the items that the extension has now in the open menu with the ID. Also the answer to
    /// [`Engine::open_extension_menu`], once for each extension that has items in the menu.
    ExtensionMenuChanged {
        tab: TabId,
        menu: u64,
        extension_id: String,
        items: Vec<ExtensionMenuItem>,
    },
    /// These items of the open menu, by their IDs, have an icon now.
    ExtensionMenuIcons {
        tab: TabId,
        menu: u64,
        icons: Vec<(u64, Arc<gpui::Image>)>,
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
    /// The extension no longer asks for the permissions of the request, for example because it stopped.
    ExtensionPermissionPromptWithdrawn(u64),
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
    /// An extension asks to reopen the closed tab or window, or the one that closed last. The shell answers with
    /// [`Engine::closed_session_reopened`].
    ReopenClosedSession {
        request: u64,
        session: Option<ClosedSessionId>,
    },
    /// An extension asks that the user can no longer reopen the closed tab or window. The shell answers with
    /// [`Engine::closed_session_forgotten`].
    ForgetClosedSession {
        request: u64,
        session: ClosedSessionId,
        kind: ClosedSessionKind,
    },
}

impl EngineEvent {
    /// The name of the event, without what it holds.
    pub fn name(&self) -> String {
        let event = format!("{self:?}");
        event
            .split(['(', ' ', '{'])
            .next()
            .unwrap_or_default()
            .to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardContent {
    Text {
        text: String,
        /// What the page copied under types of its own, as Ladybird packs it. Other applications must not see it.
        web_custom_data: Option<Vec<u8>>,
    },
    Png(Vec<u8>),
}
