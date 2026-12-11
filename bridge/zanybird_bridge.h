/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

/*
 * The C interface between Zanybird's GPUI shell and the Ladybird engine.
 *
 * The engine runs on a thread of its own, inside Ladybird's event loop, which zb_engine_run() enters and only leaves
 * once zb_engine_quit() is called. Every other function may be called from any thread: it queues its work on the
 * engine's thread and returns at once. The callbacks are called on the engine's thread.
 *
 * Strings are UTF-8 with an explicit length, and are only valid for the duration of the call they are passed to.
 * Positions and sizes are in device pixels.
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define ZB_API __attribute__((visibility("default")))

typedef uint64_t ZbTabId;
// A window of the shell, which zb_window_open() names. Each one shows its own tabs, in page hosts of its own.
typedef uint64_t ZbWindowId;

// Where a tab shows: the page area, or the second pane of a split beside it.
typedef enum {
    ZB_PANE_MAIN = 0,
    ZB_PANE_SPLIT = 1,
    // The popup of an extension's toolbar button.
    ZB_PANE_EXTENSION_POPUP = 2,
} ZbPane;

// The same bits as Web::UIEvents::KeyModifier.
enum {
    ZB_MOD_ALT = 1 << 0,
    ZB_MOD_CTRL = 1 << 1,
    ZB_MOD_SHIFT = 1 << 2,
    ZB_MOD_SUPER = 1 << 3,
};

// The same bits as Web::UIEvents::MouseButton.
enum {
    ZB_BUTTON_PRIMARY = 1 << 0,
    ZB_BUTTON_SECONDARY = 1 << 1,
    ZB_BUTTON_MIDDLE = 1 << 2,
    ZB_BUTTON_BACKWARD = 1 << 3,
    ZB_BUTTON_FORWARD = 1 << 4,
};

typedef enum {
    ZB_MOUSE_DOWN = 0,
    ZB_MOUSE_UP = 1,
    ZB_MOUSE_MOVE = 2,
    ZB_MOUSE_LEAVE = 3,
    ZB_MOUSE_WHEEL = 4,
} ZbMouseEventType;

typedef struct {
    uint32_t type; // ZbMouseEventType
    float x;
    float y;
    uint32_t button;  // The button that changed, for a press or a release.
    uint32_t buttons; // Every button held after the event.
    uint32_t modifiers;
    uint32_t click_count;
    float wheel_delta_x; // Positive scrolls right.
    float wheel_delta_y; // Positive scrolls down.
    bool wheel_is_precise;
    uint32_t wheel_phase; // ZbWheelPhase
    // The touchpad gesture the wheel event is a step of, which `swipe_available` names, or 0 for none.
    uint64_t gesture;
} ZbMouseEvent;

// The same values as Web::ScrollGesturePhase.
typedef enum {
    // A mouse wheel, which makes no gesture.
    ZB_WHEEL_PHASE_NONE = 0,
    // The fingers are on the touchpad.
    ZB_WHEEL_PHASE_ONGOING = 1,
    // The fingers flicked and lifted, and the scrolling goes on by itself.
    ZB_WHEEL_PHASE_MOMENTUM = 2,
    ZB_WHEEL_PHASE_ENDED = 3,
} ZbWheelPhase;

typedef enum {
    ZB_KEY_DOWN = 0,
    ZB_KEY_UP = 1,
} ZbKeyEventType;

typedef struct {
    uint32_t type; // ZbKeyEventType
    uint32_t modifiers;
    bool repeat;
    // The key as GPUI names it: "a", "enter", "left", "f5", ...
    char const* key;
    size_t key_length;
    // The text the key types, if any.
    char const* text;
    size_t text_length;
} ZbKeyEvent;

typedef enum {
    ZB_CURSOR_ARROW = 0,
    ZB_CURSOR_HAND,
    ZB_CURSOR_IBEAM,
    ZB_CURSOR_CROSSHAIR,
    ZB_CURSOR_RESIZE_HORIZONTAL,
    ZB_CURSOR_RESIZE_VERTICAL,
    ZB_CURSOR_RESIZE_DIAGONAL_TLBR,
    ZB_CURSOR_RESIZE_DIAGONAL_BLTR,
    ZB_CURSOR_RESIZE_COLUMN,
    ZB_CURSOR_RESIZE_ROW,
    ZB_CURSOR_OPEN_HAND,
    ZB_CURSOR_CLOSED_HAND,
    ZB_CURSOR_NOT_ALLOWED,
    ZB_CURSOR_HIDDEN,
} ZbCursor;

typedef enum {
    ZB_ZOOM_IN = 0,
    ZB_ZOOM_OUT = 1,
    ZB_ZOOM_RESET = 2,
} ZbZoom;

typedef enum {
    ZB_EDIT_CUT = 0,
    ZB_EDIT_COPY = 1,
    ZB_EDIT_PASTE = 2,
    ZB_EDIT_SELECT_ALL = 3,
    ZB_EDIT_UNDO = 4,
    ZB_EDIT_REDO = 5,
} ZbEditCommand;

// A string that is not null-terminated. `characters` is null for none.
typedef struct {
    char const* characters;
    size_t length;
} ZbString;

typedef enum {
    ZB_CONTEXT_MENU_PAGE = 0,
    ZB_CONTEXT_MENU_LINK = 1,
    ZB_CONTEXT_MENU_IMAGE = 2,
    ZB_CONTEXT_MENU_MEDIA = 3,
} ZbContextMenuKind;

// What the user asked for a context menu on. The shell shows the menu, and passes what the user picked to
// zb_tab_context_menu_action(), which acts on the element the menu was opened on.
typedef struct {
    uint32_t kind; // ZbContextMenuKind
    // Where the menu was asked for, in the page.
    float x;
    float y;
    bool is_editable;
    ZbString selected_text;
    // The selected text, as a URL, when it is one.
    ZbString selected_url;
    // What searching for the selected text is called, as "Search DuckDuckGo for “text”", when there is a search engine.
    ZbString search_label;
    ZbString misspelled_word;
    ZbString const* spelling_guesses;
    size_t spelling_guess_count;
    // The link under the pointer: the link itself, or the one an image is in.
    ZbString link_url;
    // What the link is: "Link", "Email Address" or "Phone Number".
    ZbString link_noun;
    // The image's, or the media's.
    ZbString source_url;
    bool image_can_be_copied;
    bool media_is_video;
    bool media_is_playing;
    bool media_is_muted;
    bool media_has_controls;
    bool media_is_looping;
    bool media_is_fullscreen;
    bool media_can_enter_picture_in_picture;
    bool media_is_picture_in_picture;
    // The developer tools can show the element the menu is for, as they can once a client is connected.
    bool can_inspect_element;
} ZbContextMenu;

typedef enum {
    ZB_CONTEXT_MENU_OPEN_LINK_IN_NEW_TAB = 0,
    ZB_CONTEXT_MENU_COPY_LINK,
    ZB_CONTEXT_MENU_DOWNLOAD_LINK,
    ZB_CONTEXT_MENU_SAVE_LINK_AS,
    ZB_CONTEXT_MENU_OPEN_SOURCE_IN_NEW_TAB,
    ZB_CONTEXT_MENU_OPEN_SOURCE,
    ZB_CONTEXT_MENU_COPY_SOURCE_URL,
    ZB_CONTEXT_MENU_SAVE_SOURCE_AS,
    ZB_CONTEXT_MENU_COPY_IMAGE,
    ZB_CONTEXT_MENU_OPEN_SELECTED_URL_IN_NEW_TAB,
    ZB_CONTEXT_MENU_SEARCH_SELECTION,
    // `argument` is the index of the guess.
    ZB_CONTEXT_MENU_REPLACE_MISSPELLING,
    ZB_CONTEXT_MENU_IGNORE_SPELLING,
    ZB_CONTEXT_MENU_LEARN_SPELLING,
    ZB_CONTEXT_MENU_MEDIA_TOGGLE_PLAY,
    ZB_CONTEXT_MENU_MEDIA_TOGGLE_MUTE,
    ZB_CONTEXT_MENU_MEDIA_TOGGLE_CONTROLS,
    ZB_CONTEXT_MENU_MEDIA_TOGGLE_LOOP,
    ZB_CONTEXT_MENU_MEDIA_TOGGLE_PICTURE_IN_PICTURE,
    ZB_CONTEXT_MENU_MEDIA_TOGGLE_FULLSCREEN,
    ZB_CONTEXT_MENU_INSPECT_ELEMENT,
} ZbContextMenuAction;

typedef enum {
    ZB_SELECT_ITEM_OPTION = 0,
    // The label of a group, whose options follow it with `in_group` set.
    ZB_SELECT_ITEM_GROUP = 1,
    ZB_SELECT_ITEM_SEPARATOR = 2,
    // A suggestion for a text field from its <datalist>, which the user may pick while typing on.
    ZB_SELECT_ITEM_SUGGESTION = 3,
} ZbSelectItemKind;

typedef struct {
    uint32_t kind; // ZbSelectItemKind
    // What zb_tab_select_dropdown_closed() names the item by.
    uint32_t id;
    bool selected;
    bool disabled;
    bool in_group;
    ZbString label;
    ZbString value;
} ZbSelectItem;

typedef enum {
    ZB_DIALOG_ALERT = 0,
    ZB_DIALOG_CONFIRM = 1,
    ZB_DIALOG_PROMPT = 2,
    // The page asks whether to leave it, as it has something the user may lose.
    ZB_DIALOG_BEFORE_UNLOAD = 3,
} ZbDialogKind;

typedef enum {
    // A web address, as typed or as the search engine suggests it.
    ZB_SUGGESTION_URL = 0,
    // One of the browser's own pages, such as about:settings.
    ZB_SUGGESTION_BROWSER_PAGE = 1,
    ZB_SUGGESTION_HISTORY = 2,
    ZB_SUGGESTION_BOOKMARK = 3,
    ZB_SUGGESTION_SEARCH = 4,
    // There is no search engine, so a search offers to choose one.
    ZB_SUGGESTION_CHOOSE_SEARCH_ENGINE = 5,
} ZbSuggestionKind;

// A suggestion for what the user is typing in the location bar.
typedef struct {
    uint32_t kind; // ZbSuggestionKind
    // What zb_tab_load() is given when the user picks it.
    ZbString text;
    // What the location bar shows for it: the URL as people read it, or the search.
    ZbString display_text;
    // A page's title, or what a suggestion that is not a page says, if any.
    ZbString title;
    // What it says under the title, if anything.
    ZbString subtitle;
    // Whether the location bar may complete what the user typed to this, as they type.
    bool can_be_inline_completed;
} ZbSuggestion;

// A page from the history.
typedef struct {
    ZbString url;
    ZbString title;
    // The page's favicon as a PNG, if it has one.
    uint8_t const* favicon_png;
    size_t favicon_png_length;
} ZbPage;

typedef enum {
    ZB_EXTENSION_PROMPT_INSTALL = 0,
    ZB_EXTENSION_PROMPT_PERMISSIONS = 1,
} ZbExtensionPromptKind;

// A line of an extension prompt: a heading, or a line under one.
typedef struct {
    bool is_heading;
    ZbString text;
} ZbPromptLine;

// What the user is asked before an extension is installed or gets more permissions, as plain text.
typedef struct {
    uint32_t kind; // ZbExtensionPromptKind
    uint64_t request_id;
    ZbString title;
    // The version, for an install.
    ZbString subtitle;
    ZbString intro;
    ZbPromptLine const* lines;
    size_t line_count;
    ZbString notice;
    // What the button that accepts says.
    ZbString accept_label;
} ZbExtensionPrompt;

// The same values as WebView::ThemePreference.
typedef enum {
    ZB_THEME_PREFERENCE_SYSTEM = 0,
    ZB_THEME_PREFERENCE_LIGHT = 1,
    ZB_THEME_PREFERENCE_DARK = 2,
} ZbThemePreference;

// The same values as WebView::ShowBookmarksBar.
typedef enum {
    ZB_SHOW_BOOKMARKS_BAR_ALWAYS = 0,
    ZB_SHOW_BOOKMARKS_BAR_NEVER = 1,
    ZB_SHOW_BOOKMARKS_BAR_ON_HOVER = 2,
    ZB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE = 3,
} ZbShowBookmarksBar;

// What the Appearance section of about:settings holds, which the shell's own interface follows.
typedef struct {
    uint32_t interface_theme;      // ZbThemePreference
    uint32_t website_color_scheme; // ZbThemePreference
    // Which of Ladybird's color themes tints the interface, by its name in the settings: "neutral", "harbor", ...
    ZbString color_theme;
    uint32_t show_bookmarks_bar; // ZbShowBookmarksBar
    bool show_home_button;
} ZbAppearanceSettings;

// The same values as WebView::FileDownloader::DownloadStatus.
typedef enum {
    ZB_DOWNLOAD_IN_PROGRESS = 0,
    ZB_DOWNLOAD_PAUSED = 1,
    ZB_DOWNLOAD_COMPLETED = 2,
    ZB_DOWNLOAD_CANCELED = 3,
    ZB_DOWNLOAD_FAILED = 4,
} ZbDownloadStatus;

typedef struct {
    uint64_t id;
    ZbString url;
    // Where the file goes, or went.
    ZbString path;
    uint32_t status; // ZbDownloadStatus
    uint64_t downloaded_size;
    // How big the file is, or -1 while that is not known.
    int64_t total_size;
    // How fast the download goes, or -1 while that is not known.
    int64_t bytes_per_second;
    // Why the download failed, or none.
    ZbString error;
    bool can_resume;
    bool can_retry;
    bool is_waiting_to_retry;
    // When the download started, in seconds since the Unix epoch.
    int64_t created_time;
} ZbDownload;

typedef enum {
    ZB_DOWNLOAD_PAUSE = 0,
    ZB_DOWNLOAD_RESUME = 1,
    ZB_DOWNLOAD_CANCEL = 2,
    ZB_DOWNLOAD_RETRY = 3,
    // Forgets a download that has ended.
    ZB_DOWNLOAD_REMOVE = 4,
} ZbDownloadAction;

// The toolbar button of an extension, as it shows for the active tab.
typedef struct {
    ZbString id;
    ZbString name;
    // What the button's tooltip says.
    ZbString title;
    ZbString badge_text;
    // As 0xRRGGBBAA, or 0 for the default.
    uint32_t badge_background_color;
    uint32_t badge_text_color;
    bool enabled;
    // Whether the user put the button in the toolbar, rather than in the menu of the extensions button.
    bool pinned;
    bool has_options_page;
    // The icon, as BGRA rows of `icon_stride` bytes, or none when `icon_bgra` is null.
    uint32_t icon_width;
    uint32_t icon_height;
    size_t icon_stride;
    uint8_t const* icon_bgra;
} ZbExtensionAction;

typedef enum {
    ZB_EXTENSION_POPUP_OPEN = 0,
    ZB_EXTENSION_POPUP_RESIZE = 1,
    ZB_EXTENSION_POPUP_CLOSE = 2,
} ZbExtensionPopupEvent;

// The same values as WebView::HorizontalTabMinWidthPreset.
typedef enum {
    ZB_HORIZONTAL_TAB_WIDTH_SMALL = 0,
    ZB_HORIZONTAL_TAB_WIDTH_MEDIUM = 1,
    ZB_HORIZONTAL_TAB_WIDTH_LARGE = 2,
} ZbHorizontalTabWidth;

// What a site asks to use.
typedef enum {
    ZB_PERMISSION_CAMERA = 0,
    ZB_PERMISSION_GEOLOCATION = 1,
    ZB_PERMISSION_MICROPHONE = 2,
    ZB_PERMISSION_NOTIFICATIONS = 3,
} ZbPermission;

// How the user answered a permission prompt. Dismissed and ignored leave the permission undecided.
typedef enum {
    ZB_PERMISSION_ALLOW_ALWAYS = 0,
    ZB_PERMISSION_ALLOW_ONCE = 1,
    ZB_PERMISSION_BLOCK = 2,
    ZB_PERMISSION_DISMISSED = 3,
    ZB_PERMISSION_IGNORED = 4,
} ZbPermissionOutcome;

// A device the user may allow the site to use, as one of several cameras.
typedef struct {
    ZbString id;
    ZbString label;
    bool is_default;
} ZbPermissionDevice;

// A site asks for a permission, which zb_tab_answer_permission_prompt() answers with the request's ID.
typedef struct {
    uint64_t request_id;
    uint32_t permission; // ZbPermission
    // Who asks: the site's host, or "This page" or "This file".
    ZbString requester;
    // The system keeps the feature from the browser, so the prompt only says so: its answer decides nothing.
    bool system_denied_notice;
    // The system asks the user too once they allow it, which the prompt says.
    bool show_os_hint;
    // The devices to choose from, where there is more than one.
    ZbPermissionDevice const* devices;
    size_t device_count;
} ZbPermissionPrompt;

// The same values as Web::HTML::AutoplayPolicy.
typedef enum {
    ZB_AUTOPLAY_ALLOW = 0,
    ZB_AUTOPLAY_BLOCK_AUDIO = 1,
    ZB_AUTOPLAY_BLOCK = 2,
} ZbAutoplayPolicy;

// What the user decided about a permission of a site, or that the site is asked.
typedef enum {
    ZB_PERMISSION_DECISION_ALLOW = 0,
    ZB_PERMISSION_DECISION_ALLOW_ONCE = 1,
    ZB_PERMISSION_DECISION_BLOCK = 2,
    ZB_PERMISSION_DECISION_ASK = 3,
} ZbPermissionDecision;

// A permission of a site that the user decided, or that the page asked for.
typedef struct {
    uint32_t permission; // ZbPermission
    uint32_t decision;   // ZbPermissionDecision
    // A one-time grant that still holds, which the user can keep but not give from the site's settings.
    bool one_time_grant_is_live;
} ZbSitePermission;

// What content blocking kept the page from loading.
typedef struct {
    ZbString host;
    ZbString kind;
} ZbBlockedResource;

// The settings of the site that the tab's page is from, as Ladybird's site settings panel shows them.
typedef struct {
    // A page that is not from a website, such as about:blank or a file, has no settings, and the rest is empty.
    bool has_site;
    // The site's host, as www.example.com.
    ZbString host;
    // The page came over a connection that others on the network can read.
    bool insecure;
    uint32_t autoplay;         // ZbAutoplayPolicy that applies to the site
    uint32_t default_autoplay; // ZbAutoplayPolicy that applies to sites without a choice of their own
    bool autoplay_is_site_choice;
    bool force_dark;
    bool can_force_dark;
    bool content_blocking;
    bool can_toggle_content_blocking;
    ZbBlockedResource const* blocked_resources;
    size_t blocked_resource_count;
    ZbSitePermission const* permissions;
    size_t permission_count;
    // The site has a choice of its own that zb_tab_reset_site_settings() would forget.
    bool can_reset;
} ZbSiteSettings;

// What the page's focused field tells an input method: whether it takes text, and where its caret is, in device pixels
// of the page.
typedef struct {
    bool enabled;
    // The field holds sensitive data, such as a password.
    bool sensitive;
    bool has_caret;
    int32_t caret_x;
    int32_t caret_y;
    int32_t caret_width;
    int32_t caret_height;
} ZbInputMethodState;

// The step of a WebAuthn ceremony, as signing in with a passkey, that the user is shown or asked.
typedef enum {
    // Choose one of `options`: accounts to sign in as, or where to create a passkey. `kind` is a ZbPasskeyChoiceKind.
    ZB_PASSKEY_STEP_CHOICE,
    // Touch a security key, or scan `qr_code` with a phone. `kind` is a ZbSecurityKeyPromptKind. The answer comes only
    // when the user cancels.
    ZB_PASSKEY_STEP_SECURITY_KEY,
    // Enter a PIN. `kind` is a ZbPinPromptReason.
    ZB_PASSKEY_STEP_PIN,
    // Why the ceremony can't go on. `kind` is a ZbPasskeyMessage. It needs no answer.
    ZB_PASSKEY_STEP_MESSAGE,
} ZbPasskeyStep;

typedef enum {
    ZB_PASSKEY_CHOICE_ACCOUNT,
    // The accounts, and a security key as the last option.
    ZB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY,
    // The accounts, for a form field that the user is in and can go on typing in.
    ZB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL,
    // Where to create a passkey.
    ZB_PASSKEY_CHOICE_AUTHENTICATOR,
    // How to go on after the system didn't confirm that it is the user, or didn't read the passkeys it has.
    ZB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN,
    ZB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE,
    ZB_PASSKEY_CHOICE_PASSKEYS_NOT_READ,
} ZbPasskeyChoiceKind;

typedef enum {
    ZB_SECURITY_KEY_SIGN_IN,
    ZB_SECURITY_KEY_CREATE_PASSKEY,
} ZbSecurityKeyPromptKind;

typedef enum {
    ZB_PIN_SECURITY_KEY_REQUIRED,
    ZB_PIN_SECURITY_KEY_WRONG,
    // A new PIN for the passkeys that the browser keeps, of at least ZB_SHORTEST_BROWSER_PIN characters.
    ZB_PIN_NEW_BROWSER_PIN,
    ZB_PIN_BROWSER_PIN_REQUIRED,
    ZB_PIN_BROWSER_PIN_WRONG,
} ZbPinPromptReason;

#define ZB_SHORTEST_BROWSER_PIN 6

typedef enum {
    ZB_PASSKEY_MESSAGE_SECURITY_KEY_HAS_NO_PASSKEY,
    ZB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY,
    ZB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED,
    ZB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED,
    ZB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY,
    ZB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY,
    ZB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED,
} ZbPasskeyMessage;

// How far a ceremony is with a phone that scans the QR code of a security key step.
typedef enum {
    ZB_PHONE_SHOWS_QR_CODE,
    ZB_PHONE_BLUETOOTH_IS_OFF,
    ZB_PHONE_BLUETOOTH_IS_NOT_ALLOWED,
    ZB_PHONE_NO_BLUETOOTH,
    ZB_PHONE_CONNECTING,
    ZB_PHONE_WAITING_FOR_USER,
} ZbPhonePromptState;

typedef struct {
    uint64_t request_id;
    uint32_t step; // ZbPasskeyStep
    uint32_t kind;
    // The site that asks: the Relying Party's ID, as example.com.
    ZbString site;
    ZbString const* options;
    size_t option_count;
    // A byte for each module of the QR code's square, nonzero for a dark one, or none.
    uint8_t const* qr_code;
    size_t qr_code_length;
} ZbPasskeyPrompt;

// What a tab shows that its page does, as bits of a mask. Each lingers a few seconds after the page stops.
#define ZB_TAB_INDICATOR_PLAYING_AUDIO (1u << 0)
#define ZB_TAB_INDICATOR_USING_LOCATION (1u << 1)
#define ZB_TAB_INDICATOR_USING_MICROPHONE (1u << 2)
#define ZB_TAB_INDICATOR_USING_CAMERA (1u << 3)

// What the Tabs section of about:settings holds that the shell's interface follows: where the tabs are, and how the
// sidebar of vertical tabs behaves.
typedef struct {
    uint32_t horizontal_tab_width; // ZbHorizontalTabWidth
    bool vertical_tabs;
    bool vertical_tabs_expanded;
    bool vertical_tabs_expand_on_hover;
    bool vertical_tabs_on_right;
    // The open sidebar holds the toolbar's buttons and the location bar, and there is no toolbar row.
    bool everything_in_sidebar;
    // The width of the open sidebar, or 0 for the default.
    uint32_t vertical_tabs_width;
    // The shell opens the windows and tabs of the last session when it starts, rather than only the pinned tabs.
    bool restore_previous_session;
} ZbTabSettings;

typedef struct {
    void* context;

    // The engine started, or failed to, in which case zb_engine_run() returns right after.
    void (*ready)(void* context, bool ok, char const* error, size_t error_length);
    // The engine opened a tab of its own accord, as for a link with target=_blank. `opener` is 0 for none.
    // The tab is in the window of the opener's tab, or else in the focused window, or else in another window, whichever
    // is private if the tab is and not if it is not. `window` is 0 when no window is, and the shell opens one for the
    // tab, which zb_tab_move_to_window() puts it in.
    void (*tab_opened)(void* context, ZbTabId tab, ZbTabId opener, ZbWindowId window, bool activate, bool is_private);
    // The tab is gone, because its page closed itself or because zb_tab_close() asked for it.
    void (*tab_closed)(void* context, ZbTabId tab);
    void (*title_changed)(void* context, ZbTabId tab, char const* title, size_t title_length);
    void (*url_changed)(void* context, ZbTabId tab, char const* url, size_t url_length);
    void (*loading_changed)(void* context, ZbTabId tab, bool is_loading);
    void (*navigation_changed)(void* context, ZbTabId tab, bool can_go_back, bool can_go_forward);
    // A frame of the tab's page, as BGRA rows of `stride` bytes. `opaque` says to ignore the alpha bytes. Frames only
    // come this way while there is no remote layer.
    void (*frame)(void* context, ZbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra, bool opaque, double device_pixel_ratio);
    // The page's favicon, as BGRA rows of `stride` bytes, or none when `bgra` is null.
    void (*favicon_changed)(void* context, ZbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    void (*cursor_changed)(void* context, ZbTabId tab, uint32_t cursor);
    // The URL of the link under the pointer, or none when `url` is null.
    void (*link_hovered)(void* context, ZbTabId tab, char const* url, size_t url_length);
    // The CoreAnimation context that the Compositor commits the frames of the pane's tab into, which a CALayerHost
    // shows given its ID, so that the frames reach the screen without passing through the shell. It is 0 while there is
    // none, and the frames of the main pane come through `frame` instead.
    void (*remote_layer_changed)(void* context, ZbWindowId window, uint32_t pane, uint32_t context_id);
    // The user asked for a context menu.
    void (*context_menu)(void* context, ZbTabId tab, ZbContextMenu const* menu);
    // A <select> or a text field with a <datalist> wants its options shown under the rectangle, until the user picks
    // one or dismisses them, which zb_tab_select_dropdown_closed() reports, or until `select_dropdown_closed` says so.
    void (*select_dropdown)(void* context, ZbTabId tab, uint64_t request_id, float x, float y, float width, float height, ZbSelectItem const* items, size_t item_count);
    // The page closed the options it asked to show, which are not reported.
    void (*select_dropdown_closed)(void* context, ZbTabId tab);
    // The engine wants to know where to save a download. zb_engine_save_path_chosen() answers with the same ID.
    // `suggested_path` is an absolute path, or only a file name.
    void (*choose_save_path)(void* context, uint64_t request_id, char const* suggested_path, size_t suggested_path_length);
    void (*download_finished)(void* context, char const* name, size_t name_length, char const* path, size_t path_length);
    void (*error)(void* context, char const* message, size_t message_length);
    // The appearance settings, once the engine starts and each time they change.
    void (*appearance_settings_changed)(void* context, ZbAppearanceSettings const* settings);
    // The page asks the user something, which zb_tab_dialog_closed() answers.
    void (*dialog)(void* context, ZbTabId tab, uint32_t kind, ZbString message, ZbString default_text);
    // The page wants files picked, which zb_tab_file_picker_closed() answers. `accept` holds what the page accepts, as
    // its accept attribute lists them: MIME types such as "image/png" or "image/*", or extensions such as ".png".
    void (*file_picker)(void* context, ZbTabId tab, bool allow_multiple, ZbString const* accept, size_t accept_count);
    // The page wants a date or a time picked for an <input> of this type: "date", "time", "datetime-local", "month"
    // or "week", with the values as the input holds them. zb_tab_date_picker_closed() answers.
    void (*date_picker)(void* context, ZbTabId tab, ZbString type, ZbString value, ZbString minimum, ZbString maximum);
    // The page wants a color picked, starting from this one, as 0xRRGGBBAA. zb_tab_color_picker_update() answers.
    void (*color_picker)(void* context, ZbTabId tab, uint32_t color);
    // Suggestions for the text that zb_engine_query_suggestions() was given with this ID, best first. More may follow,
    // until `final`.
    void (*suggestions)(void* context, uint64_t query_id, ZbSuggestion const* suggestions, size_t suggestion_count, bool final);
    // The sites zb_engine_query_top_sites() asked for, with the same ID.
    void (*top_sites)(void* context, uint64_t request_id, ZbPage const* pages, size_t page_count);
    // The user asked to install an extension from a file, which the shell asks for, and passes to
    // zb_engine_install_extension().
    void (*choose_extension_file)(void* context);
    // Asks the user about an extension, which zb_engine_answer_extension_prompt() answers.
    void (*extension_prompt)(void* context, ZbExtensionPrompt const* prompt);
    // Something the user should know about their extensions.
    void (*notice)(void* context, ZbString title, ZbString text);
    // The tab settings, once the engine starts and each time they change.
    void (*tab_settings_changed)(void* context, ZbTabSettings const* settings);
    // No scroller of the page could take the first step of the touchpad gesture, which the page did not cancel either,
    // so the shell may track it as a swipe through the tab's history, back or forward, which the tab can go.
    void (*swipe_available)(void* context, ZbTabId tab, uint64_t gesture, bool back);
    // Which match of zb_tab_find() the page shows, counting from 0, of how many, or -1 while it does not know yet.
    void (*find_result)(void* context, ZbTabId tab, uint64_t current_match, int64_t match_count);
    // What the script that zb_tab_evaluate() ran with this ID came to, as a string, or none when it was no string.
    void (*script_result)(void* context, ZbTabId tab, uint64_t request_id, char const* text, size_t text_length);
    // A small picture of what the tab's page last showed, as BGRA rows of `stride` bytes, which
    // zb_tab_request_preview() asked for, or none when `bgra` is null.
    void (*tab_preview)(void* context, ZbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    // A download started or changed, as its progress does while it runs.
    void (*download_changed)(void* context, ZbDownload const* download);
    // The toolbar buttons of the extensions, for the active tab, each time they change. `has_extensions` says whether any
    // extension is loaded, with a button or not.
    void (*extension_actions_changed)(void* context, ZbExtensionAction const* actions, size_t action_count, bool has_extensions);
    // An extension's popup opened for the tab, changed its size, in CSS pixels, or closed. Its page's input goes to
    // `popup_tab`, as a tab's does, and the pane ZB_PANE_EXTENSION_POPUP shows it.
    void (*extension_popup)(void* context, uint32_t event, ZbTabId popup_tab, ZbTabId owner_tab, ZbString extension_id, uint32_t width, uint32_t height);
    // The download is forgotten.
    void (*download_removed)(void* context, uint64_t id);
    // The tab's page asks for a permission, or no longer does, as when it navigated away.
    void (*permission_prompt)(void* context, ZbTabId tab, ZbPermissionPrompt const* prompt);
    void (*permission_prompt_cancelled)(void* context, ZbTabId tab, uint64_t request_id);
    // The page's focused field changed what it tells an input method.
    void (*input_method_state)(void* context, ZbTabId tab, ZbInputMethodState const* state);
    // The tab's zoom level changed, as a factor of its pages' size, 1 for none.
    void (*zoom_changed)(void* context, ZbTabId tab, double zoom_level);
    // A form control of the page did not take what the user entered, which the message says, shown next to the control
    // at (x, y) in device pixels of the page.
    void (*validation_message)(void* context, ZbTabId tab, int32_t x, int32_t y, char const* message, size_t message_length);
    // The pointer rests on an element with this title, at (x, y) in device pixels of the page, or left it when `text` is
    // null.
    void (*tooltip_changed)(void* context, ZbTabId tab, int32_t x, int32_t y, char const* text, size_t text_length);
    // What the tab shows that its page does (ZB_TAB_INDICATOR_*), and whether its sound is muted, each time either
    // changes.
    void (*tab_indicators_changed)(void* context, ZbTabId tab, uint32_t indicators, bool muted);
    // The page wants to open a link with another application, as a mailto: link, which zb_tab_answer_external_url()
    // answers. `initiator` is the origin of the page that asks, or empty for an opaque one. `application` is the name of
    // the application, or empty when unknown.
    void (*external_url_confirmation)(void* context, ZbTabId tab, uint64_t request_id, ZbString url, ZbString initiator, ZbString application);
    // The page wants to read the clipboard, which the user allows with a Paste button shown at (x, y) in device pixels
    // of the page, and zb_tab_answer_paste() answers. The page may stop asking before then.
    void (*paste_confirmation)(void* context, ZbTabId tab, uint64_t request_id, int32_t x, int32_t y);
    void (*paste_confirmation_cancelled)(void* context, ZbTabId tab, uint64_t request_id);
    // The developer tools' server started, listening on the port, or stopped.
    void (*devtools_changed)(void* context, bool enabled, uint16_t port);
    // A step of a WebAuthn ceremony of the tab's page, which takes the place of the step before it, and which
    // zb_tab_answer_passkey_prompt() answers.
    void (*passkey_prompt)(void* context, ZbTabId tab, ZbPasskeyPrompt const* prompt);
    // How far the ceremony is with a phone (ZbPhonePromptState), for the security key step that shows.
    void (*passkey_phone_state)(void* context, ZbTabId tab, uint32_t state);
    // The ceremony went on or ended without the user, which takes its step away, unless the step is a message.
    void (*passkey_prompt_dismissed)(void* context, ZbTabId tab);
    // The settings of the site of the tab's page, while zb_tab_watch_site_settings() watches them: once when it starts,
    // and again whenever they or what was blocked on the page change.
    void (*site_settings)(void* context, ZbTabId tab, ZbSiteSettings const* settings);
    // The screenshot that zb_tab_take_screenshot() asked for with the ID, in device pixels, or none when `bgra` is null.
    void (*screenshot)(void* context, ZbTabId tab, uint64_t request_id, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
} ZbCallbacks;

typedef struct {
    // The directory that holds Ladybird's helper processes, with its resources in ../Resources: the Contents/MacOS
    // directory of a Ladybird.app.
    char const* ladybird_app_directory;
    // Where the profile is kept.
    char const* profile_directory;
    // More of Ladybird's command line options, such as "--devtools".
    char const* const* extra_arguments;
    size_t extra_argument_count;
} ZbConfig;

// Runs the engine on the calling thread until zb_engine_quit() is called, and returns its exit code.
ZB_API int zb_engine_run(ZbConfig const* config, ZbCallbacks const* callbacks);
ZB_API void zb_engine_quit(void);

// A fresh tab ID, for zb_tab_create().
ZB_API ZbTabId zb_allocate_tab_id(void);

// A window of the shell opened, or closed once its tabs did, or is the one the user works in. The tabs of a private
// window are in the private session, which keeps nothing once they close.
ZB_API void zb_window_open(ZbWindowId window, bool is_private);
ZB_API void zb_window_close(ZbWindowId window);
ZB_API void zb_window_set_focused(ZbWindowId window);

// Resizes the page area of the window together with the window, so that neither shows before the other. Before it
// tells the active tab its new size, the shell begins a synchronized resize, which holds the page's frames from then
// on. Before the window commits its new size, the shell waits up to `timeout_ms` for a frame of the page at that size,
// which says whether it came; after the commit, it lets the page's frames go, and waits up to `timeout_ms` for them
// to be shown.
ZB_API uint64_t zb_window_begin_synchronized_resize(ZbWindowId window);
ZB_API bool zb_window_await_synchronized_resize_frame(ZbWindowId window, uint64_t token, uint32_t width, uint32_t height, uint32_t timeout_ms);
ZB_API void zb_window_commit_synchronized_resize(ZbWindowId window, uint64_t token, uint32_t timeout_ms);

// Opens a tab in the window that loads `text`, a URL or a search, or the new tab page when `text_length` is 0.
ZB_API void zb_tab_create(ZbTabId tab, ZbWindowId window, char const* text, size_t text_length, uint32_t width, uint32_t height, double device_pixel_ratio, bool active);
// Moves the tab to another window, hidden until that window shows it.
ZB_API void zb_tab_move_to_window(ZbTabId tab, ZbWindowId window);
ZB_API void zb_tab_close(ZbTabId tab);
ZB_API void zb_tab_set_active(ZbTabId tab, bool active);
ZB_API void zb_tab_set_focused(ZbTabId tab, bool focused);
// Shows the tab in the split's second pane, which keeps it shown beside the active tab, or ends the split with 0.
ZB_API void zb_engine_set_split_tab(ZbWindowId window, ZbTabId tab);
// Clicks the toolbar button of the extension for the tab: it opens its popup, or tells the extension.
ZB_API void zb_tab_click_extension_action(ZbTabId tab, char const* extension_id, size_t extension_id_length);
ZB_API void zb_tab_open_extension_options(ZbTabId tab, char const* extension_id, size_t extension_id_length);
ZB_API void zb_engine_set_extension_pinned(char const* extension_id, size_t extension_id_length, bool pinned);
// The shell shows the popup now, which takes input from then on.
ZB_API void zb_engine_extension_popup_shown(ZbTabId popup_tab);
ZB_API void zb_engine_close_extension_popup(ZbTabId owner_tab);
// Asks for the toolbar buttons of the extensions, which extension_actions_changed() brings.
ZB_API void zb_engine_send_extension_actions(void);
// Asks for a picture of what the tab's page last showed, which tab_preview() brings.
ZB_API void zb_tab_request_preview(ZbTabId tab);
// Asks for a screenshot of what the tab's page shows, or of the whole page, which screenshot() brings with the ID.
ZB_API void zb_tab_take_screenshot(ZbTabId tab, uint64_t request_id, bool full_page);
ZB_API void zb_tab_resize(ZbTabId tab, uint32_t width, uint32_t height, double device_pixel_ratio);
// Loads what the user typed: a URL, or a search for the text.
ZB_API void zb_tab_load(ZbTabId tab, char const* text, size_t text_length);
ZB_API void zb_tab_go_back(ZbTabId tab);
ZB_API void zb_tab_go_forward(ZbTabId tab);
ZB_API void zb_tab_reload(ZbTabId tab);
ZB_API void zb_tab_stop(ZbTabId tab);
// Opens the source of the tab's page in a new tab.
ZB_API void zb_tab_view_source(ZbTabId tab);
// Starts the developer tools' server, unless it runs, and opens Firefox as its client for the focused window's tab.
ZB_API void zb_engine_open_devtools(void);
// Stops the developer tools' server, which closes its client.
ZB_API void zb_engine_close_devtools(void);
// Mutes or unmutes the sound of the tab's pages.
ZB_API void zb_tab_set_muted(ZbTabId tab, bool muted);
// Starts or stops sending the settings of the site of the tab's page through site_settings().
ZB_API void zb_tab_watch_site_settings(ZbTabId tab, bool watch);
// Changes a setting of the site of the tab's page. Autoplay goes back to the default without `has_policy`. Content
// blocking reloads the page, which it applies to as it loads.
ZB_API void zb_tab_set_site_autoplay(ZbTabId tab, bool has_policy, uint32_t policy);
ZB_API void zb_tab_set_site_force_dark(ZbTabId tab, bool enabled);
ZB_API void zb_tab_set_site_content_blocking(ZbTabId tab, bool enabled);
ZB_API void zb_tab_set_site_permission(ZbTabId tab, uint32_t permission, uint32_t decision);
// Forgets the site's own choices of autoplay, dark mode and permissions.
ZB_API void zb_tab_reset_site_settings(ZbTabId tab);
ZB_API void zb_tab_zoom(ZbTabId tab, uint32_t zoom);
ZB_API void zb_tab_edit(ZbTabId tab, uint32_t command);
ZB_API void zb_tab_mouse_event(ZbTabId tab, ZbMouseEvent const* event);
// A step of a touchpad pinch over the page, centered at x, y in device pixels: the page's scale grows by `scale_delta`,
// so that 0.1 is 10% more. `continues_gesture` is false for the first step of each pinch.
ZB_API void zb_tab_pinch_event(ZbTabId tab, float x, float y, double scale_delta, uint32_t modifiers, bool continues_gesture);
// Finds the text in the page, which highlights the matches and shows the first one; find_result() says which.
ZB_API void zb_tab_find(ZbTabId tab, char const* text, size_t text_length, bool case_sensitive);
ZB_API void zb_tab_find_next(ZbTabId tab);
ZB_API void zb_tab_find_previous(ZbTabId tab);
ZB_API void zb_tab_find_end(ZbTabId tab);
// Runs the script in the page's top-level document, as its console would, and answers with script_result().
ZB_API void zb_tab_evaluate(ZbTabId tab, uint64_t request_id, char const* script, size_t script_length);
ZB_API void zb_tab_key_event(ZbTabId tab, ZbKeyEvent const* event);
// Does what the user picked from the tab's last context menu.
ZB_API void zb_tab_context_menu_action(ZbTabId tab, uint32_t action, uint32_t argument);
// The user picked the item with this ID from the options, or none when `has_item` is false.
ZB_API void zb_tab_select_dropdown_closed(ZbTabId tab, uint64_t request_id, bool has_item, uint32_t item_id);

// Answers the tab's dialog: whether the user accepted it, and for a prompt, what they typed.
ZB_API void zb_tab_dialog_closed(ZbTabId tab, bool accepted, char const* text, size_t text_length);
// An input method composes text in the page's focused field: the text it has so far, which shows marked, the text it
// commits in its place, or the end of the composition, which keeps what it marked.
ZB_API void zb_tab_set_marked_text(ZbTabId tab, char const* text, size_t text_length);
ZB_API void zb_tab_commit_text(ZbTabId tab, char const* text, size_t text_length);
ZB_API void zb_tab_unmark_text(ZbTabId tab);
// The shell shows the permission prompt, which it may do more than once, as when its tab is shown again.
ZB_API void zb_tab_permission_prompt_shown(ZbTabId tab, uint64_t request_id);
// Answers the permission prompt, allowing it with the device of this ID if it offered a choice. A system notice's
// "Open Settings" opens the system's privacy settings.
ZB_API void zb_tab_answer_permission_prompt(ZbTabId tab, uint64_t request_id, uint32_t outcome, char const* device_id, size_t device_id_length, bool open_system_settings);
// Answers a step of a WebAuthn ceremony: with the index of the option chosen, with the PIN entered, or with nothing,
// as when the user cancels, when `answered` is false.
ZB_API void zb_tab_answer_passkey_prompt(ZbTabId tab, uint64_t request_id, bool answered, uint32_t choice, char const* pin, size_t pin_length);
// Whether the user lets the page open its link with another application.
ZB_API void zb_tab_answer_external_url(ZbTabId tab, uint64_t request_id, bool accepted);
// Whether the user lets the page read the clipboard.
ZB_API void zb_tab_answer_paste(ZbTabId tab, uint64_t request_id, bool accepted);
// The files the user picked, as absolute paths, or none when they cancelled.
ZB_API void zb_tab_file_picker_closed(ZbTabId tab, ZbString const* paths, size_t path_count);
// The value the user picked, in the input's format, or none when `has_value` is false.
ZB_API void zb_tab_date_picker_closed(ZbTabId tab, bool has_value, char const* value, size_t value_length);
// The color the user is choosing, as 0xRRGGBBAA, or none when `has_color` is false. `closed` ends the picking.
ZB_API void zb_tab_color_picker_update(ZbTabId tab, bool has_color, uint32_t color, bool closed);

// Where to save the download that `choose_save_path` asked about, or nowhere, when `path` is null.
ZB_API void zb_engine_save_path_chosen(uint64_t request_id, char const* path, size_t path_length);

// Asks for suggestions for what the user typed in the location bar, from the history, the browser's own pages, and the
// search engine. The answer comes through `suggestions`, with the same ID. A new query replaces the last one.
ZB_API void zb_engine_query_suggestions(uint64_t query_id, char const* text, size_t text_length);
ZB_API void zb_engine_cancel_suggestions(void);
// Asks for the sites the user visits most, one page each, which `top_sites` answers with the same ID.
ZB_API void zb_engine_query_top_sites(uint64_t request_id, size_t limit);

// Installs the extension packed in the file, once the user accepts the prompt that this shows.
ZB_API void zb_engine_install_extension(char const* path, size_t path_length);
ZB_API void zb_engine_answer_extension_prompt(uint32_t kind, uint64_t request_id, bool accepted);

// Whether the system's appearance is dark, which pages follow unless the settings say otherwise. Call it on the main
// thread, as it also reads the system's colors.
ZB_API void zb_engine_set_system_appearance(bool dark);
// Changes when the bookmarks bar shows, in the settings.
ZB_API void zb_engine_set_show_bookmarks_bar(uint32_t show);
// Does what the user asked to the download, which download_changed() or download_removed() then reports.
ZB_API void zb_engine_download_action(uint64_t id, uint32_t action);
// Sends every download that the engine knows of through download_changed().
ZB_API void zb_engine_send_downloads(void);
// Changes the tab settings, as when the user opens or resizes the sidebar.
ZB_API void zb_engine_set_tab_settings(ZbTabSettings const* settings);
// The user's accent color as 0xRRGGBBAA. Call it on the main thread.
ZB_API uint32_t zb_system_accent_color(void);

#ifdef __cplusplus
}
#endif
