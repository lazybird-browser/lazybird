//! The declarations of `bridge/zanybird_bridge.h`, written by hand. The header documents each item. The declarations
//! must match the header exactly: the order and the types of every struct field and function parameter.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

/// The directory of the Ladybird build that the bridge was built with that holds Ladybird's executable: the
/// `Contents/MacOS` directory of its Ladybird.app on macOS, and its `bin` directory elsewhere. Give it to the engine as
/// [`ZbConfig::ladybird_app_directory`].
pub const LADYBIRD_APP_DIRECTORY: &str = env!("ZANYBIRD_LADYBIRD_APP_DIR");

pub type ZbTabId = u64;
pub type ZbWindowId = u64;

pub const ZB_MOD_ALT: u32 = 1 << 0;
pub const ZB_MOD_CTRL: u32 = 1 << 1;
pub const ZB_MOD_SHIFT: u32 = 1 << 2;
pub const ZB_MOD_SUPER: u32 = 1 << 3;

pub const ZB_BUTTON_PRIMARY: u32 = 1 << 0;
pub const ZB_BUTTON_SECONDARY: u32 = 1 << 1;
pub const ZB_BUTTON_MIDDLE: u32 = 1 << 2;
pub const ZB_BUTTON_BACKWARD: u32 = 1 << 3;
pub const ZB_BUTTON_FORWARD: u32 = 1 << 4;

pub const ZB_MOUSE_DOWN: u32 = 0;
pub const ZB_MOUSE_UP: u32 = 1;
pub const ZB_MOUSE_MOVE: u32 = 2;
pub const ZB_MOUSE_LEAVE: u32 = 3;
pub const ZB_MOUSE_WHEEL: u32 = 4;

pub const ZB_KEY_DOWN: u32 = 0;
pub const ZB_KEY_UP: u32 = 1;

pub const ZB_CURSOR_ARROW: u32 = 0;
pub const ZB_CURSOR_HAND: u32 = 1;
pub const ZB_CURSOR_IBEAM: u32 = 2;
pub const ZB_CURSOR_CROSSHAIR: u32 = 3;
pub const ZB_CURSOR_RESIZE_HORIZONTAL: u32 = 4;
pub const ZB_CURSOR_RESIZE_VERTICAL: u32 = 5;
pub const ZB_CURSOR_RESIZE_DIAGONAL_TLBR: u32 = 6;
pub const ZB_CURSOR_RESIZE_DIAGONAL_BLTR: u32 = 7;
pub const ZB_CURSOR_RESIZE_COLUMN: u32 = 8;
pub const ZB_CURSOR_RESIZE_ROW: u32 = 9;
pub const ZB_CURSOR_OPEN_HAND: u32 = 10;
pub const ZB_CURSOR_CLOSED_HAND: u32 = 11;
pub const ZB_CURSOR_NOT_ALLOWED: u32 = 12;
pub const ZB_CURSOR_HIDDEN: u32 = 13;
pub const ZB_CURSOR_DRAG_COPY: u32 = 14;
pub const ZB_CURSOR_DRAG_LINK: u32 = 15;

pub const ZB_ZOOM_IN: u32 = 0;
pub const ZB_ZOOM_OUT: u32 = 1;
pub const ZB_ZOOM_RESET: u32 = 2;

pub const ZB_EDIT_CUT: u32 = 0;
pub const ZB_EDIT_COPY: u32 = 1;
pub const ZB_EDIT_PASTE: u32 = 2;
pub const ZB_EDIT_SELECT_ALL: u32 = 3;
pub const ZB_EDIT_UNDO: u32 = 4;
pub const ZB_EDIT_REDO: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbString {
    pub characters: *const c_char,
    pub length: usize,
}

pub const ZB_CONTEXT_MENU_PAGE: u32 = 0;
pub const ZB_CONTEXT_MENU_LINK: u32 = 1;
pub const ZB_CONTEXT_MENU_IMAGE: u32 = 2;
pub const ZB_CONTEXT_MENU_MEDIA: u32 = 3;

pub const ZB_WINDOW_STATE_NORMAL: u32 = 0;
pub const ZB_WINDOW_STATE_MINIMIZED: u32 = 1;
pub const ZB_WINDOW_STATE_MAXIMIZED: u32 = 2;
pub const ZB_WINDOW_STATE_FULLSCREEN: u32 = 3;

pub const ZB_WINDOW_REQUEST_MOVE_TABS: u32 = 0;
pub const ZB_WINDOW_REQUEST_ACTIVATE_TAB: u32 = 1;
pub const ZB_WINDOW_REQUEST_SET_TAB_PINNED: u32 = 2;
pub const ZB_WINDOW_REQUEST_OPEN_WINDOW: u32 = 3;
pub const ZB_WINDOW_REQUEST_CHANGE_WINDOW: u32 = 4;
pub const ZB_WINDOW_REQUEST_REMOVE_WINDOW: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbTabMove {
    pub tab: ZbTabId,
    pub window: ZbWindowId,
    pub index: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbWindowRequest {
    pub id: u64,
    pub kind: u32,
    pub moves: *const ZbTabMove,
    pub move_count: usize,
    pub tab: ZbTabId,
    pub window: ZbWindowId,
    pub pinned: bool,
    pub urls: *const ZbString,
    pub url_count: usize,
    pub has_focused: bool,
    pub focused: bool,
    pub has_state: bool,
    pub state: u32,
    pub has_left: bool,
    pub left: i32,
    pub has_top: bool,
    pub top: i32,
    pub has_width: bool,
    pub width: i32,
    pub has_height: bool,
    pub height: i32,
    pub draw_attention: bool,
    pub is_private: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbWindowReport {
    pub is_focused: bool,
    pub is_closing: bool,
    pub state: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub tabs: *const ZbTabId,
    pub tab_count: usize,
    pub has_current_tab: bool,
    pub current_tab_index: u32,
    pub moved_tab: ZbTabId,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbContextMenu {
    pub kind: u32,
    pub x: f32,
    pub y: f32,
    pub is_editable: bool,
    pub selected_text: ZbString,
    pub selected_url: ZbString,
    pub search_label: ZbString,
    pub misspelled_word: ZbString,
    pub spelling_guesses: *const ZbString,
    pub spelling_guess_count: usize,
    pub link_url: ZbString,
    pub link_noun: ZbString,
    pub source_url: ZbString,
    pub image_can_be_copied: bool,
    pub media_is_video: bool,
    pub media_is_playing: bool,
    pub media_is_muted: bool,
    pub media_has_controls: bool,
    pub media_is_looping: bool,
    pub media_is_fullscreen: bool,
    pub media_can_enter_picture_in_picture: bool,
    pub media_is_picture_in_picture: bool,
    pub can_inspect_element: bool,
    pub makes_link_to_highlight: bool,
    pub media_playback_rate: f64,
    pub extension_items: *const ZbExtensionMenuItem,
    pub extension_item_count: usize,
}

pub const ZB_EXTENSION_MENU_ITEM_NORMAL: u32 = 0;
pub const ZB_EXTENSION_MENU_ITEM_CHECKBOX: u32 = 1;
pub const ZB_EXTENSION_MENU_ITEM_RADIO: u32 = 2;
pub const ZB_EXTENSION_MENU_ITEM_SEPARATOR: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbExtensionMenuItem {
    pub extension_id: ZbString,
    pub extension_name: ZbString,
    pub id: u64,
    pub has_parent: bool,
    pub parent_id: u64,
    pub kind: u32,
    pub title: ZbString,
    pub enabled: bool,
    pub checked: bool,
}

pub const ZB_CONTEXT_MENU_OPEN_LINK_IN_NEW_TAB: u32 = 0;
pub const ZB_CONTEXT_MENU_COPY_LINK: u32 = 1;
pub const ZB_CONTEXT_MENU_DOWNLOAD_LINK: u32 = 2;
pub const ZB_CONTEXT_MENU_SAVE_LINK_AS: u32 = 3;
pub const ZB_CONTEXT_MENU_OPEN_SOURCE_IN_NEW_TAB: u32 = 4;
pub const ZB_CONTEXT_MENU_OPEN_SOURCE: u32 = 5;
pub const ZB_CONTEXT_MENU_COPY_SOURCE_URL: u32 = 6;
pub const ZB_CONTEXT_MENU_SAVE_SOURCE_AS: u32 = 7;
pub const ZB_CONTEXT_MENU_COPY_IMAGE: u32 = 8;
pub const ZB_CONTEXT_MENU_OPEN_SELECTED_URL_IN_NEW_TAB: u32 = 9;
pub const ZB_CONTEXT_MENU_SEARCH_SELECTION: u32 = 10;
pub const ZB_CONTEXT_MENU_REPLACE_MISSPELLING: u32 = 11;
pub const ZB_CONTEXT_MENU_IGNORE_SPELLING: u32 = 12;
pub const ZB_CONTEXT_MENU_LEARN_SPELLING: u32 = 13;
pub const ZB_CONTEXT_MENU_MEDIA_TOGGLE_PLAY: u32 = 14;
pub const ZB_CONTEXT_MENU_MEDIA_TOGGLE_MUTE: u32 = 15;
pub const ZB_CONTEXT_MENU_MEDIA_TOGGLE_CONTROLS: u32 = 16;
pub const ZB_CONTEXT_MENU_MEDIA_TOGGLE_LOOP: u32 = 17;
pub const ZB_CONTEXT_MENU_MEDIA_TOGGLE_PICTURE_IN_PICTURE: u32 = 18;
pub const ZB_CONTEXT_MENU_MEDIA_TOGGLE_FULLSCREEN: u32 = 19;
pub const ZB_CONTEXT_MENU_INSPECT_ELEMENT: u32 = 20;
pub const ZB_CONTEXT_MENU_COPY_LINK_TO_HIGHLIGHT: u32 = 21;
pub const ZB_CONTEXT_MENU_MEDIA_SET_PLAYBACK_RATE: u32 = 22;

pub const ZB_SELECT_ITEM_OPTION: u32 = 0;
pub const ZB_SELECT_ITEM_GROUP: u32 = 1;
pub const ZB_SELECT_ITEM_SEPARATOR: u32 = 2;
pub const ZB_SELECT_ITEM_SUGGESTION: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbSelectItem {
    pub kind: u32,
    pub id: u32,
    pub selected: bool,
    pub disabled: bool,
    pub in_group: bool,
    pub label: ZbString,
    pub value: ZbString,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZbMouseEvent {
    pub r#type: u32,
    pub x: f32,
    pub y: f32,
    pub button: u32,
    pub buttons: u32,
    pub modifiers: u32,
    pub click_count: u32,
    pub wheel_delta_x: f32,
    pub wheel_delta_y: f32,
    pub wheel_is_precise: bool,
    pub wheel_phase: u32,
    pub gesture: u64,
}

pub const ZB_PANE_MAIN: u32 = 0;
pub const ZB_PANE_SPLIT: u32 = 1;
pub const ZB_PANE_EXTENSION_POPUP: u32 = 2;

pub const ZB_EXTENSION_POPUP_OPEN: u32 = 0;
pub const ZB_EXTENSION_POPUP_RESIZE: u32 = 1;
pub const ZB_EXTENSION_POPUP_CLOSE: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbExtensionAction {
    pub id: ZbString,
    pub name: ZbString,
    pub title: ZbString,
    pub badge_text: ZbString,
    pub badge_background_color: u32,
    pub badge_text_color: u32,
    pub enabled: bool,
    pub pinned: bool,
    pub has_options_page: bool,
    pub icon_width: u32,
    pub icon_height: u32,
    pub icon_stride: usize,
    pub icon_bgra: *const u8,
}

pub const ZB_WHEEL_PHASE_NONE: u32 = 0;
pub const ZB_WHEEL_PHASE_ONGOING: u32 = 1;
pub const ZB_WHEEL_PHASE_MOMENTUM: u32 = 2;
pub const ZB_WHEEL_PHASE_ENDED: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbKeyEvent {
    pub r#type: u32,
    pub modifiers: u32,
    pub repeat: bool,
    pub key: *const c_char,
    pub key_length: usize,
    pub text: *const c_char,
    pub text_length: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ZbCallbacks {
    pub context: *mut c_void,
    pub ready: unsafe extern "C" fn(
        context: *mut c_void,
        ok: bool,
        error: *const c_char,
        error_length: usize,
    ),
    pub tab_opened: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        opener: ZbTabId,
        window: ZbWindowId,
        activate: bool,
        is_private: bool,
    ),
    pub tab_closed: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId),
    pub title_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        title: *const c_char,
        title_length: usize,
    ),
    pub url_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        url: *const c_char,
        url_length: usize,
    ),
    pub loading_changed: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, is_loading: bool),
    pub navigation_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        can_go_back: bool,
        can_go_forward: bool,
    ),
    pub frame: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
        opaque: bool,
        device_pixel_ratio: f64,
    ),
    pub favicon_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
    ),
    pub cursor_changed: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, cursor: u32),
    pub link_hovered: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        url: *const c_char,
        url_length: usize,
    ),
    pub remote_layer_changed:
        unsafe extern "C" fn(context: *mut c_void, window: ZbWindowId, pane: u32, context_id: u32),
    pub context_menu:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, menu: *const ZbContextMenu),
    pub select_dropdown: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        request_id: u64,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        items: *const ZbSelectItem,
        item_count: usize,
    ),
    pub select_dropdown_closed: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId),
    pub choose_save_path: unsafe extern "C" fn(
        context: *mut c_void,
        request_id: u64,
        suggested_path: *const c_char,
        suggested_path_length: usize,
    ),
    pub download_finished: unsafe extern "C" fn(
        context: *mut c_void,
        name: *const c_char,
        name_length: usize,
        path: *const c_char,
        path_length: usize,
    ),
    pub error:
        unsafe extern "C" fn(context: *mut c_void, message: *const c_char, message_length: usize),
    pub appearance_settings_changed:
        unsafe extern "C" fn(context: *mut c_void, settings: *const ZbAppearanceSettings),
    pub dialog: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        kind: u32,
        message: ZbString,
        default_text: ZbString,
    ),
    pub file_picker: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        allow_multiple: bool,
        accept: *const ZbString,
        accept_count: usize,
    ),
    pub date_picker: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        r#type: ZbString,
        value: ZbString,
        minimum: ZbString,
        maximum: ZbString,
    ),
    pub color_picker: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, color: u32),
    pub suggestions: unsafe extern "C" fn(
        context: *mut c_void,
        query_id: u64,
        suggestions: *const ZbSuggestion,
        suggestion_count: usize,
        r#final: bool,
    ),
    pub top_sites: unsafe extern "C" fn(
        context: *mut c_void,
        request_id: u64,
        pages: *const ZbPage,
        page_count: usize,
    ),
    pub choose_extension_file: unsafe extern "C" fn(context: *mut c_void),
    pub extension_prompt:
        unsafe extern "C" fn(context: *mut c_void, prompt: *const ZbExtensionPrompt),
    pub notice: unsafe extern "C" fn(context: *mut c_void, title: ZbString, text: ZbString),
    pub tab_settings_changed:
        unsafe extern "C" fn(context: *mut c_void, settings: *const ZbTabSettings),
    pub swipe_available:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, gesture: u64, back: bool),
    pub find_result: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        current_match: u64,
        match_count: i64,
    ),
    pub script_result: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        request_id: u64,
        text: *const c_char,
        text_length: usize,
    ),
    pub tab_preview: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
    ),
    pub download_changed: unsafe extern "C" fn(context: *mut c_void, download: *const ZbDownload),
    pub extension_actions_changed: unsafe extern "C" fn(
        context: *mut c_void,
        window: ZbWindowId,
        actions: *const ZbExtensionAction,
        action_count: usize,
        has_extensions: bool,
    ),
    pub extension_popup: unsafe extern "C" fn(
        context: *mut c_void,
        event: u32,
        popup_tab: ZbTabId,
        owner_tab: ZbTabId,
        extension_id: ZbString,
        width: u32,
        height: u32,
    ),
    pub download_removed: unsafe extern "C" fn(context: *mut c_void, id: u64),
    pub permission_prompt:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, prompt: *const ZbPermissionPrompt),
    pub permission_prompt_cancelled:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, request_id: u64),
    pub input_method_state:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, state: *const ZbInputMethodState),
    pub zoom_changed: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, zoom_level: f64),
    pub validation_message: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        x: i32,
        y: i32,
        message: *const c_char,
        message_length: usize,
    ),
    pub tooltip_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        x: i32,
        y: i32,
        text: *const c_char,
        text_length: usize,
    ),
    pub tab_indicators_changed:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, indicators: u32, muted: bool),
    pub external_url_confirmation: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        request_id: u64,
        url: ZbString,
        initiator: ZbString,
        application: ZbString,
    ),
    pub paste_confirmation:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, request_id: u64, x: i32, y: i32),
    pub paste_confirmation_cancelled:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, request_id: u64),
    pub devtools_changed: unsafe extern "C" fn(context: *mut c_void, enabled: bool, port: u16),
    pub passkey_prompt:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, prompt: *const ZbPasskeyPrompt),
    pub passkey_phone_state: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, state: u32),
    pub passkey_prompt_dismissed: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId),
    pub site_settings:
        unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId, settings: *const ZbSiteSettings),
    pub screenshot: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        request_id: u64,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
    ),
    pub tab_discarded: unsafe extern "C" fn(context: *mut c_void, tab: ZbTabId),
    pub open_downloaded_file:
        unsafe extern "C" fn(context: *mut c_void, path: ZbString, reveal: bool),
    pub read_clipboard: unsafe extern "C" fn(context: *mut c_void, request_id: u64),
    pub write_clipboard:
        unsafe extern "C" fn(context: *mut c_void, data: *const u8, length: usize, is_png: bool),
    pub image_cursor_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: ZbTabId,
        width: u32,
        height: u32,
        bgra: *const u8,
        hotspot_x: i32,
        hotspot_y: i32,
    ),
    pub window_request: unsafe extern "C" fn(context: *mut c_void, request: *const ZbWindowRequest),
}

pub const ZB_PASSKEY_STEP_CHOICE: u32 = 0;
pub const ZB_PASSKEY_STEP_SECURITY_KEY: u32 = 1;
pub const ZB_PASSKEY_STEP_PIN: u32 = 2;
pub const ZB_PASSKEY_STEP_MESSAGE: u32 = 3;

pub const ZB_PASSKEY_CHOICE_ACCOUNT: u32 = 0;
pub const ZB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY: u32 = 1;
pub const ZB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL: u32 = 2;
pub const ZB_PASSKEY_CHOICE_AUTHENTICATOR: u32 = 3;
pub const ZB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN: u32 = 4;
pub const ZB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE: u32 = 5;
pub const ZB_PASSKEY_CHOICE_PASSKEYS_NOT_READ: u32 = 6;

pub const ZB_SECURITY_KEY_SIGN_IN: u32 = 0;
pub const ZB_SECURITY_KEY_CREATE_PASSKEY: u32 = 1;

pub const ZB_PIN_SECURITY_KEY_REQUIRED: u32 = 0;
pub const ZB_PIN_SECURITY_KEY_WRONG: u32 = 1;
pub const ZB_PIN_NEW_BROWSER_PIN: u32 = 2;
pub const ZB_PIN_BROWSER_PIN_REQUIRED: u32 = 3;
pub const ZB_PIN_BROWSER_PIN_WRONG: u32 = 4;

pub const ZB_SHORTEST_BROWSER_PIN: usize = 6;

pub const ZB_PASSKEY_MESSAGE_SECURITY_KEY_HAS_NO_PASSKEY: u32 = 0;
pub const ZB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY: u32 = 1;
pub const ZB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED: u32 = 2;
pub const ZB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED: u32 = 3;
pub const ZB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY: u32 = 4;
pub const ZB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY: u32 = 5;
pub const ZB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED: u32 = 6;

pub const ZB_PHONE_SHOWS_QR_CODE: u32 = 0;
pub const ZB_PHONE_BLUETOOTH_IS_OFF: u32 = 1;
pub const ZB_PHONE_BLUETOOTH_IS_NOT_ALLOWED: u32 = 2;
pub const ZB_PHONE_NO_BLUETOOTH: u32 = 3;
pub const ZB_PHONE_CONNECTING: u32 = 4;
pub const ZB_PHONE_WAITING_FOR_USER: u32 = 5;

#[repr(C)]
pub struct ZbPasskeyPrompt {
    pub request_id: u64,
    pub step: u32,
    pub kind: u32,
    pub site: ZbString,
    pub options: *const ZbString,
    pub option_count: usize,
    pub qr_code: *const u8,
    pub qr_code_length: usize,
}

pub const ZB_TAB_INDICATOR_PLAYING_AUDIO: u32 = 1 << 0;
pub const ZB_TAB_INDICATOR_USING_LOCATION: u32 = 1 << 1;
pub const ZB_TAB_INDICATOR_USING_MICROPHONE: u32 = 1 << 2;
pub const ZB_TAB_INDICATOR_USING_CAMERA: u32 = 1 << 3;

#[repr(C)]
pub struct ZbInputMethodState {
    pub enabled: bool,
    pub sensitive: bool,
    pub has_caret: bool,
    pub caret_x: i32,
    pub caret_y: i32,
    pub caret_width: i32,
    pub caret_height: i32,
}

pub const ZB_PERMISSION_CAMERA: u32 = 0;
pub const ZB_PERMISSION_GEOLOCATION: u32 = 1;
pub const ZB_PERMISSION_MICROPHONE: u32 = 2;
pub const ZB_PERMISSION_NOTIFICATIONS: u32 = 3;

pub const ZB_PERMISSION_ALLOW_ALWAYS: u32 = 0;
pub const ZB_PERMISSION_ALLOW_ONCE: u32 = 1;
pub const ZB_PERMISSION_BLOCK: u32 = 2;
pub const ZB_PERMISSION_DISMISSED: u32 = 3;
pub const ZB_PERMISSION_IGNORED: u32 = 4;

#[repr(C)]
pub struct ZbPermissionDevice {
    pub id: ZbString,
    pub label: ZbString,
    pub is_default: bool,
}

#[repr(C)]
pub struct ZbPermissionPrompt {
    pub request_id: u64,
    pub permission: u32,
    pub requester: ZbString,
    pub system_denied_notice: bool,
    pub show_os_hint: bool,
    pub devices: *const ZbPermissionDevice,
    pub device_count: usize,
}

pub const ZB_AUTOPLAY_ALLOW: u32 = 0;
pub const ZB_AUTOPLAY_BLOCK_AUDIO: u32 = 1;
pub const ZB_AUTOPLAY_BLOCK: u32 = 2;

pub const ZB_PERMISSION_DECISION_ALLOW: u32 = 0;
pub const ZB_PERMISSION_DECISION_ALLOW_ONCE: u32 = 1;
pub const ZB_PERMISSION_DECISION_BLOCK: u32 = 2;
pub const ZB_PERMISSION_DECISION_ASK: u32 = 3;

#[repr(C)]
pub struct ZbSitePermission {
    pub permission: u32,
    pub decision: u32,
    pub one_time_grant_is_live: bool,
}

#[repr(C)]
pub struct ZbBlockedResource {
    pub host: ZbString,
    pub kind: ZbString,
}

#[repr(C)]
pub struct ZbSiteSettings {
    pub has_site: bool,
    pub host: ZbString,
    pub insecure: bool,
    pub autoplay: u32,
    pub default_autoplay: u32,
    pub autoplay_is_site_choice: bool,
    pub force_dark: bool,
    pub can_force_dark: bool,
    pub content_blocking: bool,
    pub can_toggle_content_blocking: bool,
    pub blocked_resources: *const ZbBlockedResource,
    pub blocked_resource_count: usize,
    pub permissions: *const ZbSitePermission,
    pub permission_count: usize,
    pub can_reset: bool,
}

pub const ZB_DOWNLOAD_IN_PROGRESS: u32 = 0;
pub const ZB_DOWNLOAD_PAUSED: u32 = 1;
pub const ZB_DOWNLOAD_COMPLETED: u32 = 2;
pub const ZB_DOWNLOAD_CANCELED: u32 = 3;
pub const ZB_DOWNLOAD_FAILED: u32 = 4;

pub const ZB_DOWNLOAD_PAUSE: u32 = 0;
pub const ZB_DOWNLOAD_RESUME: u32 = 1;
pub const ZB_DOWNLOAD_CANCEL: u32 = 2;
pub const ZB_DOWNLOAD_RETRY: u32 = 3;
pub const ZB_DOWNLOAD_REMOVE: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbDownload {
    pub id: u64,
    pub url: ZbString,
    pub path: ZbString,
    pub status: u32,
    pub downloaded_size: u64,
    pub total_size: i64,
    pub bytes_per_second: i64,
    pub error: ZbString,
    pub can_resume: bool,
    pub can_retry: bool,
    pub is_waiting_to_retry: bool,
    pub created_time: i64,
}

pub const ZB_EXTENSION_PROMPT_INSTALL: u32 = 0;
pub const ZB_EXTENSION_PROMPT_PERMISSIONS: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbPromptLine {
    pub is_heading: bool,
    pub text: ZbString,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbExtensionPrompt {
    pub kind: u32,
    pub request_id: u64,
    pub title: ZbString,
    pub subtitle: ZbString,
    pub intro: ZbString,
    pub lines: *const ZbPromptLine,
    pub line_count: usize,
    pub notice: ZbString,
    pub accept_label: ZbString,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbPage {
    pub url: ZbString,
    pub title: ZbString,
    pub favicon_png: *const u8,
    pub favicon_png_length: usize,
}

pub const ZB_SUGGESTION_URL: u32 = 0;
pub const ZB_SUGGESTION_BROWSER_PAGE: u32 = 1;
pub const ZB_SUGGESTION_HISTORY: u32 = 2;
pub const ZB_SUGGESTION_BOOKMARK: u32 = 3;
pub const ZB_SUGGESTION_SEARCH: u32 = 4;
pub const ZB_SUGGESTION_CHOOSE_SEARCH_ENGINE: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbSuggestion {
    pub kind: u32,
    pub text: ZbString,
    pub display_text: ZbString,
    pub title: ZbString,
    pub subtitle: ZbString,
    pub can_be_inline_completed: bool,
}

pub const ZB_DIALOG_ALERT: u32 = 0;
pub const ZB_DIALOG_CONFIRM: u32 = 1;
pub const ZB_DIALOG_PROMPT: u32 = 2;
pub const ZB_DIALOG_BEFORE_UNLOAD: u32 = 3;

pub const ZB_THEME_PREFERENCE_SYSTEM: u32 = 0;
pub const ZB_THEME_PREFERENCE_LIGHT: u32 = 1;
pub const ZB_THEME_PREFERENCE_DARK: u32 = 2;

pub const ZB_SHOW_BOOKMARKS_BAR_ALWAYS: u32 = 0;
pub const ZB_SHOW_BOOKMARKS_BAR_NEVER: u32 = 1;
pub const ZB_SHOW_BOOKMARKS_BAR_ON_HOVER: u32 = 2;
pub const ZB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbAppearanceSettings {
    pub interface_theme: u32,
    pub website_color_scheme: u32,
    pub color_theme: ZbString,
    pub show_bookmarks_bar: u32,
    pub show_home_button: bool,
}

pub const ZB_HORIZONTAL_TAB_WIDTH_SMALL: u32 = 0;
pub const ZB_HORIZONTAL_TAB_WIDTH_MEDIUM: u32 = 1;
pub const ZB_HORIZONTAL_TAB_WIDTH_LARGE: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ZbTabSettings {
    pub horizontal_tab_width: u32,
    pub vertical_tabs: bool,
    pub vertical_tabs_expanded: bool,
    pub vertical_tabs_expand_on_hover: bool,
    pub vertical_tabs_on_right: bool,
    pub everything_in_sidebar: bool,
    pub vertical_tabs_width: u32,
    pub restore_previous_session: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ZbConfig {
    pub ladybird_app_directory: *const c_char,
    pub profile_directory: *const c_char,
    pub extra_arguments: *const *const c_char,
    pub extra_argument_count: usize,
}

unsafe extern "C" {
    pub fn zb_engine_run(config: *const ZbConfig, callbacks: *const ZbCallbacks) -> c_int;
    pub safe fn zb_engine_quit();
    pub safe fn zb_allocate_tab_id() -> ZbTabId;

    pub safe fn zb_window_open(window: ZbWindowId, is_private: bool);
    pub safe fn zb_window_close(window: ZbWindowId);
    pub safe fn zb_window_set_focused(window: ZbWindowId);
    pub safe fn zb_window_set_display(
        window: ZbWindowId,
        has_display_id: bool,
        display_id: u64,
        refresh_rate: f64,
    );
    pub safe fn zb_window_begin_synchronized_resize(window: ZbWindowId, pane: u32) -> u64;
    pub safe fn zb_window_await_synchronized_resize_frame(
        window: ZbWindowId,
        pane: u32,
        token: u64,
        width: u32,
        height: u32,
        timeout_ms: u32,
    ) -> bool;
    pub safe fn zb_window_commit_synchronized_resize(
        window: ZbWindowId,
        pane: u32,
        token: u64,
        timeout_ms: u32,
    );

    pub fn zb_tab_create(
        tab: ZbTabId,
        window: ZbWindowId,
        text: *const c_char,
        text_length: usize,
        width: u32,
        height: u32,
        device_pixel_ratio: f64,
        active: bool,
    );
    pub fn zb_window_report(window: ZbWindowId, report: *const ZbWindowReport);
    pub fn zb_window_request_done(
        request_id: u64,
        error: *const c_char,
        error_length: usize,
        new_window: ZbWindowId,
    );
    pub safe fn zb_tab_move_to_window(tab: ZbTabId, window: ZbWindowId);
    pub safe fn zb_tab_close(tab: ZbTabId, keep_history: bool);
    pub safe fn zb_tab_set_history_key(tab: ZbTabId, key: u64);
    pub fn zb_engine_keep_tab_histories(keys: *const u64, key_count: usize);
    pub safe fn zb_tab_restore_closed_history(closed_tab: ZbTabId, tab: ZbTabId);
    pub safe fn zb_tab_forget_closed_history(tab: ZbTabId);
    pub safe fn zb_tab_set_active(tab: ZbTabId, active: bool);
    pub safe fn zb_tab_set_pinned(tab: ZbTabId, pinned: bool);
    pub safe fn zb_tab_unload(tab: ZbTabId);
    pub safe fn zb_tab_set_focused(tab: ZbTabId, focused: bool);
    pub safe fn zb_engine_set_split_tab(window: ZbWindowId, tab: ZbTabId);
    pub safe fn zb_tab_request_preview(tab: ZbTabId);
    pub safe fn zb_tab_take_screenshot(tab: ZbTabId, request_id: u64, full_page: bool);
    pub unsafe fn zb_tab_click_extension_action(
        tab: ZbTabId,
        extension_id: *const c_char,
        extension_id_length: usize,
    );
    pub unsafe fn zb_tab_open_extension_options(
        tab: ZbTabId,
        extension_id: *const c_char,
        extension_id_length: usize,
    );
    pub unsafe fn zb_engine_set_extension_pinned(
        extension_id: *const c_char,
        extension_id_length: usize,
        pinned: bool,
    );
    pub safe fn zb_engine_extension_popup_shown(popup_tab: ZbTabId);
    pub safe fn zb_engine_close_extension_popup(owner_tab: ZbTabId);
    pub safe fn zb_engine_send_extension_actions();
    pub safe fn zb_tab_resize(tab: ZbTabId, width: u32, height: u32, device_pixel_ratio: f64);
    pub fn zb_tab_load(
        tab: ZbTabId,
        text: *const c_char,
        text_length: usize,
        from_location_bar: bool,
    );
    pub safe fn zb_tab_go_back(tab: ZbTabId);
    pub safe fn zb_tab_go_forward(tab: ZbTabId);
    pub safe fn zb_tab_reload(tab: ZbTabId);
    pub safe fn zb_tab_stop(tab: ZbTabId);
    pub fn zb_tab_answer_passkey_prompt(
        tab: ZbTabId,
        request_id: u64,
        answered: bool,
        choice: u32,
        pin: *const c_char,
        pin_length: usize,
    );
    pub safe fn zb_tab_view_source(tab: ZbTabId);
    pub safe fn zb_engine_open_devtools();
    pub safe fn zb_engine_close_devtools();
    pub safe fn zb_tab_set_muted(tab: ZbTabId, muted: bool);
    pub safe fn zb_tab_watch_site_settings(tab: ZbTabId, watch: bool);
    pub safe fn zb_tab_set_site_autoplay(tab: ZbTabId, has_policy: bool, policy: u32);
    pub safe fn zb_tab_set_site_force_dark(tab: ZbTabId, enabled: bool);
    pub safe fn zb_tab_set_site_content_blocking(tab: ZbTabId, enabled: bool);
    pub safe fn zb_tab_set_site_permission(tab: ZbTabId, permission: u32, decision: u32);
    pub safe fn zb_tab_reset_site_settings(tab: ZbTabId);
    pub safe fn zb_tab_answer_external_url(tab: ZbTabId, request_id: u64, accepted: bool);
    pub safe fn zb_tab_answer_paste(tab: ZbTabId, request_id: u64, accepted: bool);
    pub safe fn zb_tab_zoom(tab: ZbTabId, zoom: u32);
    pub safe fn zb_tab_edit(tab: ZbTabId, command: u32);
    pub fn zb_tab_mouse_event(tab: ZbTabId, event: *const ZbMouseEvent);
    pub safe fn zb_tab_pinch_event(
        tab: ZbTabId,
        x: f32,
        y: f32,
        scale_delta: f64,
        modifiers: u32,
        continues_gesture: bool,
    );
    pub fn zb_tab_key_event(tab: ZbTabId, event: *const ZbKeyEvent);
    pub safe fn zb_tab_context_menu_action(tab: ZbTabId, action: u32, argument: u32);
    pub safe fn zb_tab_click_extension_menu_item(tab: ZbTabId, item_id: u64, modifiers: u32);
    pub safe fn zb_tab_select_dropdown_closed(
        tab: ZbTabId,
        request_id: u64,
        has_item: bool,
        item_id: u32,
    );
    pub fn zb_engine_save_path_chosen(request_id: u64, path: *const c_char, path_length: usize);
    pub fn zb_engine_clipboard_read(request_id: u64, text: *const c_char, text_length: usize);
    pub fn zb_tab_dialog_closed(
        tab: ZbTabId,
        accepted: bool,
        text: *const c_char,
        text_length: usize,
    );
    pub fn zb_tab_set_marked_text(tab: ZbTabId, text: *const c_char, text_length: usize);
    pub fn zb_tab_commit_text(tab: ZbTabId, text: *const c_char, text_length: usize);
    pub safe fn zb_tab_unmark_text(tab: ZbTabId);
    pub safe fn zb_tab_permission_prompt_shown(tab: ZbTabId, request_id: u64);
    pub fn zb_tab_answer_permission_prompt(
        tab: ZbTabId,
        request_id: u64,
        outcome: u32,
        device_id: *const c_char,
        device_id_length: usize,
        open_system_settings: bool,
    );
    pub fn zb_tab_file_picker_closed(tab: ZbTabId, paths: *const ZbString, path_count: usize);
    pub fn zb_tab_date_picker_closed(
        tab: ZbTabId,
        has_value: bool,
        value: *const c_char,
        value_length: usize,
    );
    pub safe fn zb_tab_color_picker_update(tab: ZbTabId, has_color: bool, color: u32, closed: bool);
    pub fn zb_engine_query_suggestions(query_id: u64, text: *const c_char, text_length: usize);
    pub safe fn zb_engine_cancel_suggestions();
    pub safe fn zb_engine_query_top_sites(request_id: u64, limit: usize);
    pub fn zb_engine_install_extension(path: *const c_char, path_length: usize);
    pub safe fn zb_engine_answer_extension_prompt(kind: u32, request_id: u64, accepted: bool);
    pub safe fn zb_engine_set_system_appearance(dark: bool);
    pub safe fn zb_engine_set_show_bookmarks_bar(show: u32);
    pub safe fn zb_engine_download_action(id: u64, action: u32);
    pub safe fn zb_engine_send_downloads();
    pub unsafe fn zb_tab_find(
        tab: ZbTabId,
        text: *const c_char,
        text_length: usize,
        case_sensitive: bool,
    );
    pub safe fn zb_tab_find_next(tab: ZbTabId);
    pub safe fn zb_tab_find_previous(tab: ZbTabId);
    pub safe fn zb_tab_find_end(tab: ZbTabId);
    pub unsafe fn zb_tab_evaluate(
        tab: ZbTabId,
        request_id: u64,
        script: *const c_char,
        script_length: usize,
    );
    pub unsafe fn zb_engine_set_tab_settings(settings: *const ZbTabSettings);
    pub safe fn zb_system_accent_color() -> u32;
}
