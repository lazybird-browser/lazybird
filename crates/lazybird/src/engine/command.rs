use super::*;
use crate::{
    bookmarks::BookmarkId,
    sync::history::{HistoryChanges, TimeRange},
};

fn id_or_empty(id: &Option<BookmarkId>) -> &str {
    id.as_ref().map_or("", |id| &id.0)
}

fn destination_kind_code(kind: LocationBarDestination) -> u32 {
    match kind {
        LocationBarDestination::Url => sys::LB_LOCATION_BAR_DESTINATION_URL,
        LocationBarDestination::Search => sys::LB_LOCATION_BAR_DESTINATION_SEARCH,
    }
}

/// Each command of [`Engine`] is a variant. The engine's thread carries it out, or a test records it.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    OpenWindow {
        window: WindowId,
        is_private: bool,
    },
    CloseWindow(WindowId),
    RestoreClosedWindow {
        closed_window: WindowId,
        window: WindowId,
    },
    ForgetClosedWindow(WindowId),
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
    AllowScriptsToClose(TabId),
    MoveTabToWindow {
        tab: TabId,
        window: WindowId,
    },
    CreateTab {
        tab: TabId,
        window: WindowId,
        text: String,
        destination_kind: LocationBarDestination,
        size: DeviceSize,
        scale_factor: f32,
        active: bool,
    },
    AskToCloseTab(TabId),
    CloseTab {
        tab: TabId,
        history: ClosedTabHistory,
    },
    RestoreClosedTabHistory {
        closed_tab: TabId,
        tab: TabId,
    },
    CopyTab {
        source: TabId,
        tab: TabId,
    },
    SetTabHistoryKey {
        tab: TabId,
        key: u64,
    },
    KeepTabHistories(Vec<u64>),
    SetClosedSessions(Vec<ClosedSession>),
    ClosedSessionReopened {
        request: u64,
        reopened: Option<ReopenedSession>,
    },
    ClosedSessionForgotten {
        request: u64,
        forgotten: bool,
    },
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
        destination_kind: LocationBarDestination,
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
    ReloadWithoutCache(TabId),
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
        origin: String,
        policy: Option<AutoplayPolicy>,
    },
    SetSiteForceDark {
        tab: TabId,
        origin: String,
        enabled: bool,
    },
    SetSiteContentBlocking {
        tab: TabId,
        origin: String,
        enabled: bool,
    },
    SetSitePermission {
        tab: TabId,
        origin: String,
        permission: Permission,
        decision: Option<PermissionDecision>,
    },
    ResetSiteSettings {
        tab: TabId,
        origin: String,
    },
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
    SendExtensionActions,
    MediaKey {
        tab: TabId,
        key: MediaKey,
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
    OpenExtensionMenu {
        tab: TabId,
        menu: u64,
        owner: ExtensionMenuOwner,
    },
    HideExtensionMenu {
        tab: TabId,
        menu: u64,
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
        web_custom_data: Option<Vec<u8>>,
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
        picker: u64,
        color: Option<gpui::Rgba>,
        closed: bool,
    },
    QuerySuggestions {
        query: u64,
        text: String,
        is_private: bool,
    },
    CancelSuggestions,
    ChangeExtensionInput {
        tab: TabId,
        extension_load: u64,
        query: u64,
        text: String,
    },
    EnterExtensionInput {
        tab: TabId,
        extension_load: u64,
        suggestion: u64,
        text: String,
        in_new_tab: bool,
    },
    DeleteExtensionSuggestion {
        tab: TabId,
        extension_load: u64,
        suggestion: u64,
    },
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
    QuerySiteDetails {
        address: String,
    },
    SetSystemAppearance {
        dark: bool,
    },
    SetShowBookmarksBar(ShowBookmarksBar),
    ClickExtensionAction {
        tab: TabId,
        extension_id: String,
        click: ExtensionClick,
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
    /// `None` for a folder is the bookmarks bar.
    AddBookmark {
        /// The bookmark gets the icon of the tab's page, if that is the page it is for.
        tab: Option<TabId>,
        folder: Option<BookmarkId>,
        url: String,
        title: String,
        /// Where the bookmark goes among the items of the folder. `usize::MAX` is the end.
        index: usize,
    },
    AddBookmarkFolder {
        parent: Option<BookmarkId>,
        title: String,
    },
    EditBookmark {
        id: BookmarkId,
        url: String,
        title: String,
    },
    RenameBookmarkFolder {
        id: BookmarkId,
        title: String,
    },
    MoveBookmark {
        id: BookmarkId,
        folder: Option<BookmarkId>,
        /// The place in the folder as it was before the move. A larger index than the folder has is its end.
        index: usize,
    },
    RemoveBookmark(BookmarkId),
    /// Both are the JSON of all bookmarks. The bookmarks stay as they are when they are not `expected` any more.
    ApplySyncedBookmarks {
        expected: String,
        items: String,
    },
    QueryHistory {
        query: u64,
        visited: TimeRange,
    },
    ApplySyncedHistory(HistoryChanges),
    MoveSelectionOfBookmarksPage(BookmarksPageId),
    DeleteSelectionOfBookmarksPage(BookmarksPageId),
    SetContentBlocking(bool),
    SetFilterListEnabled {
        identifier: String,
        enabled: bool,
    },
    /// The name in the settings of one of Ladybird's color themes, such as "neutral" or "harbor".
    SetColorTheme(String),
    CompleteFirstRun,
}

/// The engine carries out the command on its own thread.
pub(super) fn run(shared: &Shared, command: Command) {
    match command {
        Command::OpenWindow { window, is_private } => sys::lb_window_open(window, is_private),
        Command::CloseWindow(window) => sys::lb_window_close(window),
        Command::RestoreClosedWindow {
            closed_window,
            window,
        } => sys::lb_window_restore_closed(closed_window, window),
        Command::ForgetClosedWindow(window) => sys::lb_window_forget_closed(window),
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
                title_preface: sys::LbString {
                    characters: report.title_preface.as_ptr().cast(),
                    length: report.title_preface.len(),
                },
            };
            // SAFETY: The report, its tabs and its text are valid for the call. The call copies them.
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
        Command::AllowScriptsToClose(tab) => sys::lb_tab_allow_scripts_to_close(tab),
        Command::CreateTab {
            tab,
            window,
            text,
            destination_kind,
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
                    destination_kind_code(destination_kind),
                    size.width,
                    size.height,
                    scale_factor as f64,
                    active,
                )
            };
        }
        Command::AskToCloseTab(tab) => sys::lb_tab_ask_to_close(tab),
        Command::CloseTab { tab, history } => {
            shared.frames.lock().remove(&tab);
            sys::lb_tab_close(tab, history == ClosedTabHistory::Keep);
        }
        Command::RestoreClosedTabHistory { closed_tab, tab } => {
            sys::lb_tab_restore_closed_history(closed_tab, tab)
        }
        Command::SetClosedSessions(sessions) => {
            let json = serde_json::to_string(&sessions).expect("the sessions are valid JSON");
            // SAFETY: The string is valid for the call. The call copies it.
            unsafe { sys::lb_engine_set_closed_sessions(json.as_ptr().cast(), json.len()) };
        }
        Command::ClosedSessionReopened { request, reopened } => {
            let (tab, window) = match reopened {
                Some(ReopenedSession::Tab(tab)) => (tab, 0),
                Some(ReopenedSession::Window(window)) => (0, window),
                None => (0, 0),
            };
            sys::lb_closed_session_reopened(request, tab, window)
        }
        Command::ClosedSessionForgotten { request, forgotten } => {
            sys::lb_closed_session_forgotten(request, forgotten)
        }
        Command::CopyTab { source, tab } => sys::lb_tab_copy(source, tab),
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
            destination_kind,
            from_location_bar,
        } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_load(
                    tab,
                    text.as_ptr().cast(),
                    text.len(),
                    destination_kind_code(destination_kind),
                    from_location_bar,
                )
            };
        }
        Command::GoBack(tab) => sys::lb_tab_go_back(tab),
        Command::GoForward(tab) => sys::lb_tab_go_forward(tab),
        Command::QuerySessionHistory { tab, back } => sys::lb_tab_query_session_history(tab, back),
        Command::GoToHistoryStep { tab, step } => sys::lb_tab_go_to_history_step(tab, step),
        Command::Reload(tab) => sys::lb_tab_reload(tab, false),
        Command::ReloadWithoutCache(tab) => sys::lb_tab_reload(tab, true),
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
        Command::SetSiteAutoplay {
            tab,
            origin,
            policy,
        } => {
            // SAFETY: The origin is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_set_site_autoplay(
                    tab,
                    origin.as_ptr().cast(),
                    origin.len(),
                    policy.is_some(),
                    policy.map_or(0, AutoplayPolicy::code),
                )
            }
        }
        Command::SetSiteForceDark {
            tab,
            origin,
            enabled,
        } => {
            // SAFETY: The origin is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_set_site_force_dark(tab, origin.as_ptr().cast(), origin.len(), enabled)
            }
        }
        Command::SetSiteContentBlocking {
            tab,
            origin,
            enabled,
        } => {
            // SAFETY: The origin is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_set_site_content_blocking(
                    tab,
                    origin.as_ptr().cast(),
                    origin.len(),
                    enabled,
                )
            }
        }
        Command::SetSitePermission {
            tab,
            origin,
            permission,
            decision,
        } => {
            // SAFETY: The origin is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_set_site_permission(
                    tab,
                    origin.as_ptr().cast(),
                    origin.len(),
                    match permission {
                        Permission::Camera => sys::LB_PERMISSION_CAMERA,
                        Permission::Geolocation => sys::LB_PERMISSION_GEOLOCATION,
                        Permission::Microphone => sys::LB_PERMISSION_MICROPHONE,
                        Permission::Notifications => sys::LB_PERMISSION_NOTIFICATIONS,
                    },
                    match decision {
                        Some(PermissionDecision::Allow) => sys::LB_PERMISSION_DECISION_ALLOW,
                        Some(PermissionDecision::AllowOnce) => {
                            sys::LB_PERMISSION_DECISION_ALLOW_ONCE
                        }
                        Some(PermissionDecision::Block) => sys::LB_PERMISSION_DECISION_BLOCK,
                        None => sys::LB_PERMISSION_DECISION_ASK,
                    },
                )
            }
        }
        Command::ResetSiteSettings { tab, origin } => {
            // SAFETY: The origin is valid for the call. The call copies it.
            unsafe { sys::lb_tab_reset_site_settings(tab, origin.as_ptr().cast(), origin.len()) }
        }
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
        Command::SendExtensionActions => sys::lb_engine_send_extension_actions(),
        Command::MediaKey { tab, key } => {
            let key = match key {
                MediaKey::PlayPause => sys::LB_MEDIA_KEY_PLAY_PAUSE,
                MediaKey::NextTrack => sys::LB_MEDIA_KEY_NEXT_TRACK,
                MediaKey::PreviousTrack => sys::LB_MEDIA_KEY_PREVIOUS_TRACK,
                MediaKey::Stop => sys::LB_MEDIA_KEY_STOP,
            };
            sys::lb_tab_media_key(tab, key);
        }
        Command::ClickExtensionMenuItem {
            tab,
            item,
            modifiers,
        } => sys::lb_tab_click_extension_menu_item(tab, item, modifiers),
        Command::OpenExtensionMenu { tab, menu, owner } => {
            let (owner, id) = match &owner {
                ExtensionMenuOwner::Tab => (sys::LB_EXTENSION_MENU_OF_TAB, ""),
                ExtensionMenuOwner::Button(extension, ExtensionButton::Action) => {
                    (sys::LB_EXTENSION_MENU_OF_BUTTON, extension.as_str())
                }
                ExtensionMenuOwner::Button(extension, ExtensionButton::PageAction) => {
                    (sys::LB_EXTENSION_MENU_OF_PAGE_ACTION, extension.as_str())
                }
                ExtensionMenuOwner::Tools(extension) => {
                    (sys::LB_EXTENSION_MENU_OF_TOOLS, extension.as_str())
                }
                ExtensionMenuOwner::Bookmark(BookmarkId(id)) => {
                    (sys::LB_EXTENSION_MENU_OF_BOOKMARK, id.as_ref())
                }
            };
            // SAFETY: The ID is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_open_extension_menu(tab, menu, owner, id.as_ptr().cast(), id.len())
            };
        }
        Command::HideExtensionMenu { tab, menu } => sys::lb_tab_hide_extension_menu(tab, menu),
        Command::SelectDropdownClosed { tab, request, item } => sys::lb_tab_select_dropdown_closed(
            tab,
            request,
            item.is_some(),
            item.unwrap_or_default(),
        ),
        Command::ClipboardRead {
            request,
            text,
            web_custom_data,
        } => {
            let (characters, length) = text.as_ref().map_or((std::ptr::null(), 0), |text| {
                (text.as_ptr().cast::<c_char>(), text.len())
            });
            let (web_custom_bytes, web_custom_length) = web_custom_data
                .as_ref()
                .map_or((std::ptr::null(), 0), |data| (data.as_ptr(), data.len()));
            // SAFETY: The text and the data are valid for the call. The call copies them.
            unsafe {
                sys::lb_engine_clipboard_read(
                    request,
                    characters,
                    length,
                    web_custom_bytes,
                    web_custom_length,
                )
            };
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
        Command::ColorPickerUpdate {
            tab,
            picker,
            color,
            closed,
        } => {
            let packed = color.map_or(0, |color| {
                let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
                (channel(color.r) << 24)
                    | (channel(color.g) << 16)
                    | (channel(color.b) << 8)
                    | channel(color.a)
            });
            sys::lb_tab_color_picker_update(tab, picker, color.is_some(), packed, closed);
        }
        Command::QuerySuggestions {
            query,
            text,
            is_private,
        } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe {
                sys::lb_engine_query_suggestions(
                    query,
                    text.as_ptr().cast(),
                    text.len(),
                    is_private,
                )
            };
        }
        Command::CancelSuggestions => sys::lb_engine_cancel_suggestions(),
        Command::ChangeExtensionInput {
            tab,
            extension_load,
            query,
            text,
        } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_extension_input_changed(
                    tab,
                    extension_load,
                    query,
                    text.as_ptr().cast(),
                    text.len(),
                )
            };
        }
        Command::EnterExtensionInput {
            tab,
            extension_load,
            suggestion,
            text,
            in_new_tab,
        } => {
            // SAFETY: The text is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_extension_input_entered(
                    tab,
                    extension_load,
                    suggestion,
                    text.as_ptr().cast(),
                    text.len(),
                    in_new_tab,
                )
            };
        }
        Command::DeleteExtensionSuggestion {
            tab,
            extension_load,
            suggestion,
        } => sys::lb_tab_delete_extension_suggestion(tab, extension_load, suggestion),
        Command::RecordLocationBarUse(used) => {
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_engine_record_location_bar_use(
                    used.input.as_ptr().cast(),
                    used.input.len(),
                    used.destination.as_ptr().cast(),
                    used.destination.len(),
                    destination_kind_code(used.destination_kind),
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
        Command::QuerySiteDetails { address } => {
            // SAFETY: The string is valid for the call. The call copies it.
            unsafe { sys::lb_engine_query_site_details(address.as_ptr().cast(), address.len()) }
        }
        Command::SetSystemAppearance { dark } => sys::lb_engine_set_system_appearance(dark),
        Command::SetShowBookmarksBar(show) => sys::lb_engine_set_show_bookmarks_bar(match show {
            ShowBookmarksBar::Always => sys::LB_SHOW_BOOKMARKS_BAR_ALWAYS,
            ShowBookmarksBar::Never => sys::LB_SHOW_BOOKMARKS_BAR_NEVER,
            ShowBookmarksBar::OnHover => sys::LB_SHOW_BOOKMARKS_BAR_ON_HOVER,
            ShowBookmarksBar::OnNewTabPage => sys::LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE,
        }),
        Command::ClickExtensionAction {
            tab,
            extension_id,
            click,
        } => {
            // SAFETY: The ID is valid for the call. The call copies it.
            unsafe {
                sys::lb_tab_click_extension_action(
                    tab,
                    extension_id.as_ptr().cast(),
                    extension_id.len(),
                    match click.button {
                        ExtensionButton::Action => sys::LB_EXTENSION_BUTTON_ACTION,
                        ExtensionButton::PageAction => sys::LB_EXTENSION_BUTTON_PAGE_ACTION,
                    },
                    click.is_middle_click,
                    click.modifiers,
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
        Command::AddBookmark {
            tab,
            folder,
            url,
            title,
            index,
        } => {
            let folder = id_or_empty(&folder);
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_bookmark_add(
                    tab.unwrap_or(0),
                    folder.as_ptr().cast(),
                    folder.len(),
                    url.as_ptr().cast(),
                    url.len(),
                    title.as_ptr().cast(),
                    title.len(),
                    index,
                )
            };
        }
        Command::AddBookmarkFolder { parent, title } => {
            let parent = id_or_empty(&parent);
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_bookmark_add_folder(
                    parent.as_ptr().cast(),
                    parent.len(),
                    title.as_ptr().cast(),
                    title.len(),
                )
            };
        }
        Command::EditBookmark { id, url, title } => {
            let id = &id.0;
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_bookmark_edit(
                    id.as_ptr().cast(),
                    id.len(),
                    url.as_ptr().cast(),
                    url.len(),
                    title.as_ptr().cast(),
                    title.len(),
                )
            };
        }
        Command::RenameBookmarkFolder { id, title } => {
            let id = &id.0;
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_bookmark_rename_folder(
                    id.as_ptr().cast(),
                    id.len(),
                    title.as_ptr().cast(),
                    title.len(),
                )
            };
        }
        Command::MoveBookmark { id, folder, index } => {
            let (id, folder) = (&id.0, id_or_empty(&folder));
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_bookmark_move(
                    id.as_ptr().cast(),
                    id.len(),
                    folder.as_ptr().cast(),
                    folder.len(),
                    index,
                )
            };
        }
        Command::RemoveBookmark(BookmarkId(id)) => {
            // SAFETY: The ID is valid for the call. The call copies it.
            unsafe { sys::lb_bookmark_remove(id.as_ptr().cast(), id.len()) };
        }
        Command::ApplySyncedBookmarks { expected, items } => {
            // SAFETY: The strings are valid for the call. The call copies them.
            unsafe {
                sys::lb_bookmarks_apply(
                    expected.as_ptr().cast(),
                    expected.len(),
                    items.as_ptr().cast(),
                    items.len(),
                )
            };
        }
        Command::QueryHistory { query, visited } => {
            sys::lb_history_query(query, visited.since, visited.until)
        }
        Command::ApplySyncedHistory(changes) => {
            let json = serde_json::to_string(&changes).expect("the changes are valid JSON");
            // SAFETY: The string is valid for the call. The call copies it.
            unsafe { sys::lb_history_apply(json.as_ptr().cast(), json.len()) };
        }
        Command::MoveSelectionOfBookmarksPage(page) => {
            sys::lb_bookmarks_page_move_selection(page.0)
        }
        Command::DeleteSelectionOfBookmarksPage(page) => {
            sys::lb_bookmarks_page_delete_selection(page.0)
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
