/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

/*
 * The C interface between the GPUI shell of Zanybird and the Ladybird engine.
 *
 * The engine runs on its own thread, in the event loop of Ladybird. zb_engine_run() enters the loop. It returns only
 * after a call to zb_engine_quit(). All other functions can be called from any thread, unless their comment says
 * otherwise. Most of them queue their work on the engine's thread and return immediately. Some of them wait, and their
 * comments say so. The engine calls the callbacks on its own thread.
 *
 * Strings are UTF-8 with an explicit length. A string is valid only during the call that it is passed to.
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
// The shell chooses the ID of a window and gives it to zb_window_open(). Each window shows its own tabs, in its own
// page hosts.
typedef uint64_t ZbWindowId;

typedef enum {
    ZB_PANE_MAIN = 0,
    ZB_PANE_SPLIT = 1,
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
    // The touchpad gesture that this wheel event is a step of, or 0 for none. `swipe_available` uses the same ID.
    uint64_t gesture;
} ZbMouseEvent;

// The same values as Web::ScrollGesturePhase.
typedef enum {
    // A mouse wheel. It makes no gesture.
    ZB_WHEEL_PHASE_NONE = 0,
    // The fingers are on the touchpad.
    ZB_WHEEL_PHASE_ONGOING = 1,
    // The fingers flicked and lifted. The scrolling continues by itself.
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
    // The text that the key types, or none.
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
    ZB_CURSOR_DRAG_COPY,
    ZB_CURSOR_DRAG_LINK,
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

typedef enum {
    ZB_EXTENSION_MENU_ITEM_NORMAL = 0,
    ZB_EXTENSION_MENU_ITEM_CHECKBOX = 1,
    ZB_EXTENSION_MENU_ITEM_RADIO = 2,
    ZB_EXTENSION_MENU_ITEM_SEPARATOR = 3,
} ZbExtensionMenuItemType;

// An item that an extension adds to a context menu. zb_tab_click_extension_menu_item() clicks it by its ID.
typedef struct {
    // The items of an extension follow each other, and each item follows its parent.
    ZbString extension_id;
    ZbString extension_name;
    uint64_t id;
    bool has_parent;
    uint64_t parent_id;
    uint32_t type; // ZbExtensionMenuItemType
    ZbString title;
    bool enabled;
    bool checked;
} ZbExtensionMenuItem;

// The shell shows the menu and passes the item that the user picks to zb_tab_context_menu_action(). The engine then
// acts on the element that the menu opened on.
typedef struct {
    uint32_t kind; // ZbContextMenuKind
    // Where the user asked for the menu, relative to the page.
    float x;
    float y;
    bool is_editable;
    ZbString selected_text;
    // The selected text as a URL, or none when the text is not a URL.
    ZbString selected_url;
    // The label for a search of the selected text, for example "Search DuckDuckGo for “text”". It is none when there is
    // no search engine.
    ZbString search_label;
    ZbString misspelled_word;
    ZbString const* spelling_guesses;
    size_t spelling_guess_count;
    // The link under the pointer. For an image, this is the link that contains the image.
    ZbString link_url;
    // The kind of link: "Link", "Email Address" or "Phone Number".
    ZbString link_noun;
    // The URL of the image or of the media.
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
    // The developer tools can show the element of the menu. They can do this only after a client connects to them.
    bool can_inspect_element;
    // The menu can copy a link that scrolls to the selected text and highlights it.
    bool makes_link_to_highlight;
    // 1 is the normal speed of the media. It is 0 when the element ignores changes to its speed.
    double media_playback_rate;
    ZbExtensionMenuItem const* extension_items;
    size_t extension_item_count;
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
    // `argument` is the index in `spelling_guesses`.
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
    // The link arrives after the menu opens. The engine copies it when it arrives, if it did not before the action.
    ZB_CONTEXT_MENU_COPY_LINK_TO_HIGHLIGHT,
    // `argument` is the speed in hundredths of the normal speed.
    ZB_CONTEXT_MENU_MEDIA_SET_PLAYBACK_RATE,
} ZbContextMenuAction;

typedef enum {
    ZB_SELECT_ITEM_OPTION = 0,
    // The label of a group. The options of the group follow it, with `in_group` set.
    ZB_SELECT_ITEM_GROUP = 1,
    ZB_SELECT_ITEM_SEPARATOR = 2,
    // A suggestion from the <datalist> of a text field. The user can pick it or continue to type.
    ZB_SELECT_ITEM_SUGGESTION = 3,
} ZbSelectItemKind;

typedef struct {
    uint32_t kind; // ZbSelectItemKind
    // The ID that zb_tab_select_dropdown_closed() uses for the item.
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
    // The page asks the user to confirm before they leave it, because they can lose data.
    ZB_DIALOG_BEFORE_UNLOAD = 3,
} ZbDialogKind;

typedef enum {
    // A web address, as the user typed it or as the search engine suggests it.
    ZB_SUGGESTION_URL = 0,
    // One of the browser's own pages, such as about:settings.
    ZB_SUGGESTION_BROWSER_PAGE = 1,
    ZB_SUGGESTION_HISTORY = 2,
    ZB_SUGGESTION_BOOKMARK = 3,
    ZB_SUGGESTION_SEARCH = 4,
    // There is no search engine. So the suggestion offers to choose one, instead of a search.
    ZB_SUGGESTION_CHOOSE_SEARCH_ENGINE = 5,
} ZbSuggestionKind;

typedef struct {
    uint32_t kind; // ZbSuggestionKind
    // The text to give to zb_tab_load() when the user picks the suggestion.
    ZbString text;
    // The text that the location bar shows: the URL in a form that people read, or the search.
    ZbString display_text;
    // The title of a page, or the text of a suggestion that is not a page. It can be none.
    ZbString title;
    // The text under the title, or none.
    ZbString subtitle;
    // The location bar can complete the typed text to this suggestion while the user types.
    bool can_be_inline_completed;
} ZbSuggestion;

// A page from the history.
typedef struct {
    ZbString url;
    ZbString title;
    // The favicon of the page as PNG data, or none when the page has no favicon.
    uint8_t const* favicon_png;
    size_t favicon_png_length;
} ZbPage;

typedef enum {
    ZB_EXTENSION_PROMPT_INSTALL = 0,
    ZB_EXTENSION_PROMPT_PERMISSIONS = 1,
} ZbExtensionPromptKind;

typedef struct {
    bool is_heading;
    ZbString text;
} ZbPromptLine;

// The engine asks the user this before it installs an extension or gives it more permissions. All strings are plain
// text.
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
    // The label of the button that accepts the prompt.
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

// The settings in the Appearance section of about:settings. The interface of the shell follows them.
typedef struct {
    uint32_t interface_theme;      // ZbThemePreference
    uint32_t website_color_scheme; // ZbThemePreference
    // The name of the Ladybird color theme that tints the interface, as the settings name it: "neutral", "harbor", ...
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
    // The path where the download saves the file.
    ZbString path;
    uint32_t status; // ZbDownloadStatus
    uint64_t downloaded_size;
    // The size of the file in bytes, or -1 while the size is not known.
    int64_t total_size;
    // The speed of the download, or -1 while the speed is not known.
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
    // The tooltip of the button.
    ZbString title;
    ZbString badge_text;
    // Both badge colors are 0xRRGGBBAA, or 0 for the default.
    uint32_t badge_background_color;
    uint32_t badge_text_color;
    bool enabled;
    // The user put the button in the toolbar, not in the menu of the extensions button.
    bool pinned;
    bool has_options_page;
    // The icon as BGRA rows of `icon_stride` bytes. There is no icon when `icon_bgra` is null.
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

typedef enum {
    ZB_PERMISSION_CAMERA = 0,
    ZB_PERMISSION_GEOLOCATION = 1,
    ZB_PERMISSION_MICROPHONE = 2,
    ZB_PERMISSION_NOTIFICATIONS = 3,
} ZbPermission;

// ZB_PERMISSION_DISMISSED and ZB_PERMISSION_IGNORED leave the permission undecided.
typedef enum {
    ZB_PERMISSION_ALLOW_ALWAYS = 0,
    ZB_PERMISSION_ALLOW_ONCE = 1,
    ZB_PERMISSION_BLOCK = 2,
    ZB_PERMISSION_DISMISSED = 3,
    ZB_PERMISSION_IGNORED = 4,
} ZbPermissionOutcome;

typedef struct {
    ZbString id;
    ZbString label;
    bool is_default;
} ZbPermissionDevice;

// The shell answers with zb_tab_answer_permission_prompt() and the same `request_id`.
typedef struct {
    uint64_t request_id;
    uint32_t permission; // ZbPermission
    // Who asks: the host of the site, or "This page" or "This file".
    ZbString requester;
    // The system does not let the browser use the feature. So the prompt only tells the user this, and its answer
    // decides nothing.
    bool system_denied_notice;
    // After the user allows the permission, the system also asks the user. The prompt tells the user this.
    bool show_os_hint;
    // The devices to choose from, when there is more than one.
    ZbPermissionDevice const* devices;
    size_t device_count;
} ZbPermissionPrompt;

// The same values as Web::HTML::AutoplayPolicy.
typedef enum {
    ZB_AUTOPLAY_ALLOW = 0,
    ZB_AUTOPLAY_BLOCK_AUDIO = 1,
    ZB_AUTOPLAY_BLOCK = 2,
} ZbAutoplayPolicy;

typedef enum {
    ZB_PERMISSION_DECISION_ALLOW = 0,
    ZB_PERMISSION_DECISION_ALLOW_ONCE = 1,
    ZB_PERMISSION_DECISION_BLOCK = 2,
    ZB_PERMISSION_DECISION_ASK = 3,
} ZbPermissionDecision;

// A permission that the user decided for the site, or that the page asked for.
typedef struct {
    uint32_t permission; // ZbPermission
    uint32_t decision;   // ZbPermissionDecision
    // A one-time grant still applies. In the site settings, the user can keep this grant but cannot give a new one.
    bool one_time_grant_is_live;
} ZbSitePermission;

typedef struct {
    ZbString host;
    ZbString kind;
} ZbBlockedResource;

// The settings of the site of the tab's page, as the site settings panel of Ladybird shows them.
typedef struct {
    // A page that is not from a website, for example about:blank or a file, has no settings. Then the other fields are
    // empty.
    bool has_site;
    // The host of the site, for example www.example.com.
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

// What the focused field of the page tells an input method. `enabled` says whether the field takes text. The caret
// position is in device pixels of the page.
typedef struct {
    bool enabled;
    // The field holds sensitive data, for example a password.
    bool sensitive;
    bool has_caret;
    int32_t caret_x;
    int32_t caret_y;
    int32_t caret_width;
    int32_t caret_height;
} ZbInputMethodState;

// A step of a WebAuthn ceremony, for example a sign-in with a passkey.
typedef enum {
    // The user chooses one of `options`: an account to sign in as, or where to create a passkey. `kind` is a
    // ZbPasskeyChoiceKind.
    ZB_PASSKEY_STEP_CHOICE,
    // The user touches a security key or scans `qr_code` with a phone. `kind` is a ZbSecurityKeyPromptKind. The shell
    // answers only when the user cancels.
    ZB_PASSKEY_STEP_SECURITY_KEY,
    // The user enters a PIN. `kind` is a ZbPinPromptReason.
    ZB_PASSKEY_STEP_PIN,
    // Why the ceremony cannot continue. `kind` is a ZbPasskeyMessage. The shell does not answer it.
    ZB_PASSKEY_STEP_MESSAGE,
} ZbPasskeyStep;

typedef enum {
    ZB_PASSKEY_CHOICE_ACCOUNT,
    // The accounts, and a security key as the last option.
    ZB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY,
    // The accounts, for the form field that has focus. The user can continue to type in the field.
    ZB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL,
    // Where to create a passkey.
    ZB_PASSKEY_CHOICE_AUTHENTICATOR,
    // These three offer ways to continue after the system did not confirm the user, or did not read its passkeys.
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
    // The user sets a new PIN for the passkeys that the browser keeps. The PIN has at least ZB_SHORTEST_BROWSER_PIN
    // characters.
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

// The progress of a ceremony with a phone, in a security key step that shows a QR code.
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
    // The site that asks: the ID of the Relying Party, for example example.com.
    ZbString site;
    ZbString const* options;
    size_t option_count;
    // One byte for each module of the square QR code. A nonzero byte is a dark module. There are no bytes when there is
    // no QR code.
    uint8_t const* qr_code;
    size_t qr_code_length;
} ZbPasskeyPrompt;

// Bits of a mask of what the page of a tab does. Each bit stays set for a few seconds after the page stops.
#define ZB_TAB_INDICATOR_PLAYING_AUDIO (1u << 0)
#define ZB_TAB_INDICATOR_USING_LOCATION (1u << 1)
#define ZB_TAB_INDICATOR_USING_MICROPHONE (1u << 2)
#define ZB_TAB_INDICATOR_USING_CAMERA (1u << 3)

// The settings in the Tabs section of about:settings that the interface of the shell follows.
typedef struct {
    uint32_t horizontal_tab_width; // ZbHorizontalTabWidth
    bool vertical_tabs;
    bool vertical_tabs_expanded;
    bool vertical_tabs_expand_on_hover;
    bool vertical_tabs_on_right;
    // The open sidebar holds the toolbar buttons and the location bar. There is no toolbar row.
    bool everything_in_sidebar;
    // The width of the open sidebar, or 0 for the default.
    uint32_t vertical_tabs_width;
    // When the shell starts, it opens the windows and tabs of the last session, not only the pinned tabs.
    bool restore_previous_session;
} ZbTabSettings;

typedef enum {
    ZB_WINDOW_REQUEST_MOVE_TABS = 0,
    ZB_WINDOW_REQUEST_ACTIVATE_TAB = 1,
    ZB_WINDOW_REQUEST_SET_TAB_PINNED = 2,
    ZB_WINDOW_REQUEST_OPEN_WINDOW = 3,
    ZB_WINDOW_REQUEST_CHANGE_WINDOW = 4,
    ZB_WINDOW_REQUEST_REMOVE_WINDOW = 5,
} ZbWindowRequestKind;

// A move of a tab to the window, which may be the tab's own window. `index` is where the tab ends up in the window's
// tabs.
typedef struct {
    ZbTabId tab;
    ZbWindowId window;
    uint32_t index;
} ZbTabMove;

// What an extension asks the shell to do with its windows and tabs, as with tabs.move() or windows.create(). The shell
// does it, reports each window that changed, and then answers with zb_window_request_done().
typedef struct {
    uint64_t id;
    uint32_t kind; // ZbWindowRequestKind
    // The moves of ZB_WINDOW_REQUEST_MOVE_TABS, in order.
    ZbTabMove const* moves;
    size_t move_count;
    // The tab that ZB_WINDOW_REQUEST_ACTIVATE_TAB shows, that ZB_WINDOW_REQUEST_SET_TAB_PINNED pins or unpins, and that
    // ZB_WINDOW_REQUEST_OPEN_WINDOW moves to the new window. 0 for none.
    ZbTabId tab;
    // The window that ZB_WINDOW_REQUEST_CHANGE_WINDOW changes and ZB_WINDOW_REQUEST_REMOVE_WINDOW closes.
    ZbWindowId window;
    bool pinned;
    // The pages that the new window opens. Without pages and a tab, it opens a new tab page.
    ZbString const* urls;
    size_t url_count;
    // Whether the window gets the focus. With no value, a new window gets it.
    bool has_focused;
    bool focused;
    bool has_state;
    uint32_t state; // ZbWindowState
    // The parts of the window's frame that the request gives, in points of the screen, as zb_window_report() has them.
    bool has_left;
    int32_t left;
    bool has_top;
    int32_t top;
    bool has_width;
    int32_t width;
    bool has_height;
    int32_t height;
    bool draw_attention;
    // Whether the new window is a private one.
    bool is_private;
} ZbWindowRequest;

typedef struct {
    void* context;

    // The engine started, or failed to start. After a failure, zb_engine_run() returns immediately.
    void (*ready)(void* context, bool ok, char const* error, size_t error_length);
    // The engine opened a tab by itself, for example for a link with target=_blank. `opener` is 0 for none.
    // The engine puts the tab in the first of these windows that is private exactly when the tab is private: the window
    // of the opener's tab, the focused window, another window. When no window matches, `window` is 0. Then the shell
    // opens a window and puts the tab in it with zb_tab_move_to_window().
    void (*tab_opened)(void* context, ZbTabId tab, ZbTabId opener, ZbWindowId window, bool activate, bool is_private);
    // The engine calls this when the page closed itself, and also after zb_tab_close().
    void (*tab_closed)(void* context, ZbTabId tab);
    void (*title_changed)(void* context, ZbTabId tab, char const* title, size_t title_length);
    void (*url_changed)(void* context, ZbTabId tab, char const* url, size_t url_length);
    void (*loading_changed)(void* context, ZbTabId tab, bool is_loading);
    void (*navigation_changed)(void* context, ZbTabId tab, bool can_go_back, bool can_go_forward);
    // A frame of the tab's page, as BGRA rows of `stride` bytes. When `opaque` is true, ignore the alpha bytes. Frames
    // come through this callback only while there is no remote layer.
    void (*frame)(void* context, ZbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra, bool opaque, double device_pixel_ratio);
    // The favicon of the page as BGRA rows of `stride` bytes. There is no favicon when `bgra` is null.
    void (*favicon_changed)(void* context, ZbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    void (*cursor_changed)(void* context, ZbTabId tab, uint32_t cursor);
    // The URL of the link under the pointer. There is no link under the pointer when `url` is null.
    void (*link_hovered)(void* context, ZbTabId tab, char const* url, size_t url_length);
    // The ID of the CoreAnimation context that the Compositor commits the frames of the pane's tab into. A CALayerHost
    // shows the context by its ID. So the frames reach the screen without going through the shell. `context_id` is 0
    // while there is no context. Then the frames of the main pane come through `frame`.
    void (*remote_layer_changed)(void* context, ZbWindowId window, uint32_t pane, uint32_t context_id);
    void (*context_menu)(void* context, ZbTabId tab, ZbContextMenu const* menu);
    // A <select>, or a text field with a <datalist>, asks the shell to show its options under the rectangle. The shell
    // shows them until the user picks an option or dismisses them. Then it calls zb_tab_select_dropdown_closed(). The
    // shell also hides them when `select_dropdown_closed` comes.
    void (*select_dropdown)(void* context, ZbTabId tab, uint64_t request_id, float x, float y, float width, float height, ZbSelectItem const* items, size_t item_count);
    // The page closed the options. The shell does not report them with zb_tab_select_dropdown_closed().
    void (*select_dropdown_closed)(void* context, ZbTabId tab);
    // The engine asks where to save a download. The shell answers with zb_engine_save_path_chosen() and the same ID.
    // `suggested_path` is an absolute path, or only a file name.
    void (*choose_save_path)(void* context, uint64_t request_id, char const* suggested_path, size_t suggested_path_length);
    void (*download_finished)(void* context, char const* name, size_t name_length, char const* path, size_t path_length);
    void (*error)(void* context, char const* message, size_t message_length);
    // The engine sends the appearance settings when it starts, and again each time they change.
    void (*appearance_settings_changed)(void* context, ZbAppearanceSettings const* settings);
    // The shell answers with zb_tab_dialog_closed().
    void (*dialog)(void* context, ZbTabId tab, uint32_t kind, ZbString message, ZbString default_text);
    // The shell answers with zb_tab_file_picker_closed(). `accept` lists the file types from the accept attribute: MIME
    // types such as "image/png" or "image/*", or extensions such as ".png".
    void (*file_picker)(void* context, ZbTabId tab, bool allow_multiple, ZbString const* accept, size_t accept_count);
    // The page asks for a date or a time for an <input> of `type`: "date", "time", "datetime-local", "month" or "week".
    // The values are in the format of the input. The shell answers with zb_tab_date_picker_closed().
    void (*date_picker)(void* context, ZbTabId tab, ZbString type, ZbString value, ZbString minimum, ZbString maximum);
    // The page asks for a color, starting from `color`, as 0xRRGGBBAA. The shell answers with
    // zb_tab_color_picker_update().
    void (*color_picker)(void* context, ZbTabId tab, uint32_t color);
    // Suggestions for the text of the zb_engine_query_suggestions() call with this ID, best first. More can follow,
    // until `final` is true.
    void (*suggestions)(void* context, uint64_t query_id, ZbSuggestion const* suggestions, size_t suggestion_count, bool final);
    // The answer to zb_engine_query_top_sites() with the same ID.
    void (*top_sites)(void* context, uint64_t request_id, ZbPage const* pages, size_t page_count);
    // The user asked to install an extension from a file. The shell asks the user for the file and passes it to
    // zb_engine_install_extension().
    void (*choose_extension_file)(void* context);
    // The shell answers with zb_engine_answer_extension_prompt().
    void (*extension_prompt)(void* context, ZbExtensionPrompt const* prompt);
    // A message for the user about their extensions.
    void (*notice)(void* context, ZbString title, ZbString text);
    // The engine sends the tab settings when it starts, and again each time they change.
    void (*tab_settings_changed)(void* context, ZbTabSettings const* settings);
    // No scroller of the page took the first step of the touchpad gesture, and the page did not cancel the gesture. So
    // the shell can track it as a swipe through the history of the tab. The tab can go in the direction of `back`.
    void (*swipe_available)(void* context, ZbTabId tab, uint64_t gesture, bool back);
    // `current_match` is the index of the zb_tab_find() match that the page shows, from 0. `match_count` is the number
    // of matches, or -1 while the page does not know it yet.
    void (*find_result)(void* context, ZbTabId tab, uint64_t current_match, int64_t match_count);
    // The result of the script that zb_tab_evaluate() ran with this ID, as a string. There is no text when the result
    // is not a string.
    void (*script_result)(void* context, ZbTabId tab, uint64_t request_id, char const* text, size_t text_length);
    // The answer to zb_tab_request_preview(): a small picture of what the tab's page last showed, as BGRA rows of
    // `stride` bytes. There is no picture when `bgra` is null.
    void (*tab_preview)(void* context, ZbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    // A download started or changed. The engine also calls this when the progress of a running download changes.
    void (*download_changed)(void* context, ZbDownload const* download);
    // The toolbar buttons of the extensions for the active tab of `window`, each time they change. `window` is 0 when no
    // window is open: then the buttons show what the extensions set for every tab. `has_extensions` is true when an
    // extension is loaded, also when it has no button.
    void (*extension_actions_changed)(void* context, ZbWindowId window, ZbExtensionAction const* actions, size_t action_count, bool has_extensions);
    // The popup of an extension opened for `owner_tab`, changed its size, or closed. `width` and `height` are in CSS
    // pixels. Send the input of the popup's page to `popup_tab`, as for a tab. The pane ZB_PANE_EXTENSION_POPUP shows
    // the popup.
    void (*extension_popup)(void* context, uint32_t event, ZbTabId popup_tab, ZbTabId owner_tab, ZbString extension_id, uint32_t width, uint32_t height);
    void (*download_removed)(void* context, uint64_t id);
    // The tab's page asks for a permission. `permission_prompt_cancelled` says that it no longer asks, for example
    // after it navigated away.
    void (*permission_prompt)(void* context, ZbTabId tab, ZbPermissionPrompt const* prompt);
    void (*permission_prompt_cancelled)(void* context, ZbTabId tab, uint64_t request_id);
    void (*input_method_state)(void* context, ZbTabId tab, ZbInputMethodState const* state);
    // `zoom_level` is a factor of the size of the tab's pages. 1 is no zoom.
    void (*zoom_changed)(void* context, ZbTabId tab, double zoom_level);
    // A form control of the page did not accept what the user entered. The shell shows `message` next to the control,
    // at (x, y) in device pixels of the page.
    void (*validation_message)(void* context, ZbTabId tab, int32_t x, int32_t y, char const* message, size_t message_length);
    // The pointer rests on an element with this title, at (x, y) in device pixels of the page. When `text` is null, the
    // pointer left the element.
    void (*tooltip_changed)(void* context, ZbTabId tab, int32_t x, int32_t y, char const* text, size_t text_length);
    // `indicators` is a mask of ZB_TAB_INDICATOR_* bits. The engine calls this each time `indicators` or `muted`
    // changes.
    void (*tab_indicators_changed)(void* context, ZbTabId tab, uint32_t indicators, bool muted);
    // The page wants to open a link with another application, for example a mailto: link. The shell answers with
    // zb_tab_answer_external_url(). `initiator` is the origin of the page that asks, or empty for an opaque origin.
    // `application` is the name of the application, or empty when it is not known.
    void (*external_url_confirmation)(void* context, ZbTabId tab, uint64_t request_id, ZbString url, ZbString initiator, ZbString application);
    // The page wants to read the clipboard. The user allows it with a Paste button at (x, y) in device pixels of the
    // page. The shell answers with zb_tab_answer_paste(). The page can stop asking before the answer.
    void (*paste_confirmation)(void* context, ZbTabId tab, uint64_t request_id, int32_t x, int32_t y);
    void (*paste_confirmation_cancelled)(void* context, ZbTabId tab, uint64_t request_id);
    // The server of the developer tools started and listens on `port`, or it stopped.
    void (*devtools_changed)(void* context, bool enabled, uint16_t port);
    // A step of a WebAuthn ceremony of the tab's page. It replaces the previous step. The shell answers with
    // zb_tab_answer_passkey_prompt().
    void (*passkey_prompt)(void* context, ZbTabId tab, ZbPasskeyPrompt const* prompt);
    // `state` is a ZbPhonePromptState, for the security key step that shows.
    void (*passkey_phone_state)(void* context, ZbTabId tab, uint32_t state);
    // The ceremony continued or ended without the user. The shell removes the step, unless the step is a message.
    void (*passkey_prompt_dismissed)(void* context, ZbTabId tab);
    // The settings of the site of the tab's page, while zb_tab_watch_site_settings() watches them. The engine sends
    // them when the watch starts, and again when the settings or the blocked resources of the page change.
    void (*site_settings)(void* context, ZbTabId tab, ZbSiteSettings const* settings);
    // The answer to zb_tab_take_screenshot() with the same ID, in device pixels. There is no screenshot when `bgra` is
    // null.
    void (*screenshot)(void* context, ZbTabId tab, uint64_t request_id, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    // The engine closed the tab's page to free memory, as it does to a tab that stayed hidden for long or that the user
    // unloaded. The shell keeps the tab, and calls zb_tab_create() with the same ID when the user shows it again. The
    // tab then comes back with its history.
    void (*tab_discarded)(void* context, ZbTabId tab);
    // The user asked about:downloads to open a downloaded file, or with `reveal`, to show it in the file manager.
    void (*open_downloaded_file)(void* context, ZbString path, bool reveal);
    // Outside macOS, the clipboard belongs to the shell's connection to the display, so the engine asks the shell to
    // read and write it. The engine wants the text on the clipboard. The shell answers with zb_engine_clipboard_read()
    // and the same ID.
    void (*read_clipboard)(void* context, uint64_t request_id);
    // The shell puts `data` on the clipboard: a PNG image when `is_png` is true, and UTF-8 text otherwise.
    void (*write_clipboard)(void* context, uint8_t const* data, size_t length, bool is_png);
    // The page shows an image as the cursor over it, in place of the one `cursor_changed` gave: BGRA rows of
    // `width * 4` bytes, not premultiplied, one pixel to a point. The hot spot is in the same pixels.
    void (*image_cursor_changed)(void* context, ZbTabId tab, uint32_t width, uint32_t height, uint8_t const* bgra, int32_t hotspot_x, int32_t hotspot_y);
    // An extension asks the shell to change its windows or tabs. The request and its strings are valid for the call.
    void (*window_request)(void* context, ZbWindowRequest const* request);
} ZbCallbacks;

typedef struct {
    // On macOS, the Contents/MacOS directory of a Ladybird.app. It holds the helper processes of Ladybird. Its
    // ../Resources directory holds the resources. Elsewhere, the bin directory of a Ladybird build or installation. Its
    // ../libexec directory holds the helper processes, and its ../share/Lagom directory the resources.
    char const* ladybird_app_directory;
    char const* profile_directory;
    // More command line options for Ladybird, for example "--devtools".
    char const* const* extra_arguments;
    size_t extra_argument_count;
} ZbConfig;

// Runs the engine on the calling thread until a call to zb_engine_quit(). Returns the exit code of the engine.
ZB_API int zb_engine_run(ZbConfig const* config, ZbCallbacks const* callbacks);
ZB_API void zb_engine_quit(void);

// Returns a new tab ID for zb_tab_create().
ZB_API ZbTabId zb_allocate_tab_id(void);

// The shell tells the engine that a window opened, that it closed, or that it has focus. The shell closes a window only
// after its tabs closed. The tabs of a private window are in the private session. The private session keeps nothing
// after its tabs close.
ZB_API void zb_window_open(ZbWindowId window, bool is_private);
ZB_API void zb_window_close(ZbWindowId window);
ZB_API void zb_window_set_focused(ZbWindowId window);
// The pages of the window render at `refresh_rate` frames a second. On macOS, `display_id` is the CGDirectDisplayID of
// the window's screen, whose display link times the frames.
ZB_API void zb_window_set_display(ZbWindowId window, bool has_display_id, uint64_t display_id, double refresh_rate);

typedef enum {
    ZB_WINDOW_STATE_NORMAL = 0,
    ZB_WINDOW_STATE_MINIMIZED = 1,
    ZB_WINDOW_STATE_MAXIMIZED = 2,
    ZB_WINDOW_STATE_FULLSCREEN = 3,
} ZbWindowState;

// What extensions see of a window, all of it, which the shell reports at each change.
typedef struct {
    bool is_focused;
    // The shell reports that the window closes before it closes the window's tabs, and then reports nothing more.
    bool is_closing;
    uint32_t state; // ZbWindowState
    // The window's frame, in points of the screen.
    int32_t x;
    int32_t y;
    int32_t width;
    int32_t height;
    // The tabs in the order of the tab strip.
    ZbTabId const* tabs;
    size_t tab_count;
    bool has_current_tab;
    // The position in `tabs` of the tab that the window shows.
    uint32_t current_tab_index;
    // The tab that the user moved, when a move made this report, as the order alone cannot always tell which tab moved.
    // 0 for none.
    ZbTabId moved_tab;
} ZbWindowReport;

// Extensions see the window as the report says, from then on. A tab that has no page in the engine, as a tab that it
// unloaded, is in no window for them.
ZB_API void zb_window_report(ZbWindowId window, ZbWindowReport const* report);

// The shell did the request with this ID, or failed to, with `error`. `error` is null when it did. `new_window` is the
// window that ZB_WINDOW_REQUEST_OPEN_WINDOW opened, after its first report, and 0 otherwise.
ZB_API void zb_window_request_done(uint64_t request_id, char const* error, size_t error_length, ZbWindowId new_window);

// These functions resize a pane of the page area together with the window, so that neither one shows before the other.
// 1. Before the shell tells the pane's tab its new size, it calls zb_window_begin_synchronized_resize(). From then on,
//    the engine holds the frames of the page.
// 2. Before the window commits its new size, the shell calls zb_window_await_synchronized_resize_frame(). It waits up
//    to `timeout_ms` for a frame of the page at that size, and returns whether the frame came.
// 3. After the commit, the shell calls zb_window_commit_synchronized_resize(). It releases the frames of the page, and
//    waits up to `timeout_ms` until they show.
ZB_API uint64_t zb_window_begin_synchronized_resize(ZbWindowId window, uint32_t pane);
ZB_API bool zb_window_await_synchronized_resize_frame(ZbWindowId window, uint32_t pane, uint64_t token, uint32_t width, uint32_t height, uint32_t timeout_ms);
ZB_API void zb_window_commit_synchronized_resize(ZbWindowId window, uint32_t pane, uint64_t token, uint32_t timeout_ms);

// Opens a tab in the window. The tab loads `text`, a URL or a search, or the new tab page when `text_length` is 0.
ZB_API void zb_tab_create(ZbTabId tab, ZbWindowId window, char const* text, size_t text_length, uint32_t width, uint32_t height, double device_pixel_ratio, bool active);
// Moves the tab to another window. The tab stays hidden until that window shows it.
ZB_API void zb_tab_move_to_window(ZbTabId tab, ZbWindowId window);
// With `keep_history`, the engine keeps the history of a tab in a normal window, so that the user can reopen the tab.
// The engine then keeps it until zb_tab_restore_closed_history() or zb_tab_forget_closed_history().
ZB_API void zb_tab_close(ZbTabId tab, bool keep_history);
// The engine keeps the back and forward history of a tab of a normal window in the profile under `key`, which is below
// 2^63, from now on. When zb_tab_create() opens a tab whose key has a kept history, the tab comes back with it. So the
// shell keeps the key with the tab in its session, and gives it to the tab again before it opens the tab.
ZB_API void zb_tab_set_history_key(ZbTabId tab, uint64_t key);
// The profile keeps the histories of only these keys, the keys of the shell's session, and deletes the others.
ZB_API void zb_engine_keep_tab_histories(uint64_t const* keys, size_t key_count);
// The tab that zb_tab_create() opens with the ID `tab` comes back with the history of the closed tab.
ZB_API void zb_tab_restore_closed_history(ZbTabId closed_tab, ZbTabId tab);
ZB_API void zb_tab_forget_closed_history(ZbTabId tab);
ZB_API void zb_tab_set_active(ZbTabId tab, bool active);
// Ladybird does not discard a pinned tab.
ZB_API void zb_tab_set_pinned(ZbTabId tab, bool pinned);
// The user asked to unload the tab, which must be hidden. The engine also unloads the other tabs that its process shows,
// so that the process ends. Then `tab_discarded` comes for each tab. If the engine cannot unload the tab, `notice` says
// why.
ZB_API void zb_tab_unload(ZbTabId tab);
ZB_API void zb_tab_set_focused(ZbTabId tab, bool focused);
// Shows the tab in the second pane of the split, beside the active tab. A `tab` of 0 ends the split.
ZB_API void zb_engine_set_split_tab(ZbWindowId window, ZbTabId tab);
// Clicks the toolbar button of the extension for the tab. This opens the popup of the extension, or tells the extension
// about the click.
ZB_API void zb_tab_click_extension_action(ZbTabId tab, char const* extension_id, size_t extension_id_length);
ZB_API void zb_tab_open_extension_options(ZbTabId tab, char const* extension_id, size_t extension_id_length);
ZB_API void zb_engine_set_extension_pinned(char const* extension_id, size_t extension_id_length, bool pinned);
// The shell now shows the popup. From then on, the popup takes input.
ZB_API void zb_engine_extension_popup_shown(ZbTabId popup_tab);
ZB_API void zb_engine_close_extension_popup(ZbTabId owner_tab);
// Asks for the toolbar buttons of the extensions. The answer comes through `extension_actions_changed`.
ZB_API void zb_engine_send_extension_actions(void);
// Asks for a picture of what the tab's page last showed. The answer comes through `tab_preview`.
ZB_API void zb_tab_request_preview(ZbTabId tab);
// Asks for a screenshot of what the tab's page shows, or of the whole page. The answer comes through `screenshot` with
// the same ID.
ZB_API void zb_tab_take_screenshot(ZbTabId tab, uint64_t request_id, bool full_page);
ZB_API void zb_tab_resize(ZbTabId tab, uint32_t width, uint32_t height, double device_pixel_ratio);
// Loads what the user typed: a URL, or a search for the text. The history counts a load `from_location_bar` as a
// direct visit. Ladybird completes only the addresses that the user went to directly.
ZB_API void zb_tab_load(ZbTabId tab, char const* text, size_t text_length, bool from_location_bar);
ZB_API void zb_tab_go_back(ZbTabId tab);
ZB_API void zb_tab_go_forward(ZbTabId tab);
ZB_API void zb_tab_reload(ZbTabId tab);
ZB_API void zb_tab_stop(ZbTabId tab);
// Opens the source of the tab's page in a new tab.
ZB_API void zb_tab_view_source(ZbTabId tab);
// Starts the server of the developer tools if it does not run. Then opens Firefox as its client, for the tab of the
// focused window.
ZB_API void zb_engine_open_devtools(void);
// Stops the server of the developer tools. This also closes its client.
ZB_API void zb_engine_close_devtools(void);
ZB_API void zb_tab_set_muted(ZbTabId tab, bool muted);
// Starts or stops the `site_settings` callbacks for the tab.
ZB_API void zb_tab_watch_site_settings(ZbTabId tab, bool watch);
// These change a setting of the site of the tab's page. Without `has_policy`, autoplay goes back to the default. A
// change to content blocking reloads the page, because content blocking applies while the page loads.
ZB_API void zb_tab_set_site_autoplay(ZbTabId tab, bool has_policy, uint32_t policy);
ZB_API void zb_tab_set_site_force_dark(ZbTabId tab, bool enabled);
ZB_API void zb_tab_set_site_content_blocking(ZbTabId tab, bool enabled);
ZB_API void zb_tab_set_site_permission(ZbTabId tab, uint32_t permission, uint32_t decision);
// Forgets the site's own choices of autoplay, dark mode and permissions.
ZB_API void zb_tab_reset_site_settings(ZbTabId tab);
ZB_API void zb_tab_zoom(ZbTabId tab, uint32_t zoom);
ZB_API void zb_tab_edit(ZbTabId tab, uint32_t command);
ZB_API void zb_tab_mouse_event(ZbTabId tab, ZbMouseEvent const* event);
// A step of a touchpad pinch over the page, centered at (x, y) in device pixels. The scale of the page grows by
// `scale_delta`: 0.1 is 10% more. `continues_gesture` is false for the first step of each pinch.
ZB_API void zb_tab_pinch_event(ZbTabId tab, float x, float y, double scale_delta, uint32_t modifiers, bool continues_gesture);
// Finds the text in the page. The page highlights the matches and shows the first one. `find_result` tells which match
// shows.
ZB_API void zb_tab_find(ZbTabId tab, char const* text, size_t text_length, bool case_sensitive);
ZB_API void zb_tab_find_next(ZbTabId tab);
ZB_API void zb_tab_find_previous(ZbTabId tab);
ZB_API void zb_tab_find_end(ZbTabId tab);
// Runs the script in the top-level document of the page, as its console does. The answer comes through
// `script_result`.
ZB_API void zb_tab_evaluate(ZbTabId tab, uint64_t request_id, char const* script, size_t script_length);
ZB_API void zb_tab_key_event(ZbTabId tab, ZbKeyEvent const* event);
// Does the action that the user picked from the last context menu of the tab.
ZB_API void zb_tab_context_menu_action(ZbTabId tab, uint32_t action, uint32_t argument);
// The user clicked an item of an extension in the tab's last context menu, with the ZbModifiers that were held.
ZB_API void zb_tab_click_extension_menu_item(ZbTabId tab, uint64_t item_id, uint32_t modifiers);
// The user picked the item with this ID from the options, or none when `has_item` is false.
ZB_API void zb_tab_select_dropdown_closed(ZbTabId tab, uint64_t request_id, bool has_item, uint32_t item_id);

// Answers the tab's dialog: whether the user accepted it, and for a prompt, the text that the user typed.
ZB_API void zb_tab_dialog_closed(ZbTabId tab, bool accepted, char const* text, size_t text_length);
// An input method composes text in the focused field of the page. zb_tab_set_marked_text() gives the text so far,
// which shows as marked. zb_tab_commit_text() gives the text that replaces it. zb_tab_unmark_text() ends the
// composition and keeps the marked text.
ZB_API void zb_tab_set_marked_text(ZbTabId tab, char const* text, size_t text_length);
ZB_API void zb_tab_commit_text(ZbTabId tab, char const* text, size_t text_length);
ZB_API void zb_tab_unmark_text(ZbTabId tab);
// The shell shows the permission prompt. The shell can call this more than once, for example when the tab shows again.
ZB_API void zb_tab_permission_prompt_shown(ZbTabId tab, uint64_t request_id);
// Answers the permission prompt. If the prompt offered devices, `device_id` is the device that the user allowed.
// `open_system_settings` opens the privacy settings of the system, for the "Open Settings" button of a system notice.
ZB_API void zb_tab_answer_permission_prompt(ZbTabId tab, uint64_t request_id, uint32_t outcome, char const* device_id, size_t device_id_length, bool open_system_settings);
// Answers a step of a WebAuthn ceremony with `choice`, the index of the chosen option, or with the PIN. When `answered`
// is false, there is no answer, for example because the user cancelled.
ZB_API void zb_tab_answer_passkey_prompt(ZbTabId tab, uint64_t request_id, bool answered, uint32_t choice, char const* pin, size_t pin_length);
// Whether the user lets the page open its link with another application.
ZB_API void zb_tab_answer_external_url(ZbTabId tab, uint64_t request_id, bool accepted);
// Whether the user lets the page read the clipboard.
ZB_API void zb_tab_answer_paste(ZbTabId tab, uint64_t request_id, bool accepted);
// The files that the user picked, as absolute paths, or none when the user cancelled.
ZB_API void zb_tab_file_picker_closed(ZbTabId tab, ZbString const* paths, size_t path_count);
// The value that the user picked, in the format of the input, or none when `has_value` is false.
ZB_API void zb_tab_date_picker_closed(ZbTabId tab, bool has_value, char const* value, size_t value_length);
// The color that the user is choosing, as 0xRRGGBBAA, or none when `has_color` is false. `closed` ends the picking.
ZB_API void zb_tab_color_picker_update(ZbTabId tab, bool has_color, uint32_t color, bool closed);

// Where to save the download that `choose_save_path` asked about. When `path` is null, the engine does not save it.
ZB_API void zb_engine_save_path_chosen(uint64_t request_id, char const* path, size_t path_length);

// The text on the clipboard, for the `read_clipboard` request with this ID. `text` is null when the clipboard holds no
// text.
ZB_API void zb_engine_clipboard_read(uint64_t request_id, char const* text, size_t text_length);

// Asks for suggestions for the text that the user typed in the location bar. The suggestions come from the history,
// the pages of the browser, and the search engine. The answer comes through `suggestions` with the same ID. A new
// query replaces the last one.
ZB_API void zb_engine_query_suggestions(uint64_t query_id, char const* text, size_t text_length);
ZB_API void zb_engine_cancel_suggestions(void);
// Asks for the sites that the user visits most, with one page for each site. The answer comes through `top_sites` with
// the same ID.
ZB_API void zb_engine_query_top_sites(uint64_t request_id, size_t limit);

// Installs the packed extension in the file. First this shows a prompt, and it installs only after the user accepts.
ZB_API void zb_engine_install_extension(char const* path, size_t path_length);
ZB_API void zb_engine_answer_extension_prompt(uint32_t kind, uint64_t request_id, bool accepted);

// Tells the engine whether the appearance of the system is dark. Pages follow it, unless the settings say otherwise.
// Call this on the main thread, because it also reads the colors of the system.
ZB_API void zb_engine_set_system_appearance(bool dark);
// Changes the setting for when the bookmarks bar shows.
ZB_API void zb_engine_set_show_bookmarks_bar(uint32_t show);
// Applies the action to the download. Then `download_changed` or `download_removed` reports the result.
ZB_API void zb_engine_download_action(uint64_t id, uint32_t action);
// Sends each download that the engine knows through `download_changed`.
ZB_API void zb_engine_send_downloads(void);
ZB_API void zb_engine_set_tab_settings(ZbTabSettings const* settings);
// Returns the accent color of the user as 0xRRGGBBAA. Call this on the main thread.
ZB_API uint32_t zb_system_accent_color(void);

#ifdef __cplusplus
}
#endif
