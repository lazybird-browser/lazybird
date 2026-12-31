//! The declarations of `bridge/lazybird_bridge.h`, written by hand. The header documents each item. The declarations
//! must match the header exactly: the order and the types of every struct field and function parameter.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

/// The directory of the Ladybird build that the bridge was built with that holds Ladybird's executable: the
/// `Contents/MacOS` directory of its Ladybird.app on macOS, and its `bin` directory elsewhere. Give it to the engine as
/// [`LbConfig::ladybird_app_directory`].
pub const LADYBIRD_APP_DIRECTORY: &str = env!("LAZYBIRD_LADYBIRD_APP_DIR");

pub type LbTabId = u64;
pub type LbWindowId = u64;

pub const LB_MOD_ALT: u32 = 1 << 0;
pub const LB_MOD_CTRL: u32 = 1 << 1;
pub const LB_MOD_SHIFT: u32 = 1 << 2;
pub const LB_MOD_SUPER: u32 = 1 << 3;

pub const LB_BUTTON_PRIMARY: u32 = 1 << 0;
pub const LB_BUTTON_SECONDARY: u32 = 1 << 1;
pub const LB_BUTTON_MIDDLE: u32 = 1 << 2;
pub const LB_BUTTON_BACKWARD: u32 = 1 << 3;
pub const LB_BUTTON_FORWARD: u32 = 1 << 4;

pub const LB_MOUSE_DOWN: u32 = 0;
pub const LB_MOUSE_UP: u32 = 1;
pub const LB_MOUSE_MOVE: u32 = 2;
pub const LB_MOUSE_LEAVE: u32 = 3;
pub const LB_MOUSE_WHEEL: u32 = 4;
pub const LB_MOUSE_CANCEL: u32 = 5;

pub const LB_DRAG_ENTER: u32 = 0;
pub const LB_DRAG_MOVE: u32 = 1;
pub const LB_DRAG_LEAVE: u32 = 2;
pub const LB_DRAG_DROP: u32 = 3;

pub const LB_KEY_DOWN: u32 = 0;
pub const LB_KEY_UP: u32 = 1;

pub const LB_CURSOR_ARROW: u32 = 0;
pub const LB_CURSOR_HAND: u32 = 1;
pub const LB_CURSOR_IBEAM: u32 = 2;
pub const LB_CURSOR_CROSSHAIR: u32 = 3;
pub const LB_CURSOR_RESIZE_HORIZONTAL: u32 = 4;
pub const LB_CURSOR_RESIZE_VERTICAL: u32 = 5;
pub const LB_CURSOR_RESIZE_DIAGONAL_TLBR: u32 = 6;
pub const LB_CURSOR_RESIZE_DIAGONAL_BLTR: u32 = 7;
pub const LB_CURSOR_RESIZE_COLUMN: u32 = 8;
pub const LB_CURSOR_RESIZE_ROW: u32 = 9;
pub const LB_CURSOR_OPEN_HAND: u32 = 10;
pub const LB_CURSOR_CLOSED_HAND: u32 = 11;
pub const LB_CURSOR_NOT_ALLOWED: u32 = 12;
pub const LB_CURSOR_HIDDEN: u32 = 13;
pub const LB_CURSOR_DRAG_COPY: u32 = 14;
pub const LB_CURSOR_DRAG_LINK: u32 = 15;
pub const LB_CURSOR_VERTICAL_IBEAM: u32 = 16;

pub const LB_ZOOM_IN: u32 = 0;
pub const LB_ZOOM_OUT: u32 = 1;
pub const LB_ZOOM_RESET: u32 = 2;

pub const LB_EDIT_CUT: u32 = 0;
pub const LB_EDIT_COPY: u32 = 1;
pub const LB_EDIT_PASTE: u32 = 2;
pub const LB_EDIT_SELECT_ALL: u32 = 3;
pub const LB_EDIT_UNDO: u32 = 4;
pub const LB_EDIT_REDO: u32 = 5;

pub const LB_MEDIA_KEY_PLAY_PAUSE: u32 = 0;
pub const LB_MEDIA_KEY_NEXT_TRACK: u32 = 1;
pub const LB_MEDIA_KEY_PREVIOUS_TRACK: u32 = 2;
pub const LB_MEDIA_KEY_STOP: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbString {
    pub characters: *const c_char,
    pub length: usize,
}

pub const LB_CONTEXT_MENU_PAGE: u32 = 0;
pub const LB_CONTEXT_MENU_LINK: u32 = 1;
pub const LB_CONTEXT_MENU_IMAGE: u32 = 2;
pub const LB_CONTEXT_MENU_MEDIA: u32 = 3;

pub const LB_UNLOAD_CHECK_KEPT: i64 = -1;
pub const LB_UNLOAD_CHECK_UNKNOWN: i64 = -2;

pub const LB_WINDOW_STATE_NORMAL: u32 = 0;
pub const LB_WINDOW_STATE_MINIMIZED: u32 = 1;
pub const LB_WINDOW_STATE_MAXIMIZED: u32 = 2;
pub const LB_WINDOW_STATE_FULLSCREEN: u32 = 3;

pub const LB_WINDOW_REQUEST_MOVE_TABS: u32 = 0;
pub const LB_WINDOW_REQUEST_ACTIVATE_TAB: u32 = 1;
pub const LB_WINDOW_REQUEST_SET_TAB_PINNED: u32 = 2;
pub const LB_WINDOW_REQUEST_OPEN_WINDOW: u32 = 3;
pub const LB_WINDOW_REQUEST_CHANGE_WINDOW: u32 = 4;
pub const LB_WINDOW_REQUEST_REMOVE_WINDOW: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbTabMove {
    pub tab: LbTabId,
    pub window: LbWindowId,
    pub index: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbWindowRequest {
    pub id: u64,
    pub kind: u32,
    pub moves: *const LbTabMove,
    pub move_count: usize,
    pub tab: LbTabId,
    pub window: LbWindowId,
    pub pinned: bool,
    pub urls: *const LbString,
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
    pub has_title_preface: bool,
    pub title_preface: LbString,
    pub allow_scripts_to_close: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbWindowReport {
    pub is_focused: bool,
    pub is_closing: bool,
    pub state: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub tabs: *const LbTabId,
    pub tab_count: usize,
    pub has_current_tab: bool,
    pub current_tab_index: u32,
    pub moved_tab: LbTabId,
    pub title_preface: LbString,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbContextMenu {
    pub kind: u32,
    pub x: f32,
    pub y: f32,
    pub is_editable: bool,
    pub has_selection: bool,
    pub selected_text: LbString,
    pub selected_url: LbString,
    pub search_label: LbString,
    pub misspelled_word: LbString,
    pub spelling_guesses: *const LbString,
    pub spelling_guess_count: usize,
    pub link_url: LbString,
    pub link_noun: LbString,
    pub source_url: LbString,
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
    pub extension_menu_id: u64,
    pub extension_items: *const LbExtensionMenuItem,
    pub extension_item_count: usize,
    pub overriding_extension: LbString,
    pub hides_browser_items: bool,
    pub look_up_text: LbString,
}

pub const LB_EXTENSION_MENU_OF_TAB: u32 = 0;
pub const LB_EXTENSION_MENU_OF_BUTTON: u32 = 1;
pub const LB_EXTENSION_MENU_OF_BOOKMARK: u32 = 2;
pub const LB_EXTENSION_MENU_OF_PAGE_ACTION: u32 = 3;
pub const LB_EXTENSION_MENU_OF_TOOLS: u32 = 4;

pub const LB_EXTENSION_BUTTON_ACTION: u32 = 0;
pub const LB_EXTENSION_BUTTON_PAGE_ACTION: u32 = 1;

pub const LB_EXTENSION_MENU_ITEM_NORMAL: u32 = 0;
pub const LB_EXTENSION_MENU_ITEM_CHECKBOX: u32 = 1;
pub const LB_EXTENSION_MENU_ITEM_RADIO: u32 = 2;
pub const LB_EXTENSION_MENU_ITEM_SEPARATOR: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbExtensionMenuItem {
    pub extension_id: LbString,
    pub extension_name: LbString,
    pub id: u64,
    pub has_parent: bool,
    pub parent_id: u64,
    pub r#type: u32,
    pub title: LbString,
    pub enabled: bool,
    pub checked: bool,
    pub icon_png: *const u8,
    pub icon_png_length: usize,
}

pub const LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_TAB: u32 = 0;
pub const LB_CONTEXT_MENU_COPY_LINK: u32 = 1;
pub const LB_CONTEXT_MENU_DOWNLOAD_LINK: u32 = 2;
pub const LB_CONTEXT_MENU_SAVE_LINK_AS: u32 = 3;
pub const LB_CONTEXT_MENU_OPEN_SOURCE_IN_NEW_TAB: u32 = 4;
pub const LB_CONTEXT_MENU_OPEN_SOURCE: u32 = 5;
pub const LB_CONTEXT_MENU_COPY_SOURCE_URL: u32 = 6;
pub const LB_CONTEXT_MENU_SAVE_SOURCE_AS: u32 = 7;
pub const LB_CONTEXT_MENU_COPY_IMAGE: u32 = 8;
pub const LB_CONTEXT_MENU_OPEN_SELECTED_URL_IN_NEW_TAB: u32 = 9;
pub const LB_CONTEXT_MENU_SEARCH_SELECTION: u32 = 10;
pub const LB_CONTEXT_MENU_REPLACE_MISSPELLING: u32 = 11;
pub const LB_CONTEXT_MENU_IGNORE_SPELLING: u32 = 12;
pub const LB_CONTEXT_MENU_LEARN_SPELLING: u32 = 13;
pub const LB_CONTEXT_MENU_MEDIA_TOGGLE_PLAY: u32 = 14;
pub const LB_CONTEXT_MENU_MEDIA_TOGGLE_MUTE: u32 = 15;
pub const LB_CONTEXT_MENU_MEDIA_TOGGLE_CONTROLS: u32 = 16;
pub const LB_CONTEXT_MENU_MEDIA_TOGGLE_LOOP: u32 = 17;
pub const LB_CONTEXT_MENU_MEDIA_TOGGLE_PICTURE_IN_PICTURE: u32 = 18;
pub const LB_CONTEXT_MENU_MEDIA_TOGGLE_FULLSCREEN: u32 = 19;
pub const LB_CONTEXT_MENU_INSPECT_ELEMENT: u32 = 20;
pub const LB_CONTEXT_MENU_COPY_LINK_TO_HIGHLIGHT: u32 = 21;
pub const LB_CONTEXT_MENU_MEDIA_SET_PLAYBACK_RATE: u32 = 22;
pub const LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_WINDOW: u32 = 23;
pub const LB_CONTEXT_MENU_OPEN_LINK_IN_PRIVATE_WINDOW: u32 = 24;
pub const LB_CONTEXT_MENU_LOOK_UP: u32 = 25;

pub const LB_SELECT_ITEM_OPTION: u32 = 0;
pub const LB_SELECT_ITEM_GROUP: u32 = 1;
pub const LB_SELECT_ITEM_SEPARATOR: u32 = 2;
pub const LB_SELECT_ITEM_SUGGESTION: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbSelectItem {
    pub kind: u32,
    pub id: u32,
    pub selected: bool,
    pub disabled: bool,
    pub in_group: bool,
    pub label: LbString,
    pub value: LbString,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LbMouseEvent {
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
    pub has_locked_movement: bool,
    pub locked_movement_x: f32,
    pub locked_movement_y: f32,
}

pub const LB_PANE_MAIN: u32 = 0;
pub const LB_PANE_SPLIT: u32 = 1;
pub const LB_PANE_EXTENSION_POPUP: u32 = 2;
pub const LB_PANE_EXTENSION_SIDEBAR: u32 = 3;

pub const LB_EXTENSION_POPUP_OPEN: u32 = 0;
pub const LB_EXTENSION_POPUP_RESIZE: u32 = 1;
pub const LB_EXTENSION_POPUP_CLOSE: u32 = 2;

pub const LB_PICTURE_IN_PICTURE_OPEN: u32 = 0;
pub const LB_PICTURE_IN_PICTURE_RESIZE: u32 = 1;
pub const LB_PICTURE_IN_PICTURE_REMOTE_LAYER: u32 = 2;
pub const LB_PICTURE_IN_PICTURE_BACK_TO_TAB: u32 = 3;
pub const LB_PICTURE_IN_PICTURE_PRESS_HANDLED: u32 = 4;
pub const LB_PICTURE_IN_PICTURE_CLOSE: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbPictureInPicture {
    pub event: u32,
    pub tab: LbTabId,
    pub owner_tab: LbTabId,
    pub width: u32,
    pub height: u32,
    pub minimum_width: u32,
    pub minimum_height: u32,
    pub maximum_width: u32,
    pub maximum_height: u32,
    pub context_id: u32,
    pub page_claimed_press: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbExtensionAction {
    pub id: LbString,
    pub has_button: bool,
    pub button: u32,
    pub name: LbString,
    pub title: LbString,
    pub badge_text: LbString,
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

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbExtensionSidebarChoice {
    pub id: LbString,
    pub name: LbString,
}

pub const LB_WHEEL_PHASE_NONE: u32 = 0;
pub const LB_WHEEL_PHASE_ONGOING: u32 = 1;
pub const LB_WHEEL_PHASE_MOMENTUM: u32 = 2;
pub const LB_WHEEL_PHASE_ENDED: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbKeyEvent {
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
pub struct LbCallbacks {
    pub context: *mut c_void,
    pub ready: unsafe extern "C" fn(
        context: *mut c_void,
        ok: bool,
        error: *const c_char,
        error_length: usize,
    ),
    pub tab_opened: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        opener: LbTabId,
        window: LbWindowId,
        activate: bool,
        is_private: bool,
    ),
    pub tab_closed: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId),
    pub title_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        title: *const c_char,
        title_length: usize,
    ),
    pub url_changed:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, address: *const LbPageAddress),
    pub loading_changed: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, is_loading: bool),
    pub navigation_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        can_go_back: bool,
        can_go_forward: bool,
    ),
    pub frame: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
        opaque: bool,
        device_pixel_ratio: f64,
    ),
    pub favicon_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
    ),
    pub cursor_changed: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, cursor: u32),
    pub link_hovered: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        url: *const c_char,
        url_length: usize,
    ),
    pub remote_layer_changed:
        unsafe extern "C" fn(context: *mut c_void, window: LbWindowId, pane: u32, context_id: u32),
    pub context_menu:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, menu: *const LbContextMenu),
    pub select_dropdown: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        request_id: u64,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        items: *const LbSelectItem,
        item_count: usize,
    ),
    pub select_dropdown_closed: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId),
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
        unsafe extern "C" fn(context: *mut c_void, settings: *const LbAppearanceSettings),
    pub dialog: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        kind: u32,
        frame_origin: LbString,
        message: LbString,
        default_text: LbString,
    ),
    pub file_picker: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        allow_multiple: bool,
        accept: *const LbString,
        accept_count: usize,
    ),
    pub date_picker: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        r#type: LbString,
        value: LbString,
        minimum: LbString,
        maximum: LbString,
    ),
    pub color_picker:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, picker_id: u64, color: u32),
    pub suggestions: unsafe extern "C" fn(
        context: *mut c_void,
        query_id: u64,
        suggestions: *const LbSuggestion,
        suggestion_count: usize,
        r#final: bool,
    ),
    pub top_sites: unsafe extern "C" fn(
        context: *mut c_void,
        request_id: u64,
        pages: *const LbPage,
        page_count: usize,
    ),
    pub choose_extension_file: unsafe extern "C" fn(context: *mut c_void),
    pub extension_prompt:
        unsafe extern "C" fn(context: *mut c_void, prompt: *const LbExtensionPrompt),
    pub notice: unsafe extern "C" fn(context: *mut c_void, title: LbString, text: LbString),
    pub tab_settings_changed:
        unsafe extern "C" fn(context: *mut c_void, settings: *const LbTabSettings),
    pub swipe_available:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, gesture: u64, back: bool),
    pub find_result: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        current_match: u64,
        match_count: i64,
    ),
    pub script_result: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        request_id: u64,
        text: *const c_char,
        text_length: usize,
    ),
    pub tab_preview: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
    ),
    pub download_changed: unsafe extern "C" fn(context: *mut c_void, download: *const LbDownload),
    pub extension_actions_changed: unsafe extern "C" fn(
        context: *mut c_void,
        window: LbWindowId,
        actions: *const LbExtensionAction,
        action_count: usize,
        has_extensions: bool,
    ),
    pub extension_popup: unsafe extern "C" fn(
        context: *mut c_void,
        event: u32,
        popup_tab: LbTabId,
        owner_tab: LbTabId,
        extension_id: LbString,
        width: u32,
        height: u32,
    ),
    pub download_removed: unsafe extern "C" fn(context: *mut c_void, id: u64),
    pub permission_prompt:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, prompt: *const LbPermissionPrompt),
    pub permission_prompt_cancelled:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, request_id: u64),
    pub input_method_state:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, state: *const LbInputMethodState),
    pub zoom_changed: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, zoom_level: f64),
    pub validation_message: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        x: i32,
        y: i32,
        message: *const c_char,
        message_length: usize,
    ),
    pub tooltip_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        x: i32,
        y: i32,
        text: *const c_char,
        text_length: usize,
    ),
    pub tab_indicators_changed:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, indicators: u32, muted: bool),
    pub external_url_confirmation: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        request_id: u64,
        url: LbString,
        initiator: LbString,
        application: LbString,
    ),
    pub paste_confirmation:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, request_id: u64, x: i32, y: i32),
    pub paste_confirmation_cancelled:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, request_id: u64),
    pub devtools_changed: unsafe extern "C" fn(context: *mut c_void, enabled: bool, port: u16),
    pub passkey_prompt:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, prompt: *const LbPasskeyPrompt),
    pub passkey_phone_state: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, state: u32),
    pub passkey_prompt_dismissed: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId),
    pub site_settings:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, settings: *const LbSiteSettings),
    pub screenshot: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        request_id: u64,
        width: u32,
        height: u32,
        stride: usize,
        bgra: *const u8,
    ),
    pub tab_discarded: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId),
    pub open_downloaded_file:
        unsafe extern "C" fn(context: *mut c_void, path: LbString, reveal: bool),
    pub read_clipboard: unsafe extern "C" fn(context: *mut c_void, request_id: u64),
    pub write_clipboard: unsafe extern "C" fn(
        context: *mut c_void,
        data: *const u8,
        length: usize,
        is_png: bool,
        web_custom_data: *const u8,
        web_custom_data_length: usize,
    ),
    pub image_cursor_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        width: u32,
        height: u32,
        bgra: *const u8,
        hotspot_x: i32,
        hotspot_y: i32,
    ),
    pub window_request: unsafe extern "C" fn(context: *mut c_void, request: *const LbWindowRequest),
    pub page_background_changed:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, color: u32),
    pub picture_in_picture:
        unsafe extern "C" fn(context: *mut c_void, update: *const LbPictureInPicture),
    pub session_history: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        back: bool,
        entries: *const LbSessionHistoryEntry,
        entry_count: usize,
    ),
    pub show_tab: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId),
    pub display_sharing_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        displays: *const LbSharedDisplay,
        display_count: usize,
    ),
    pub new_tab_page_changed: unsafe extern "C" fn(context: *mut c_void, url: LbString),
    pub activate_tab: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId),
    pub authentication: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        request_id: u64,
        origin: LbString,
        other_site: bool,
        not_private: bool,
    ),
    pub authentication_cancelled:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, request_id: u64),
    pub dictionary_lookup:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, lookup: *const LbDictionaryLookup),
    pub pointer_lock_changed:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, locked: bool, host: LbString),
    pub extension_sidebar_opened: unsafe extern "C" fn(
        context: *mut c_void,
        window: LbWindowId,
        sidebar_tab: LbTabId,
        extension_id: LbString,
        name: LbString,
    ),
    pub extension_sidebar_visibility:
        unsafe extern "C" fn(context: *mut c_void, sidebar_tab: LbTabId, visible: bool),
    pub extension_sidebar_closed: unsafe extern "C" fn(context: *mut c_void, sidebar_tab: LbTabId),
    pub extension_sidebars_changed: unsafe extern "C" fn(
        context: *mut c_void,
        window: LbWindowId,
        choices: *const LbExtensionSidebarChoice,
        choice_count: usize,
    ),
    pub accessibility_tree: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        whole_tree: bool,
        root_id: i64,
        nodes: *const LbAccessibilityNode,
        node_count: usize,
        removed_ids: *const i64,
        removed_count: usize,
    ),
    pub accessibility_focus: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, node_id: i64),
    pub accessibility_announcement:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, text: LbString, assertive: bool),
    pub welcome_settings_changed:
        unsafe extern "C" fn(context: *mut c_void, settings: *const LbWelcomeSettings),
    pub page_crash_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        crashed: bool,
        out_of_memory: bool,
    ),
    pub bookmarks_changed: unsafe extern "C" fn(context: *mut c_void, items: LbString),
    pub bookmark_icon: unsafe extern "C" fn(
        context: *mut c_void,
        hash: LbString,
        png: *const u8,
        png_length: usize,
    ),
    pub bookmarks_page_message:
        unsafe extern "C" fn(context: *mut c_void, page_id: u64, name: LbString, data: LbString),
    pub question_withdrawn: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, kind: u32),
    pub close_answered: unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, may_close: bool),
    pub tab_successor_changed:
        unsafe extern "C" fn(context: *mut c_void, tab: LbTabId, successor: LbTabId),
    pub extension_menu_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        menu_id: u64,
        extension_id: LbString,
        items: *const LbExtensionMenuItem,
        item_count: usize,
    ),
    pub extension_permission_prompt_withdrawn:
        unsafe extern "C" fn(context: *mut c_void, request_id: u64),
    pub history_pages: unsafe extern "C" fn(context: *mut c_void, request_id: u64, pages: LbString),
    pub history_removed:
        unsafe extern "C" fn(context: *mut c_void, urls: LbString, cleared: bool, since: i64),
    pub site_details:
        unsafe extern "C" fn(context: *mut c_void, address: LbString, page: *const LbPage),
    pub reopen_closed_session:
        unsafe extern "C" fn(context: *mut c_void, request_id: u64, closed_session: u64),
    pub forget_closed_session: unsafe extern "C" fn(
        context: *mut c_void,
        request_id: u64,
        closed_session: u64,
        is_window: bool,
        window: LbWindowId,
    ),
    pub extension_colors_changed:
        unsafe extern "C" fn(context: *mut c_void, window: LbWindowId, colors: LbString),
    pub extension_keywords_changed: unsafe extern "C" fn(
        context: *mut c_void,
        keywords: *const LbExtensionKeyword,
        keyword_count: usize,
    ),
    pub extension_suggestions: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        extension_load: u64,
        query_id: u64,
        suggestions: *const LbExtensionSuggestion,
        suggestion_count: usize,
    ),
    pub extension_menu_icons_changed: unsafe extern "C" fn(
        context: *mut c_void,
        tab: LbTabId,
        menu_id: u64,
        items: *const LbExtensionMenuItem,
        item_count: usize,
    ),
}

pub const LB_ACCESSIBILITY_DISABLED: u32 = 1 << 0;
pub const LB_ACCESSIBILITY_SELECTED: u32 = 1 << 1;
pub const LB_ACCESSIBILITY_EDITABLE: u32 = 1 << 2;
pub const LB_ACCESSIBILITY_MULTI_LINE: u32 = 1 << 3;
pub const LB_ACCESSIBILITY_PASSWORD: u32 = 1 << 4;
pub const LB_ACCESSIBILITY_READ_ONLY: u32 = 1 << 5;
pub const LB_ACCESSIBILITY_REQUIRED: u32 = 1 << 6;
pub const LB_ACCESSIBILITY_INVALID: u32 = 1 << 7;
pub const LB_ACCESSIBILITY_MULTI_SELECTABLE: u32 = 1 << 8;
pub const LB_ACCESSIBILITY_VISITED: u32 = 1 << 9;
pub const LB_ACCESSIBILITY_HAS_CLICK_LISTENER: u32 = 1 << 10;

pub const LB_ACCESSIBILITY_TRISTATE_NOT_APPLICABLE: u8 = 0;
pub const LB_ACCESSIBILITY_TRISTATE_OFF: u8 = 1;
pub const LB_ACCESSIBILITY_TRISTATE_ON: u8 = 2;
pub const LB_ACCESSIBILITY_TRISTATE_MIXED: u8 = 3;

#[repr(C)]
pub struct LbAccessibilityNode {
    pub id: i64,
    pub parent_id: i64,
    pub child_ids: *const i64,
    pub child_count: usize,
    pub role: LbString,
    pub name: LbString,
    pub description: LbString,
    pub value: LbString,
    pub url: LbString,
    pub keybinding: LbString,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub states: u32,
    pub checked: u8,
    pub expanded: u8,
    pub pressed: u8,
    pub heading_level: i32,
    pub hierarchical_level: i32,
    pub has_numeric_value: bool,
    pub has_minimum_value: bool,
    pub has_maximum_value: bool,
    pub has_value_step: bool,
    pub numeric_value: f64,
    pub minimum_value: f64,
    pub maximum_value: f64,
    pub value_step: f64,
    pub table_row_count: i32,
    pub table_column_count: i32,
    pub table_row_index: i32,
    pub cell_column_index: i32,
    pub row_span: i32,
    pub column_span: i32,
}

pub const LB_ACCESSIBILITY_ACTION_PRESS: u32 = 0;
pub const LB_ACCESSIBILITY_ACTION_FOCUS: u32 = 1;
pub const LB_ACCESSIBILITY_ACTION_SCROLL_INTO_VIEW: u32 = 2;
pub const LB_ACCESSIBILITY_ACTION_SET_VALUE: u32 = 3;
pub const LB_ACCESSIBILITY_ACTION_SET_TEXT: u32 = 4;
pub const LB_ACCESSIBILITY_ACTION_REPLACE_SELECTED_TEXT: u32 = 5;
pub const LB_ACCESSIBILITY_ACTION_SET_TEXT_SELECTION: u32 = 6;

#[repr(C)]
pub struct LbDictionaryLookup {
    pub text: LbString,
    pub has_style: bool,
    pub font_family: LbString,
    pub weight: u16,
    pub italic: bool,
    pub point_size: f32,
    pub optical_size: f32,
    pub x: i32,
    pub y: i32,
}

pub const LB_PASSKEY_STEP_CHOICE: u32 = 0;
pub const LB_PASSKEY_STEP_SECURITY_KEY: u32 = 1;
pub const LB_PASSKEY_STEP_PIN: u32 = 2;
pub const LB_PASSKEY_STEP_MESSAGE: u32 = 3;

pub const LB_PASSKEY_CHOICE_ACCOUNT: u32 = 0;
pub const LB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY: u32 = 1;
pub const LB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL: u32 = 2;
pub const LB_PASSKEY_CHOICE_AUTHENTICATOR: u32 = 3;
pub const LB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN: u32 = 4;
pub const LB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE: u32 = 5;
pub const LB_PASSKEY_CHOICE_PASSKEYS_NOT_READ: u32 = 6;

pub const LB_SECURITY_KEY_SIGN_IN: u32 = 0;
pub const LB_SECURITY_KEY_CREATE_PASSKEY: u32 = 1;

pub const LB_PIN_SECURITY_KEY_REQUIRED: u32 = 0;
pub const LB_PIN_SECURITY_KEY_WRONG: u32 = 1;
pub const LB_PIN_NEW_BROWSER_PIN: u32 = 2;
pub const LB_PIN_BROWSER_PIN_REQUIRED: u32 = 3;
pub const LB_PIN_BROWSER_PIN_WRONG: u32 = 4;

pub const LB_SHORTEST_BROWSER_PIN: usize = 6;

pub const LB_PASSKEY_MESSAGE_SECURITY_KEY_HAS_NO_PASSKEY: u32 = 0;
pub const LB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY: u32 = 1;
pub const LB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED: u32 = 2;
pub const LB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED: u32 = 3;
pub const LB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY: u32 = 4;
pub const LB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY: u32 = 5;
pub const LB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED: u32 = 6;

pub const LB_PHONE_SHOWS_QR_CODE: u32 = 0;
pub const LB_PHONE_BLUETOOTH_IS_OFF: u32 = 1;
pub const LB_PHONE_BLUETOOTH_IS_NOT_ALLOWED: u32 = 2;
pub const LB_PHONE_NO_BLUETOOTH: u32 = 3;
pub const LB_PHONE_CONNECTING: u32 = 4;
pub const LB_PHONE_WAITING_FOR_USER: u32 = 5;

#[repr(C)]
pub struct LbPasskeyPrompt {
    pub request_id: u64,
    pub step: u32,
    pub kind: u32,
    pub site: LbString,
    pub options: *const LbString,
    pub option_count: usize,
    pub qr_code: *const u8,
    pub qr_code_length: usize,
}

pub const LB_TAB_INDICATOR_PLAYING_AUDIO: u32 = 1 << 0;
pub const LB_TAB_INDICATOR_USING_LOCATION: u32 = 1 << 1;
pub const LB_TAB_INDICATOR_USING_MICROPHONE: u32 = 1 << 2;
pub const LB_TAB_INDICATOR_USING_CAMERA: u32 = 1 << 3;
pub const LB_TAB_INDICATOR_SHARING_DISPLAY: u32 = 1 << 4;

pub const LB_SHARED_DISPLAY_SCREEN: u32 = 0;
pub const LB_SHARED_DISPLAY_WINDOW: u32 = 1;

#[repr(C)]
pub struct LbSharedDisplay {
    pub kind: u32,
    pub label: LbString,
}

#[repr(C)]
pub struct LbInputMethodState {
    pub enabled: bool,
    pub sensitive: bool,
    pub has_caret: bool,
    pub caret_x: i32,
    pub caret_y: i32,
    pub caret_width: i32,
    pub caret_height: i32,
}

pub const LB_PERMISSION_CAMERA: u32 = 0;
pub const LB_PERMISSION_GEOLOCATION: u32 = 1;
pub const LB_PERMISSION_MICROPHONE: u32 = 2;
pub const LB_PERMISSION_NOTIFICATIONS: u32 = 3;

pub const LB_PERMISSION_ALLOW_ALWAYS: u32 = 0;
pub const LB_PERMISSION_ALLOW_ONCE: u32 = 1;
pub const LB_PERMISSION_BLOCK: u32 = 2;
pub const LB_PERMISSION_DISMISSED: u32 = 3;
pub const LB_PERMISSION_IGNORED: u32 = 4;

#[repr(C)]
pub struct LbPermissionDevice {
    pub id: LbString,
    pub label: LbString,
    pub is_default: bool,
}

#[repr(C)]
pub struct LbPermissionPrompt {
    pub request_id: u64,
    pub permission: u32,
    pub requester: LbString,
    pub system_denied_notice: bool,
    pub show_os_hint: bool,
    pub devices: *const LbPermissionDevice,
    pub device_count: usize,
}

pub const LB_AUTOPLAY_ALLOW: u32 = 0;
pub const LB_AUTOPLAY_BLOCK_AUDIO: u32 = 1;
pub const LB_AUTOPLAY_BLOCK: u32 = 2;

pub const LB_PERMISSION_DECISION_ALLOW: u32 = 0;
pub const LB_PERMISSION_DECISION_ALLOW_ONCE: u32 = 1;
pub const LB_PERMISSION_DECISION_BLOCK: u32 = 2;
pub const LB_PERMISSION_DECISION_ASK: u32 = 3;

#[repr(C)]
pub struct LbSitePermission {
    pub permission: u32,
    pub decision: u32,
    pub one_time_grant_is_live: bool,
}

#[repr(C)]
pub struct LbBlockedResource {
    pub host: LbString,
    pub kind: LbString,
}

#[repr(C)]
pub struct LbSiteSettings {
    pub has_site: bool,
    pub host: LbString,
    pub origin: LbString,
    pub insecure: bool,
    pub autoplay: u32,
    pub default_autoplay: u32,
    pub autoplay_is_site_choice: bool,
    pub force_dark: bool,
    pub can_force_dark: bool,
    pub content_blocking: bool,
    pub can_toggle_content_blocking: bool,
    pub blocked_resources: *const LbBlockedResource,
    pub blocked_resource_count: usize,
    pub permissions: *const LbSitePermission,
    pub permission_count: usize,
    pub can_reset: bool,
}

pub const LB_DOWNLOAD_IN_PROGRESS: u32 = 0;
pub const LB_DOWNLOAD_PAUSED: u32 = 1;
pub const LB_DOWNLOAD_COMPLETED: u32 = 2;
pub const LB_DOWNLOAD_CANCELED: u32 = 3;
pub const LB_DOWNLOAD_FAILED: u32 = 4;

pub const LB_DOWNLOAD_PAUSE: u32 = 0;
pub const LB_DOWNLOAD_RESUME: u32 = 1;
pub const LB_DOWNLOAD_CANCEL: u32 = 2;
pub const LB_DOWNLOAD_RETRY: u32 = 3;
pub const LB_DOWNLOAD_REMOVE: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbDownload {
    pub id: u64,
    pub url: LbString,
    pub path: LbString,
    pub status: u32,
    pub status_text: LbString,
    pub downloaded_size: u64,
    pub total_size: i64,
    pub bytes_per_second: u64,
    pub can_resume: bool,
    pub can_retry: bool,
    pub created_time: i64,
}

pub const LB_EXTENSION_PROMPT_INSTALL: u32 = 0;
pub const LB_EXTENSION_PROMPT_PERMISSIONS: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbPromptLine {
    pub is_heading: bool,
    pub text: LbString,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbExtensionPrompt {
    pub kind: u32,
    pub request_id: u64,
    pub title: LbString,
    pub subtitle: LbString,
    pub intro: LbString,
    pub lines: *const LbPromptLine,
    pub line_count: usize,
    pub notice: LbString,
    pub accept_label: LbString,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbPageAddress {
    pub url: LbString,
    pub address_text: LbString,
    pub display_text: LbString,
    pub host: LbString,
    pub is_insecure: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbPage {
    pub url: LbString,
    pub site_key: LbString,
    pub title: LbString,
    pub favicon_png: *const u8,
    pub favicon_png_length: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbSessionHistoryEntry {
    pub step: i32,
    pub url: LbString,
    pub title: LbString,
}

pub const LB_SUGGESTION_URL: u32 = 0;
pub const LB_SUGGESTION_BROWSER_PAGE: u32 = 1;
pub const LB_SUGGESTION_HISTORY: u32 = 2;
pub const LB_SUGGESTION_BOOKMARK: u32 = 3;
pub const LB_SUGGESTION_SEARCH: u32 = 4;
pub const LB_SUGGESTION_CHOOSE_SEARCH_ENGINE: u32 = 5;
pub const LB_SUGGESTION_REMOTE_URL: u32 = 6;
pub const LB_SUGGESTION_EXTENSION: u32 = 7;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbSuggestion {
    pub kind: u32,
    pub text: LbString,
    pub display_text: LbString,
    pub title: LbString,
    pub subtitle: LbString,
    pub relevance: i32,
    pub can_be_inline_completed: bool,
    pub can_be_automatically_selected: bool,
    pub is_verbatim: bool,
    pub is_visited_host: bool,
    pub favicon_png: *const u8,
    pub favicon_png_length: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbExtensionKeyword {
    pub extension_load: u64,
    pub keyword: LbString,
    pub description: LbString,
    pub runs_in_private_windows: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbExtensionSuggestion {
    pub id: u64,
    pub content: LbString,
    pub description: LbString,
    pub is_deletable: bool,
}

pub const LB_LOCATION_BAR_DESTINATION_URL: u32 = 0;
pub const LB_LOCATION_BAR_DESTINATION_SEARCH: u32 = 1;

#[repr(C)]
pub struct LbOmnibox {
    _unused: [u8; 0],
}

#[repr(C)]
pub struct LbOmniboxCallbacks {
    pub context: *mut c_void,
    pub query: unsafe extern "C" fn(context: *mut c_void, query_id: u64, text: LbString),
    pub cancel_query: unsafe extern "C" fn(context: *mut c_void),
    pub display_changed:
        unsafe extern "C" fn(context: *mut c_void, text: LbString, selection_start: usize),
    pub popup_changed: unsafe extern "C" fn(
        context: *mut c_void,
        suggestions: *const LbSuggestion,
        suggestion_count: usize,
        selected: i64,
    ),
    pub used: unsafe extern "C" fn(
        context: *mut c_void,
        input: LbString,
        destination: LbString,
        destination_kind: u32,
        was_explicit: bool,
    ),
    pub committed:
        unsafe extern "C" fn(context: *mut c_void, text: LbString, destination_kind: u32),
    pub extension_input_changed: unsafe extern "C" fn(
        context: *mut c_void,
        extension_load: u64,
        query_id: u64,
        text: LbString,
    ),
    pub extension_input_entered: unsafe extern "C" fn(
        context: *mut c_void,
        extension_load: u64,
        suggestion_id: u64,
        text: LbString,
    ),
    pub delete_extension_suggestion:
        unsafe extern "C" fn(context: *mut c_void, extension_load: u64, suggestion_id: u64),
    pub extension_input_accepted: unsafe extern "C" fn(context: *mut c_void),
}

pub const LB_DIALOG_ALERT: u32 = 0;
pub const LB_DIALOG_CONFIRM: u32 = 1;
pub const LB_DIALOG_PROMPT: u32 = 2;
pub const LB_DIALOG_BEFORE_UNLOAD: u32 = 3;

pub const LB_PAGE_QUESTION_DIALOG: u32 = 0;
pub const LB_PAGE_QUESTION_DATE_PICKER: u32 = 1;
pub const LB_PAGE_QUESTION_FILE_PICKER: u32 = 2;
pub const LB_PAGE_QUESTION_COLOR_PICKER: u32 = 3;

pub const LB_THEME_PREFERENCE_SYSTEM: u32 = 0;
pub const LB_THEME_PREFERENCE_LIGHT: u32 = 1;
pub const LB_THEME_PREFERENCE_DARK: u32 = 2;

pub const LB_SHOW_BOOKMARKS_BAR_ALWAYS: u32 = 0;
pub const LB_SHOW_BOOKMARKS_BAR_NEVER: u32 = 1;
pub const LB_SHOW_BOOKMARKS_BAR_ON_HOVER: u32 = 2;
pub const LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbAppearanceSettings {
    pub interface_theme: u32,
    pub website_color_scheme: u32,
    pub color_theme: LbString,
    pub show_bookmarks_bar: u32,
    pub show_home_button: bool,
}

pub const LB_HORIZONTAL_TAB_WIDTH_SMALL: u32 = 0;
pub const LB_HORIZONTAL_TAB_WIDTH_MEDIUM: u32 = 1;
pub const LB_HORIZONTAL_TAB_WIDTH_LARGE: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LbTabSettings {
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
pub struct LbSearchEngine {
    pub name: LbString,
    pub has_suggestions: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbFilterList {
    pub identifier: LbString,
    pub name: LbString,
    pub description: LbString,
    pub enabled: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbWelcomeSettings {
    pub first_run_complete: bool,
    pub search_engines: *const LbSearchEngine,
    pub search_engine_count: usize,
    pub search_engine: LbString,
    pub search_suggestions: bool,
    pub content_blocking: bool,
    pub filter_lists: *const LbFilterList,
    pub filter_list_count: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LbConfig {
    pub ladybird_app_directory: *const c_char,
    pub profile_directory: *const c_char,
    pub extra_arguments: *const *const c_char,
    pub extra_argument_count: usize,
    pub browser_shortcuts: *const *const c_char,
    pub browser_shortcut_count: usize,
}

unsafe extern "C" {
    pub fn lb_engine_run(config: *const LbConfig, callbacks: *const LbCallbacks) -> c_int;
    pub safe fn lb_engine_quit() -> bool;
    pub safe fn lb_allocate_tab_id() -> LbTabId;

    pub safe fn lb_window_open(window: LbWindowId, is_private: bool);
    pub safe fn lb_window_close(window: LbWindowId);
    pub safe fn lb_window_restore_closed(closed_window: LbWindowId, window: LbWindowId);
    pub safe fn lb_window_forget_closed(closed_window: LbWindowId);
    pub safe fn lb_window_set_focused(window: LbWindowId);
    pub safe fn lb_window_set_display(
        window: LbWindowId,
        has_display_id: bool,
        display_id: u64,
        refresh_rate: f64,
        screen_width: u32,
        screen_height: u32,
    );
    pub safe fn lb_window_begin_synchronized_resize(window: LbWindowId, pane: u32) -> u64;
    pub safe fn lb_window_await_synchronized_resize_frame(
        window: LbWindowId,
        pane: u32,
        token: u64,
        width: u32,
        height: u32,
        timeout_ms: u32,
    ) -> bool;
    pub safe fn lb_window_commit_synchronized_resize(
        window: LbWindowId,
        pane: u32,
        token: u64,
        timeout_ms: u32,
    );

    pub fn lb_tab_create(
        tab: LbTabId,
        window: LbWindowId,
        text: *const c_char,
        text_length: usize,
        destination_kind: u32,
        width: u32,
        height: u32,
        device_pixel_ratio: f64,
        active: bool,
    );
    pub fn lb_window_report(window: LbWindowId, report: *const LbWindowReport);
    pub fn lb_window_request_done(
        request_id: u64,
        error: *const c_char,
        error_length: usize,
        new_window: LbWindowId,
    );
    pub safe fn lb_tab_move_to_window(tab: LbTabId, window: LbWindowId);
    pub safe fn lb_tab_allow_scripts_to_close(tab: LbTabId);
    pub safe fn lb_tab_close(tab: LbTabId, keep_history: bool);
    pub safe fn lb_tab_set_history_key(tab: LbTabId, key: u64);
    pub fn lb_engine_keep_tab_histories(keys: *const u64, key_count: usize);
    pub safe fn lb_tab_restore_closed_history(closed_tab: LbTabId, tab: LbTabId);
    pub safe fn lb_tab_copy(source: LbTabId, tab: LbTabId);
    pub safe fn lb_tab_forget_closed_history(tab: LbTabId);
    pub safe fn lb_tab_set_active(tab: LbTabId, active: bool);
    pub safe fn lb_tab_set_pinned(tab: LbTabId, pinned: bool);
    pub safe fn lb_tab_unload(tab: LbTabId);
    pub safe fn lb_tab_may_ask_before_closing(tab: LbTabId, timeout_ms: u32) -> bool;
    pub safe fn lb_tab_ask_to_close(tab: LbTabId);
    pub safe fn lb_tab_still_agrees_to_close(tab: LbTabId, timeout_ms: u32) -> bool;
    pub safe fn lb_tab_unload_check(tab: LbTabId, timeout_ms: u32) -> i64;
    pub safe fn lb_tab_set_focused(tab: LbTabId, focused: bool);
    pub safe fn lb_engine_set_split_tab(window: LbWindowId, tab: LbTabId);
    pub safe fn lb_tab_request_preview(tab: LbTabId);
    pub safe fn lb_tab_take_screenshot(tab: LbTabId, request_id: u64, full_page: bool);
    pub unsafe fn lb_tab_click_extension_action(
        tab: LbTabId,
        extension_id: *const c_char,
        extension_id_length: usize,
        button: u32,
        is_middle_click: bool,
        modifiers: u32,
    );
    pub unsafe fn lb_tab_open_extension_options(
        tab: LbTabId,
        extension_id: *const c_char,
        extension_id_length: usize,
    );
    pub unsafe fn lb_engine_set_extension_pinned(
        extension_id: *const c_char,
        extension_id_length: usize,
        pinned: bool,
    );
    pub safe fn lb_engine_extension_popup_shown(popup_tab: LbTabId);
    pub safe fn lb_engine_close_extension_popup(owner_tab: LbTabId);
    pub unsafe fn lb_tab_toggle_extension_sidebar(
        tab: LbTabId,
        extension_id: *const c_char,
        extension_id_length: usize,
    );
    pub safe fn lb_extension_sidebar_placed(sidebar_tab: LbTabId);
    pub safe fn lb_extension_sidebar_close(sidebar_tab: LbTabId);
    pub safe fn lb_picture_in_picture_close(tab: LbTabId);
    pub safe fn lb_engine_send_extension_actions();
    pub safe fn lb_tab_resize(tab: LbTabId, width: u32, height: u32, device_pixel_ratio: f64);
    pub fn lb_tab_load(
        tab: LbTabId,
        text: *const c_char,
        text_length: usize,
        destination_kind: u32,
        from_location_bar: bool,
    );
    pub safe fn lb_tab_go_back(tab: LbTabId);
    pub safe fn lb_tab_go_forward(tab: LbTabId);
    pub safe fn lb_tab_query_session_history(tab: LbTabId, back: bool);
    pub safe fn lb_tab_go_to_history_step(tab: LbTabId, step: i32);
    pub safe fn lb_tab_reload(tab: LbTabId, bypass_cache: bool);
    pub safe fn lb_tab_stop(tab: LbTabId);
    pub fn lb_tab_answer_passkey_prompt(
        tab: LbTabId,
        request_id: u64,
        answered: bool,
        choice: u32,
        pin: *const c_char,
        pin_length: usize,
    );
    pub safe fn lb_tab_view_source(tab: LbTabId);
    pub safe fn lb_engine_open_devtools();
    pub safe fn lb_engine_close_devtools();
    pub safe fn lb_engine_record_notifications();
    pub unsafe fn lb_engine_click_notification(title: *const c_char, title_length: usize);
    pub safe fn lb_tab_set_muted(tab: LbTabId, muted: bool);
    pub safe fn lb_tab_stop_sharing_display(tab: LbTabId);
    pub safe fn lb_tab_watch_site_settings(tab: LbTabId, watch: bool);
    pub unsafe fn lb_tab_set_site_autoplay(
        tab: LbTabId,
        origin: *const c_char,
        origin_length: usize,
        has_policy: bool,
        policy: u32,
    );
    pub unsafe fn lb_tab_set_site_force_dark(
        tab: LbTabId,
        origin: *const c_char,
        origin_length: usize,
        enabled: bool,
    );
    pub unsafe fn lb_tab_set_site_content_blocking(
        tab: LbTabId,
        origin: *const c_char,
        origin_length: usize,
        enabled: bool,
    );
    pub unsafe fn lb_tab_set_site_permission(
        tab: LbTabId,
        origin: *const c_char,
        origin_length: usize,
        permission: u32,
        decision: u32,
    );
    pub unsafe fn lb_tab_reset_site_settings(
        tab: LbTabId,
        origin: *const c_char,
        origin_length: usize,
    );
    pub safe fn lb_tab_answer_external_url(tab: LbTabId, request_id: u64, accepted: bool);
    pub safe fn lb_tab_answer_paste(tab: LbTabId, request_id: u64, accepted: bool);
    pub fn lb_tab_answer_authentication(
        tab: LbTabId,
        request_id: u64,
        signed_in: bool,
        username: *const c_char,
        username_length: usize,
        password: *const c_char,
        password_length: usize,
    );
    pub safe fn lb_tab_zoom(tab: LbTabId, zoom: u32);
    pub safe fn lb_tab_edit(tab: LbTabId, command: u32);
    pub fn lb_tab_mouse_event(tab: LbTabId, event: *const LbMouseEvent);
    pub safe fn lb_tab_pinch_event(
        tab: LbTabId,
        x: f32,
        y: f32,
        scale_delta: f64,
        modifiers: u32,
        continues_gesture: bool,
    );
    pub fn lb_tab_drag_event(
        tab: LbTabId,
        r#type: u32,
        x: f32,
        y: f32,
        modifiers: u32,
        paths: *const LbString,
        path_count: usize,
    );
    pub fn lb_tab_key_event(tab: LbTabId, event: *const LbKeyEvent);
    pub safe fn lb_tab_media_key(tab: LbTabId, key: u32);
    pub safe fn lb_tab_context_menu_action(tab: LbTabId, action: u32, argument: u32);
    pub safe fn lb_tab_click_extension_menu_item(tab: LbTabId, item_id: u64, modifiers: u32);
    pub fn lb_tab_open_extension_menu(
        tab: LbTabId,
        menu_id: u64,
        owner: u32,
        owner_id: *const c_char,
        owner_id_length: usize,
    );
    pub safe fn lb_tab_hide_extension_menu(tab: LbTabId, menu_id: u64);
    pub safe fn lb_tab_look_up(tab: LbTabId, x: i32, y: i32);
    pub safe fn lb_tab_request_accessibility_tree(tab: LbTabId);
    pub fn lb_tab_accessibility_action(
        tab: LbTabId,
        node_id: i64,
        action: u32,
        number: f64,
        text: *const c_char,
        text_length: usize,
        selection_start: u32,
        selection_end: u32,
    );
    pub safe fn lb_tab_pointer_captured(tab: LbTabId);
    pub safe fn lb_tab_exit_pointer_lock(tab: LbTabId);
    pub safe fn lb_tab_select_dropdown_closed(
        tab: LbTabId,
        request_id: u64,
        has_item: bool,
        item_id: u32,
    );
    pub fn lb_engine_save_path_chosen(request_id: u64, path: *const c_char, path_length: usize);
    pub fn lb_engine_clipboard_read(
        request_id: u64,
        text: *const c_char,
        text_length: usize,
        web_custom_data: *const u8,
        web_custom_data_length: usize,
    );
    pub fn lb_tab_dialog_closed(
        tab: LbTabId,
        accepted: bool,
        text: *const c_char,
        text_length: usize,
    );
    pub fn lb_tab_set_marked_text(tab: LbTabId, text: *const c_char, text_length: usize);
    pub fn lb_tab_commit_text(tab: LbTabId, text: *const c_char, text_length: usize);
    pub safe fn lb_tab_unmark_text(tab: LbTabId);
    pub safe fn lb_tab_permission_prompt_shown(tab: LbTabId, request_id: u64);
    pub fn lb_tab_answer_permission_prompt(
        tab: LbTabId,
        request_id: u64,
        outcome: u32,
        device_id: *const c_char,
        device_id_length: usize,
        open_system_settings: bool,
    );
    pub fn lb_tab_file_picker_closed(tab: LbTabId, paths: *const LbString, path_count: usize);
    pub fn lb_tab_date_picker_closed(
        tab: LbTabId,
        has_value: bool,
        value: *const c_char,
        value_length: usize,
    );
    pub safe fn lb_tab_color_picker_update(
        tab: LbTabId,
        picker_id: u64,
        has_color: bool,
        color: u32,
        closed: bool,
    );
    pub fn lb_engine_query_suggestions(
        query_id: u64,
        text: *const c_char,
        text_length: usize,
        is_private: bool,
    );
    pub safe fn lb_engine_cancel_suggestions();
    pub fn lb_engine_record_location_bar_use(
        input: *const c_char,
        input_length: usize,
        destination: *const c_char,
        destination_length: usize,
        destination_kind: u32,
        was_explicit: bool,
    );
    pub unsafe fn lb_tab_extension_input_changed(
        tab: LbTabId,
        extension_load: u64,
        query_id: u64,
        text: *const c_char,
        text_length: usize,
    );
    pub unsafe fn lb_tab_extension_input_entered(
        tab: LbTabId,
        extension_load: u64,
        suggestion_id: u64,
        text: *const c_char,
        text_length: usize,
        in_new_tab: bool,
    );
    pub safe fn lb_tab_delete_extension_suggestion(
        tab: LbTabId,
        extension_load: u64,
        suggestion_id: u64,
    );
    pub unsafe fn lb_omnibox_create(callbacks: *const LbOmniboxCallbacks) -> *mut LbOmnibox;
    pub unsafe fn lb_omnibox_destroy(omnibox: *mut LbOmnibox);
    pub unsafe fn lb_omnibox_begin_editing(
        omnibox: *mut LbOmnibox,
        text: *const c_char,
        text_length: usize,
    );
    pub unsafe fn lb_omnibox_end_editing(omnibox: *mut LbOmnibox);
    pub unsafe fn lb_omnibox_set_suspended(omnibox: *mut LbOmnibox, suspended: bool);
    pub unsafe fn lb_omnibox_text_edited(
        omnibox: *mut LbOmnibox,
        text: *const c_char,
        text_length: usize,
        deleted: bool,
        caret_at_end: bool,
    );
    pub unsafe fn lb_omnibox_caret_moved(omnibox: *mut LbOmnibox, at_end: bool);
    pub unsafe fn lb_omnibox_accept_completion(omnibox: *mut LbOmnibox);
    pub unsafe fn lb_omnibox_return_pressed(omnibox: *mut LbOmnibox);
    pub unsafe fn lb_omnibox_escape_pressed(omnibox: *mut LbOmnibox) -> bool;
    pub unsafe fn lb_omnibox_select_next(omnibox: *mut LbOmnibox);
    pub unsafe fn lb_omnibox_select_previous(omnibox: *mut LbOmnibox);
    pub unsafe fn lb_omnibox_suggestion_clicked(omnibox: *mut LbOmnibox, index: usize);
    pub unsafe fn lb_omnibox_suggestions_arrived(
        omnibox: *mut LbOmnibox,
        query_id: u64,
        suggestions: *const LbSuggestion,
        suggestion_count: usize,
        r#final: bool,
    );
    pub unsafe fn lb_omnibox_set_extension_keywords(
        omnibox: *mut LbOmnibox,
        keywords: *const LbExtensionKeyword,
        keyword_count: usize,
    );
    pub unsafe fn lb_omnibox_extension_suggestions_arrived(
        omnibox: *mut LbOmnibox,
        extension_load: u64,
        query_id: u64,
        suggestions: *const LbExtensionSuggestion,
        suggestion_count: usize,
    );
    pub unsafe fn lb_omnibox_delete_selected_suggestion(omnibox: *mut LbOmnibox) -> bool;
    pub safe fn lb_engine_query_top_sites(request_id: u64, limit: usize);
    pub unsafe fn lb_engine_query_site_details(address: *const c_char, address_length: usize);
    pub fn lb_engine_install_extension(path: *const c_char, path_length: usize);
    pub safe fn lb_engine_answer_extension_prompt(kind: u32, request_id: u64, accepted: bool);
    pub safe fn lb_engine_set_system_appearance(dark: bool);
    pub safe fn lb_engine_set_show_bookmarks_bar(show: u32);
    pub unsafe fn lb_bookmark_add(
        tab_id: LbTabId,
        folder: *const c_char,
        folder_length: usize,
        url: *const c_char,
        url_length: usize,
        title: *const c_char,
        title_length: usize,
        index: usize,
    );
    pub unsafe fn lb_bookmark_add_folder(
        parent: *const c_char,
        parent_length: usize,
        title: *const c_char,
        title_length: usize,
    );
    pub unsafe fn lb_bookmark_edit(
        id: *const c_char,
        id_length: usize,
        url: *const c_char,
        url_length: usize,
        title: *const c_char,
        title_length: usize,
    );
    pub unsafe fn lb_bookmark_rename_folder(
        id: *const c_char,
        id_length: usize,
        title: *const c_char,
        title_length: usize,
    );
    pub unsafe fn lb_bookmark_move(
        id: *const c_char,
        id_length: usize,
        folder: *const c_char,
        folder_length: usize,
        index: usize,
    );
    pub unsafe fn lb_bookmark_remove(id: *const c_char, id_length: usize);
    pub unsafe fn lb_bookmarks_apply(
        expected: *const c_char,
        expected_length: usize,
        items: *const c_char,
        items_length: usize,
    );
    pub safe fn lb_history_query(request_id: u64, visited_since: i64, visited_until: i64);
    pub unsafe fn lb_history_apply(changes: *const c_char, changes_length: usize);
    pub unsafe fn lb_engine_set_closed_sessions(sessions: *const c_char, sessions_length: usize);
    pub safe fn lb_closed_session_reopened(request_id: u64, tab: LbTabId, window: LbWindowId);
    pub safe fn lb_closed_session_forgotten(request_id: u64, forgotten: bool);
    pub safe fn lb_bookmarks_page_move_selection(page_id: u64);
    pub safe fn lb_bookmarks_page_delete_selection(page_id: u64);
    pub safe fn lb_engine_download_action(id: u64, action: u32);
    pub safe fn lb_engine_send_downloads();
    pub unsafe fn lb_tab_find(
        tab: LbTabId,
        text: *const c_char,
        text_length: usize,
        case_sensitive: bool,
    );
    pub safe fn lb_tab_find_next(tab: LbTabId);
    pub safe fn lb_tab_find_previous(tab: LbTabId);
    pub safe fn lb_tab_find_end(tab: LbTabId);
    pub unsafe fn lb_tab_evaluate(
        tab: LbTabId,
        request_id: u64,
        script: *const c_char,
        script_length: usize,
    );
    pub unsafe fn lb_tab_run_script(tab: LbTabId, script: *const c_char, script_length: usize);
    pub unsafe fn lb_engine_set_tab_settings(settings: *const LbTabSettings);
    pub unsafe fn lb_engine_set_search_engine(
        name: *const c_char,
        name_length: usize,
        suggestions: bool,
    );
    pub safe fn lb_engine_set_content_blocking(enabled: bool);
    pub unsafe fn lb_engine_set_filter_list_enabled(
        identifier: *const c_char,
        identifier_length: usize,
        enabled: bool,
    );
    pub unsafe fn lb_engine_set_color_theme(name: *const c_char, name_length: usize);
    pub safe fn lb_engine_complete_first_run();
    pub safe fn lb_system_accent_color() -> u32;
    #[cfg(target_os = "macos")]
    pub unsafe fn lb_show_definition(
        ns_view: *mut c_void,
        lookup: *const LbDictionaryLookup,
        x: f64,
        y: f64,
    );
    pub safe fn lb_ladybird_commit() -> *const c_char;
}
