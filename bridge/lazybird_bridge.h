/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

/*
 * The C interface between the GPUI shell of Lazybird and the Ladybird engine.
 *
 * The engine runs on its own thread, in the event loop of Ladybird. lb_engine_run() enters the loop. It returns only
 * after a call to lb_engine_quit(). All other functions can be called from any thread, unless their comment says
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

#if defined(_WIN32) && defined(lazybird_bridge_EXPORTS)
#    define LB_API __declspec(dllexport)
#elif defined(_WIN32)
#    define LB_API
#else
#    define LB_API __attribute__((visibility("default")))
#endif

typedef uint64_t LbTabId;
// The shell chooses the ID of a window and gives it to lb_window_open(). Each window shows its own tabs, in its own
// page hosts.
typedef uint64_t LbWindowId;

typedef enum {
    LB_PANE_MAIN = 0,
    LB_PANE_SPLIT = 1,
    LB_PANE_EXTENSION_POPUP = 2,
    LB_PANE_EXTENSION_SIDEBAR = 3,
} LbPane;

// The same bits as Web::UIEvents::KeyModifier.
enum {
    LB_MOD_ALT = 1 << 0,
    LB_MOD_CTRL = 1 << 1,
    LB_MOD_SHIFT = 1 << 2,
    LB_MOD_SUPER = 1 << 3,
};

// The same bits as Web::UIEvents::MouseButton.
enum {
    LB_BUTTON_PRIMARY = 1 << 0,
    LB_BUTTON_SECONDARY = 1 << 1,
    LB_BUTTON_MIDDLE = 1 << 2,
    LB_BUTTON_BACKWARD = 1 << 3,
    LB_BUTTON_FORWARD = 1 << 4,
};

typedef enum {
    LB_MOUSE_DOWN = 0,
    LB_MOUSE_UP = 1,
    LB_MOUSE_MOVE = 2,
    LB_MOUSE_LEAVE = 3,
    LB_MOUSE_WHEEL = 4,
    // The press of the buttons ends without a release, as when the window takes the drag that the press started.
    LB_MOUSE_CANCEL = 5,
} LbMouseEventType;

typedef struct {
    uint32_t type; // LbMouseEventType
    float x;
    float y;
    uint32_t button;  // The button that changed, for a press or a release.
    uint32_t buttons; // Every button held after the event.
    uint32_t modifiers;
    uint32_t click_count;
    float wheel_delta_x; // Positive scrolls right.
    float wheel_delta_y; // Positive scrolls down.
    bool wheel_is_precise;
    uint32_t wheel_phase; // LbWheelPhase
    // The touchpad gesture that this wheel event is a step of, or 0 for none. `swipe_available` uses the same ID.
    uint64_t gesture;
    // While the pointer is locked: how far the mouse moved, in device pixels. The position is then the one where the lock
    // began.
    bool has_locked_movement;
    float locked_movement_x;
    float locked_movement_y;
} LbMouseEvent;

// The same values as Web::ScrollGesturePhase.
typedef enum {
    // A mouse wheel. It makes no gesture.
    LB_WHEEL_PHASE_NONE = 0,
    // The fingers are on the touchpad.
    LB_WHEEL_PHASE_ONGOING = 1,
    // The fingers flicked and lifted. The scrolling continues by itself.
    LB_WHEEL_PHASE_MOMENTUM = 2,
    LB_WHEEL_PHASE_ENDED = 3,
} LbWheelPhase;

// Files dragged from outside the browser over the page.
typedef enum {
    LB_DRAG_ENTER = 0,
    LB_DRAG_MOVE = 1,
    LB_DRAG_LEAVE = 2,
    LB_DRAG_DROP = 3,
} LbDragEventType;

typedef enum {
    LB_KEY_DOWN = 0,
    LB_KEY_UP = 1,
} LbKeyEventType;

typedef struct {
    uint32_t type; // LbKeyEventType
    uint32_t modifiers;
    bool repeat;
    // The key as GPUI names it: "a", "enter", "left", "f5", ...
    char const* key;
    size_t key_length;
    // The text that the key types, or none.
    char const* text;
    size_t text_length;
} LbKeyEvent;

typedef enum {
    LB_CURSOR_ARROW = 0,
    LB_CURSOR_HAND,
    LB_CURSOR_IBEAM,
    LB_CURSOR_CROSSHAIR,
    LB_CURSOR_RESIZE_HORIZONTAL,
    LB_CURSOR_RESIZE_VERTICAL,
    LB_CURSOR_RESIZE_DIAGONAL_TLBR,
    LB_CURSOR_RESIZE_DIAGONAL_BLTR,
    LB_CURSOR_RESIZE_COLUMN,
    LB_CURSOR_RESIZE_ROW,
    LB_CURSOR_OPEN_HAND,
    LB_CURSOR_CLOSED_HAND,
    LB_CURSOR_NOT_ALLOWED,
    LB_CURSOR_HIDDEN,
    LB_CURSOR_DRAG_COPY,
    LB_CURSOR_DRAG_LINK,
    LB_CURSOR_VERTICAL_IBEAM,
} LbCursor;

typedef enum {
    LB_ZOOM_IN = 0,
    LB_ZOOM_OUT = 1,
    LB_ZOOM_RESET = 2,
} LbZoom;

typedef enum {
    LB_EDIT_CUT = 0,
    LB_EDIT_COPY = 1,
    LB_EDIT_PASTE = 2,
    LB_EDIT_SELECT_ALL = 3,
    LB_EDIT_UNDO = 4,
    LB_EDIT_REDO = 5,
} LbEditCommand;

typedef enum {
    LB_MEDIA_KEY_PLAY_PAUSE = 0,
    LB_MEDIA_KEY_NEXT_TRACK = 1,
    LB_MEDIA_KEY_PREVIOUS_TRACK = 2,
    LB_MEDIA_KEY_STOP = 3,
} LbMediaKey;

// A string that is not null-terminated. `characters` is null for none.
typedef struct {
    char const* characters;
    size_t length;
} LbString;

typedef enum {
    LB_CONTEXT_MENU_PAGE = 0,
    LB_CONTEXT_MENU_LINK = 1,
    LB_CONTEXT_MENU_IMAGE = 2,
    LB_CONTEXT_MENU_MEDIA = 3,
} LbContextMenuKind;

typedef enum {
    LB_EXTENSION_MENU_ITEM_NORMAL = 0,
    LB_EXTENSION_MENU_ITEM_CHECKBOX = 1,
    LB_EXTENSION_MENU_ITEM_RADIO = 2,
    LB_EXTENSION_MENU_ITEM_SEPARATOR = 3,
} LbExtensionMenuItemType;

// A menu of the browser that extensions add items to.
typedef enum {
    LB_EXTENSION_MENU_OF_TAB = 0,
    LB_EXTENSION_MENU_OF_BUTTON = 1,
    LB_EXTENSION_MENU_OF_BOOKMARK = 2,
    LB_EXTENSION_MENU_OF_PAGE_ACTION = 3,
    // The items for the Tools menu alone, of an extension without a button.
    LB_EXTENSION_MENU_OF_TOOLS = 4,
} LbExtensionMenuOwner;

// An item that an extension adds to a context menu. lb_tab_click_extension_menu_item() clicks it by its ID.
typedef struct {
    // The items of an extension follow each other, and each item follows its parent.
    LbString extension_id;
    LbString extension_name;
    uint64_t id;
    bool has_parent;
    uint64_t parent_id;
    uint32_t type; // LbExtensionMenuItemType
    LbString title;
    bool enabled;
    bool checked;
    // The icon as PNG data, or none. An icon that is not decoded yet comes later through `extension_menu_icons_changed`.
    uint8_t const* icon_png;
    size_t icon_png_length;
} LbExtensionMenuItem;

// The shell shows the menu and passes the item that the user picks to lb_tab_context_menu_action(). The engine then
// acts on the element that the menu opened on.
typedef struct {
    uint32_t kind; // LbContextMenuKind
    // Where the user asked for the menu, relative to the page.
    float x;
    float y;
    bool is_editable;
    // Text is selected, which can be only white space. `selected_text` has its white space collapsed, and is none when
    // nothing is left.
    bool has_selection;
    LbString selected_text;
    // The selected text as a URL, or none when the text is not a URL.
    LbString selected_url;
    // The label for a search of the selected text, for example "Search DuckDuckGo for “text”". It is none when there is
    // no search engine.
    LbString search_label;
    LbString misspelled_word;
    LbString const* spelling_guesses;
    size_t spelling_guess_count;
    // The link under the pointer. For an image, this is the link that contains the image.
    LbString link_url;
    // The kind of link: "Link", "Email Address" or "Phone Number".
    LbString link_noun;
    // The URL of the image or of the media.
    LbString source_url;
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
    // Names the menu to lb_tab_hide_extension_menu() and in `extension_menu_changed`.
    uint64_t extension_menu_id;
    LbExtensionMenuItem const* extension_items;
    size_t extension_item_count;
    // The extension whose page the menu is for put its own items in the menu, with menus.overrideContext(). Its items come
    // first, without a submenu of its name. It is none otherwise.
    LbString overriding_extension;
    // The extension wants none of the browser's items.
    bool hides_browser_items;
    // The text that LB_CONTEXT_MENU_LOOK_UP shows the definition of. It is none when there is no such text, and outside
    // macOS, which alone has a dictionary to show.
    LbString look_up_text;
} LbContextMenu;

// lb_tab_context_menu_action() ignores a value after the last one here, so the check there names the last one.
typedef enum {
    LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_TAB = 0,
    LB_CONTEXT_MENU_COPY_LINK,
    LB_CONTEXT_MENU_DOWNLOAD_LINK,
    LB_CONTEXT_MENU_SAVE_LINK_AS,
    LB_CONTEXT_MENU_OPEN_SOURCE_IN_NEW_TAB,
    LB_CONTEXT_MENU_OPEN_SOURCE,
    LB_CONTEXT_MENU_COPY_SOURCE_URL,
    LB_CONTEXT_MENU_SAVE_SOURCE_AS,
    LB_CONTEXT_MENU_COPY_IMAGE,
    LB_CONTEXT_MENU_OPEN_SELECTED_URL_IN_NEW_TAB,
    LB_CONTEXT_MENU_SEARCH_SELECTION,
    // `argument` is the index in `spelling_guesses`.
    LB_CONTEXT_MENU_REPLACE_MISSPELLING,
    LB_CONTEXT_MENU_IGNORE_SPELLING,
    LB_CONTEXT_MENU_LEARN_SPELLING,
    LB_CONTEXT_MENU_MEDIA_TOGGLE_PLAY,
    LB_CONTEXT_MENU_MEDIA_TOGGLE_MUTE,
    LB_CONTEXT_MENU_MEDIA_TOGGLE_CONTROLS,
    LB_CONTEXT_MENU_MEDIA_TOGGLE_LOOP,
    LB_CONTEXT_MENU_MEDIA_TOGGLE_PICTURE_IN_PICTURE,
    LB_CONTEXT_MENU_MEDIA_TOGGLE_FULLSCREEN,
    LB_CONTEXT_MENU_INSPECT_ELEMENT,
    // The link arrives after the menu opens. The engine copies it when it arrives, if it did not before the action.
    LB_CONTEXT_MENU_COPY_LINK_TO_HIGHLIGHT,
    // `argument` is the speed in hundredths of the normal speed.
    LB_CONTEXT_MENU_MEDIA_SET_PLAYBACK_RATE,
    // Ignored in a private window.
    LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_WINDOW,
    // Opens a new private window, also from a private window.
    LB_CONTEXT_MENU_OPEN_LINK_IN_PRIVATE_WINDOW,
    // The engine answers with the `dictionary_lookup` callback.
    LB_CONTEXT_MENU_LOOK_UP,
} LbContextMenuAction;

typedef enum {
    LB_SELECT_ITEM_OPTION = 0,
    // The label of a group. The options of the group follow it, with `in_group` set.
    LB_SELECT_ITEM_GROUP = 1,
    LB_SELECT_ITEM_SEPARATOR = 2,
    // A suggestion from the <datalist> of a text field. The user can pick it or continue to type.
    LB_SELECT_ITEM_SUGGESTION = 3,
} LbSelectItemKind;

typedef struct {
    uint32_t kind; // LbSelectItemKind
    // The ID that lb_tab_select_dropdown_closed() uses for the item.
    uint32_t id;
    bool selected;
    bool disabled;
    bool in_group;
    LbString label;
    LbString value;
} LbSelectItem;

typedef enum {
    LB_DIALOG_ALERT = 0,
    LB_DIALOG_CONFIRM = 1,
    LB_DIALOG_PROMPT = 2,
    // The page asks the user to confirm before they leave it, because they can lose data.
    LB_DIALOG_BEFORE_UNLOAD = 3,
} LbDialogKind;

typedef enum {
    LB_PAGE_QUESTION_DIALOG = 0,
    LB_PAGE_QUESTION_DATE_PICKER = 1,
    LB_PAGE_QUESTION_FILE_PICKER = 2,
    LB_PAGE_QUESTION_COLOR_PICKER = 3,
} LbPageQuestion;

typedef enum {
    // A web address, as the user typed it.
    LB_SUGGESTION_URL = 0,
    // One of the browser's own pages, such as about:settings.
    LB_SUGGESTION_BROWSER_PAGE = 1,
    LB_SUGGESTION_HISTORY = 2,
    LB_SUGGESTION_BOOKMARK = 3,
    LB_SUGGESTION_SEARCH = 4,
    // There is no search engine. So the suggestion offers to choose one, instead of a search.
    LB_SUGGESTION_CHOOSE_SEARCH_ENGINE = 5,
    // A web address that the search engine suggests.
    LB_SUGGESTION_REMOTE_URL = 6,
    // Text for an extension, after its keyword. Only an LbOmnibox makes these.
    LB_SUGGESTION_EXTENSION = 7,
} LbSuggestionKind;

typedef struct {
    uint32_t kind; // LbSuggestionKind
    // The text to give to lb_tab_load() when the user picks the suggestion.
    LbString text;
    // The text that the location bar shows: the URL in a form that people read, or the search.
    LbString display_text;
    // The title of a page, or the text of a suggestion that is not a page. It can be none.
    LbString title;
    // The text under the title, or none.
    LbString subtitle;
    // The omnibox reads these fields to order the suggestions, and to choose the one that Enter goes to. They are those
    // of Ladybird's AutocompleteSuggestion.
    int32_t relevance;
    bool can_be_inline_completed;
    bool can_be_automatically_selected;
    bool is_verbatim;
    bool is_visited_host;
    // The favicon of the page as PNG data, or none.
    uint8_t const* favicon_png;
    size_t favicon_png_length;
} LbSuggestion;

// The user types the keyword and a space in the location bar to give text to the extension.
typedef struct {
    // Names the extension until it reloads.
    uint64_t extension_load;
    LbString keyword;
    // What the extension does with the text.
    LbString description;
    bool runs_in_private_windows;
} LbExtensionKeyword;

typedef struct {
    uint64_t id;
    // The text after the keyword.
    LbString content;
    LbString description;
    bool is_deletable;
} LbExtensionSuggestion;

typedef enum {
    // The engine reads the text as an address if it can, and searches for it otherwise.
    LB_LOCATION_BAR_DESTINATION_URL = 0,
    LB_LOCATION_BAR_DESTINATION_SEARCH = 1,
} LbLocationBarDestination;

// The address of a page, and what the shell shows of it.
typedef struct {
    // What the shell loads, copies and saves.
    LbString url;
    // The URL as a person reads it: the domain in Unicode, unless it could pass for another, and percent-encoded text
    // decoded. The location bar shows it while the user edits.
    LbString address_text;
    // `address_text` shortened, for example without the scheme. The location bar shows it while the user does not edit.
    LbString display_text;
    // The host, with the port if the URL has one, and without a user name. It is empty for a page that has no host.
    LbString host;
    // The page came over plain HTTP from another machine.
    bool is_insecure;
} LbPageAddress;

// A page from the history.
typedef struct {
    LbString url;
    // The host without "www.", with the port if the URL has one.
    LbString site_key;
    LbString title;
    // The favicon of the page as PNG data, or none when the page has no favicon.
    uint8_t const* favicon_png;
    size_t favicon_png_length;
} LbPage;

// A page of a tab's session history that the tab can go back or forward to.
typedef struct {
    // The step to give to lb_tab_go_to_history_step().
    int32_t step;
    LbString url;
    // The title that the history knows for the page, or none. Private windows record no history, so their entries have
    // no title.
    LbString title;
} LbSessionHistoryEntry;

typedef enum {
    LB_EXTENSION_PROMPT_INSTALL = 0,
    LB_EXTENSION_PROMPT_PERMISSIONS = 1,
} LbExtensionPromptKind;

typedef struct {
    bool is_heading;
    LbString text;
} LbPromptLine;

// The engine asks the user this before it installs an extension or gives it more permissions. All strings are plain
// text.
typedef struct {
    uint32_t kind; // LbExtensionPromptKind
    uint64_t request_id;
    LbString title;
    // The version, for an install.
    LbString subtitle;
    LbString intro;
    LbPromptLine const* lines;
    size_t line_count;
    LbString notice;
    // The label of the button that accepts the prompt.
    LbString accept_label;
} LbExtensionPrompt;

// The same values as WebView::ThemePreference.
typedef enum {
    LB_THEME_PREFERENCE_SYSTEM = 0,
    LB_THEME_PREFERENCE_LIGHT = 1,
    LB_THEME_PREFERENCE_DARK = 2,
} LbThemePreference;

// The same values as WebView::ShowBookmarksBar.
typedef enum {
    LB_SHOW_BOOKMARKS_BAR_ALWAYS = 0,
    LB_SHOW_BOOKMARKS_BAR_NEVER = 1,
    LB_SHOW_BOOKMARKS_BAR_ON_HOVER = 2,
    LB_SHOW_BOOKMARKS_BAR_ON_NEW_TAB_PAGE = 3,
} LbShowBookmarksBar;

// The settings in the Appearance section of about:settings. The interface of the shell follows them.
typedef struct {
    uint32_t interface_theme;      // LbThemePreference
    uint32_t website_color_scheme; // LbThemePreference
    // The name of the Ladybird color theme that tints the interface, as the settings name it: "neutral", "harbor", ...
    LbString color_theme;
    uint32_t show_bookmarks_bar; // LbShowBookmarksBar
    bool show_home_button;
} LbAppearanceSettings;

// The same values as WebView::FileDownloader::DownloadStatus.
typedef enum {
    LB_DOWNLOAD_IN_PROGRESS = 0,
    LB_DOWNLOAD_PAUSED = 1,
    LB_DOWNLOAD_COMPLETED = 2,
    LB_DOWNLOAD_CANCELED = 3,
    LB_DOWNLOAD_FAILED = 4,
} LbDownloadStatus;

typedef struct {
    uint64_t id;
    LbString url;
    // The path where the download saves the file.
    LbString path;
    uint32_t status; // LbDownloadStatus
    // Tells the user how far the download is, or why it failed.
    LbString status_text;
    uint64_t downloaded_size;
    // The size of the file in bytes, or -1 while the size is not known.
    int64_t total_size;
    // The download speed, or 0 while it is not known.
    uint64_t bytes_per_second;
    bool can_resume;
    bool can_retry;
    // When the download started, in seconds since the Unix epoch.
    int64_t created_time;
} LbDownload;

typedef enum {
    LB_DOWNLOAD_PAUSE = 0,
    LB_DOWNLOAD_RESUME = 1,
    LB_DOWNLOAD_CANCEL = 2,
    LB_DOWNLOAD_RETRY = 3,
    // Forgets a download that has ended.
    LB_DOWNLOAD_REMOVE = 4,
} LbDownloadAction;

// The same values as WebView::ExtensionButton. An extension can have both buttons.
typedef enum {
    LB_EXTENSION_BUTTON_ACTION = 0,
    LB_EXTENSION_BUTTON_PAGE_ACTION = 1,
} LbExtensionButton;

// A toolbar button of an extension, as it shows for the active tab. Without `has_button`, it is an extension that has no
// button but has items for the Tools menu, which only LB_EXTENSION_MENU_OF_TOOLS shows.
typedef struct {
    LbString id;
    bool has_button;
    uint32_t button; // LbExtensionButton
    LbString name;
    // The tooltip of the button.
    LbString title;
    LbString badge_text;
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
} LbExtensionAction;

// An extension whose sidebar the user can show in the window, with lb_tab_toggle_extension_sidebar().
typedef struct {
    LbString id;
    LbString name;
} LbExtensionSidebarChoice;

typedef enum {
    LB_EXTENSION_POPUP_OPEN = 0,
    LB_EXTENSION_POPUP_RESIZE = 1,
    LB_EXTENSION_POPUP_CLOSE = 2,
} LbExtensionPopupEvent;

// The same values as WebView::HorizontalTabMinWidthPreset.
typedef enum {
    LB_HORIZONTAL_TAB_WIDTH_SMALL = 0,
    LB_HORIZONTAL_TAB_WIDTH_MEDIUM = 1,
    LB_HORIZONTAL_TAB_WIDTH_LARGE = 2,
} LbHorizontalTabWidth;

typedef enum {
    LB_PERMISSION_CAMERA = 0,
    LB_PERMISSION_GEOLOCATION = 1,
    LB_PERMISSION_MICROPHONE = 2,
    LB_PERMISSION_NOTIFICATIONS = 3,
} LbPermission;

// LB_PERMISSION_DISMISSED and LB_PERMISSION_IGNORED leave the permission undecided.
typedef enum {
    LB_PERMISSION_ALLOW_ALWAYS = 0,
    LB_PERMISSION_ALLOW_ONCE = 1,
    LB_PERMISSION_BLOCK = 2,
    LB_PERMISSION_DISMISSED = 3,
    LB_PERMISSION_IGNORED = 4,
} LbPermissionOutcome;

typedef struct {
    LbString id;
    LbString label;
    bool is_default;
} LbPermissionDevice;

// The shell answers with lb_tab_answer_permission_prompt() and the same `request_id`.
typedef struct {
    uint64_t request_id;
    uint32_t permission; // LbPermission
    // Who asks: the host of the site, or "This page" or "This file".
    LbString requester;
    // The system does not let the browser use the feature. So the prompt only tells the user this, and its answer
    // decides nothing.
    bool system_denied_notice;
    // After the user allows the permission, the system also asks the user. The prompt tells the user this.
    bool show_os_hint;
    // The devices to choose from, when there is more than one.
    LbPermissionDevice const* devices;
    size_t device_count;
} LbPermissionPrompt;

// The same values as Web::HTML::AutoplayPolicy.
typedef enum {
    LB_AUTOPLAY_ALLOW = 0,
    LB_AUTOPLAY_BLOCK_AUDIO = 1,
    LB_AUTOPLAY_BLOCK = 2,
} LbAutoplayPolicy;

typedef enum {
    LB_PERMISSION_DECISION_ALLOW = 0,
    LB_PERMISSION_DECISION_ALLOW_ONCE = 1,
    LB_PERMISSION_DECISION_BLOCK = 2,
    LB_PERMISSION_DECISION_ASK = 3,
} LbPermissionDecision;

// A permission that the user decided for the site, or that the page asked for.
typedef struct {
    uint32_t permission; // LbPermission
    uint32_t decision;   // LbPermissionDecision
    // A one-time grant still applies. In the site settings, the user can keep this grant but cannot give a new one.
    bool one_time_grant_is_live;
} LbSitePermission;

typedef struct {
    LbString host;
    LbString kind;
} LbBlockedResource;

// The settings of the site of the tab's page, as the site settings panel of Ladybird shows them.
typedef struct {
    // A page that is not from a website, for example about:blank or a file, has no settings. Then the other fields are
    // empty.
    bool has_site;
    // The host of the site, for example www.example.com.
    LbString host;
    // The serialized origin of the site, for example https://www.example.com. The functions that change a setting take
    // it back.
    LbString origin;
    // The page came over a connection that others on the network can read.
    bool insecure;
    uint32_t autoplay;         // LbAutoplayPolicy that applies to the site
    uint32_t default_autoplay; // LbAutoplayPolicy that applies to sites without a choice of their own
    bool autoplay_is_site_choice;
    bool force_dark;
    bool can_force_dark;
    bool content_blocking;
    bool can_toggle_content_blocking;
    LbBlockedResource const* blocked_resources;
    size_t blocked_resource_count;
    LbSitePermission const* permissions;
    size_t permission_count;
    // The site has a choice of its own that lb_tab_reset_site_settings() would forget.
    bool can_reset;
} LbSiteSettings;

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
} LbInputMethodState;

// A step of a WebAuthn ceremony, for example a sign-in with a passkey.
typedef enum {
    // The user chooses one of `options`: an account to sign in as, or where to create a passkey. `kind` is a
    // LbPasskeyChoiceKind.
    LB_PASSKEY_STEP_CHOICE,
    // The user touches a security key or scans `qr_code` with a phone. `kind` is a LbSecurityKeyPromptKind. The shell
    // answers only when the user cancels.
    LB_PASSKEY_STEP_SECURITY_KEY,
    // The user enters a PIN. `kind` is a LbPinPromptReason.
    LB_PASSKEY_STEP_PIN,
    // Why the ceremony cannot continue. `kind` is a LbPasskeyMessage. The shell does not answer it.
    LB_PASSKEY_STEP_MESSAGE,
} LbPasskeyStep;

typedef enum {
    LB_PASSKEY_CHOICE_ACCOUNT,
    // The accounts, and a security key as the last option.
    LB_PASSKEY_CHOICE_ACCOUNT_OR_SECURITY_KEY,
    // The accounts, for the form field that has focus. The user can continue to type in the field.
    LB_PASSKEY_CHOICE_ACCOUNT_FOR_FORM_CONTROL,
    // Where to create a passkey.
    LB_PASSKEY_CHOICE_AUTHENTICATOR,
    // These three offer ways to continue after the system did not confirm the user, or did not read its passkeys.
    LB_PASSKEY_CHOICE_OTHER_WAYS_TO_SIGN_IN,
    LB_PASSKEY_CHOICE_OTHER_WAYS_TO_CREATE,
    LB_PASSKEY_CHOICE_PASSKEYS_NOT_READ,
} LbPasskeyChoiceKind;

typedef enum {
    LB_SECURITY_KEY_SIGN_IN,
    LB_SECURITY_KEY_CREATE_PASSKEY,
} LbSecurityKeyPromptKind;

typedef enum {
    LB_PIN_SECURITY_KEY_REQUIRED,
    LB_PIN_SECURITY_KEY_WRONG,
    // The user sets a new PIN for the passkeys that the browser keeps. The PIN has at least LB_SHORTEST_BROWSER_PIN
    // characters.
    LB_PIN_NEW_BROWSER_PIN,
    LB_PIN_BROWSER_PIN_REQUIRED,
    LB_PIN_BROWSER_PIN_WRONG,
} LbPinPromptReason;

#define LB_SHORTEST_BROWSER_PIN 6

typedef enum {
    LB_PASSKEY_MESSAGE_SECURITY_KEY_HAS_NO_PASSKEY,
    LB_PASSKEY_MESSAGE_SECURITY_KEY_ALREADY_HAS_PASSKEY,
    LB_PASSKEY_MESSAGE_SECURITY_KEY_PIN_BLOCKED,
    LB_PASSKEY_MESSAGE_SECURITY_KEY_NOT_SUPPORTED,
    LB_PASSKEY_MESSAGE_PHONE_HAS_NO_PASSKEY,
    LB_PASSKEY_MESSAGE_PHONE_ALREADY_HAS_PASSKEY,
    LB_PASSKEY_MESSAGE_PHONE_NOT_SUPPORTED,
} LbPasskeyMessage;

// The progress of a ceremony with a phone, in a security key step that shows a QR code.
typedef enum {
    LB_PHONE_SHOWS_QR_CODE,
    LB_PHONE_BLUETOOTH_IS_OFF,
    LB_PHONE_BLUETOOTH_IS_NOT_ALLOWED,
    LB_PHONE_NO_BLUETOOTH,
    LB_PHONE_CONNECTING,
    LB_PHONE_WAITING_FOR_USER,
} LbPhonePromptState;

typedef struct {
    uint64_t request_id;
    uint32_t step; // LbPasskeyStep
    uint32_t kind;
    // The site that asks: the ID of the Relying Party, for example example.com.
    LbString site;
    LbString const* options;
    size_t option_count;
    // One byte for each module of the square QR code. A nonzero byte is a dark module. There are no bytes when there is
    // no QR code.
    uint8_t const* qr_code;
    size_t qr_code_length;
} LbPasskeyPrompt;

// Bits of a mask of what the page of a tab does. Each bit stays set for a few seconds after the page stops.
#define LB_TAB_INDICATOR_PLAYING_AUDIO (1u << 0)
#define LB_TAB_INDICATOR_USING_LOCATION (1u << 1)
#define LB_TAB_INDICATOR_USING_MICROPHONE (1u << 2)
#define LB_TAB_INDICATOR_USING_CAMERA (1u << 3)
#define LB_TAB_INDICATOR_SHARING_DISPLAY (1u << 4)

typedef enum {
    LB_SHARED_DISPLAY_SCREEN = 0,
    LB_SHARED_DISPLAY_WINDOW,
} LbSharedDisplayKind;

// A screen or a window that the page of a tab captures.
typedef struct {
    uint32_t kind; // LbSharedDisplayKind
    // The name of the screen or the title of the window, which can be empty.
    LbString label;
} LbSharedDisplay;

// The settings in the Tabs section of about:settings that the interface of the shell follows.
typedef struct {
    uint32_t horizontal_tab_width; // LbHorizontalTabWidth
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
} LbTabSettings;

// A search engine that the user can choose for the location bar.
typedef struct {
    LbString name;
    // The engine suggests searches while the user types in the location bar.
    bool has_suggestions;
} LbSearchEngine;

// A filter list of the content blocker that comes with Ladybird.
typedef struct {
    LbString identifier;
    LbString name;
    LbString description;
    bool enabled;
} LbFilterList;

// The settings that the shell's welcome screen shows, besides the appearance and tab settings.
typedef struct {
    // The user finished the welcome screen, which then shows no more.
    bool first_run_complete;
    LbSearchEngine const* search_engines;
    size_t search_engine_count;
    // Empty when the location bar does not search.
    LbString search_engine;
    bool search_suggestions;
    bool content_blocking;
    // The lists that come with Ladybird, without those for one language.
    LbFilterList const* filter_lists;
    size_t filter_list_count;
} LbWelcomeSettings;

typedef enum {
    LB_WINDOW_REQUEST_MOVE_TABS = 0,
    LB_WINDOW_REQUEST_ACTIVATE_TAB = 1,
    LB_WINDOW_REQUEST_SET_TAB_PINNED = 2,
    LB_WINDOW_REQUEST_OPEN_WINDOW = 3,
    LB_WINDOW_REQUEST_CHANGE_WINDOW = 4,
    LB_WINDOW_REQUEST_REMOVE_WINDOW = 5,
} LbWindowRequestKind;

// A move of a tab to the window, which may be the tab's own window. `index` is where the tab ends up in the window's
// tabs.
typedef struct {
    LbTabId tab;
    LbWindowId window;
    uint32_t index;
} LbTabMove;

// What an extension asks the shell to do with its windows and tabs, as with tabs.move() or windows.create(). The shell
// does it, reports each window that changed, and then answers with lb_window_request_done().
typedef struct {
    uint64_t id;
    uint32_t kind; // LbWindowRequestKind
    // The moves of LB_WINDOW_REQUEST_MOVE_TABS, in order.
    LbTabMove const* moves;
    size_t move_count;
    // The tab that LB_WINDOW_REQUEST_ACTIVATE_TAB shows, that LB_WINDOW_REQUEST_SET_TAB_PINNED pins or unpins, and that
    // LB_WINDOW_REQUEST_OPEN_WINDOW moves to the new window. 0 for none.
    LbTabId tab;
    // The window that LB_WINDOW_REQUEST_CHANGE_WINDOW changes and LB_WINDOW_REQUEST_REMOVE_WINDOW closes.
    LbWindowId window;
    bool pinned;
    // The pages that the new window opens. Without pages and a tab, it opens a new tab page.
    LbString const* urls;
    size_t url_count;
    // Whether the window gets the focus. With no value, a new window gets it.
    bool has_focused;
    bool focused;
    bool has_state;
    uint32_t state; // LbWindowState
    // The parts of the window's frame that the request gives, in points of the screen, as lb_window_report() has them.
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
    // The text before the page's title in the title of the window.
    bool has_title_preface;
    LbString title_preface;
    // The shell calls lb_tab_allow_scripts_to_close() for the tabs that the new window opens, but not for a moved tab.
    bool allow_scripts_to_close;
} LbWindowRequest;

typedef enum {
    // A page asks to show its video in a picture-in-picture window. The shell opens a window of `width` by `height`
    // that floats above the other windows, and shows the remote layer `context_id` in it, or else the frames of `tab`.
    // Input to the window's page goes to `tab`, as for a tab, and so does the window's size, with lb_tab_resize().
    LB_PICTURE_IN_PICTURE_OPEN = 0,
    // The video changed its shape. The window takes the new size.
    LB_PICTURE_IN_PICTURE_RESIZE = 1,
    LB_PICTURE_IN_PICTURE_REMOTE_LAYER = 2,
    // The user asked to watch the video in its tab again. The shell brings `owner_tab` and its window to the front. The
    // window closes with LB_PICTURE_IN_PICTURE_CLOSE.
    LB_PICTURE_IN_PICTURE_BACK_TO_TAB = 3,
    // The page handled the press of the primary button. A drag of a press that the page did not claim moves the window.
    LB_PICTURE_IN_PICTURE_PRESS_HANDLED = 4,
    LB_PICTURE_IN_PICTURE_CLOSE = 5,
} LbPictureInPictureEvent;

typedef struct {
    uint32_t event; // LbPictureInPictureEvent
    LbTabId tab;
    // The tab of the page that shows the video.
    LbTabId owner_tab;
    // For LB_PICTURE_IN_PICTURE_OPEN and LB_PICTURE_IN_PICTURE_RESIZE, in CSS pixels. The window keeps the aspect
    // ratio of `width` and `height`, between the minimum and the maximum size.
    uint32_t width;
    uint32_t height;
    uint32_t minimum_width;
    uint32_t minimum_height;
    uint32_t maximum_width;
    uint32_t maximum_height;
    // For LB_PICTURE_IN_PICTURE_OPEN and LB_PICTURE_IN_PICTURE_REMOTE_LAYER. 0 while there is no remote layer: then the
    // frames of `tab` come through `frame`.
    uint32_t context_id;
    // For LB_PICTURE_IN_PICTURE_PRESS_HANDLED. The page cancelled the press, as its media controls do to scrub.
    bool page_claimed_press;
} LbPictureInPicture;

// Text of the page to show the definition of, drawn as the page draws it.
typedef struct {
    LbString text;
    // Without a style, the shell draws the text in the system's font.
    bool has_style;
    LbString font_family;
    // A CSS font weight, from 1 to 1000.
    uint16_t weight;
    bool italic;
    // In points of the screen, with the zoom of the page.
    float point_size;
    // The optical size that the page draws the font with, or 0 for the font's own.
    float optical_size;
    // The start of the text's baseline, in device pixels of the page.
    int32_t x;
    int32_t y;
} LbDictionaryLookup;

// The states of an LbAccessibilityNode. Which node has the focus comes with `accessibility_focus`.
enum {
    LB_ACCESSIBILITY_DISABLED = 1 << 0,
    LB_ACCESSIBILITY_SELECTED = 1 << 1,
    LB_ACCESSIBILITY_EDITABLE = 1 << 2,
    LB_ACCESSIBILITY_MULTI_LINE = 1 << 3,
    LB_ACCESSIBILITY_PASSWORD = 1 << 4,
    LB_ACCESSIBILITY_READ_ONLY = 1 << 5,
    LB_ACCESSIBILITY_REQUIRED = 1 << 6,
    LB_ACCESSIBILITY_INVALID = 1 << 7,
    LB_ACCESSIBILITY_MULTI_SELECTABLE = 1 << 8,
    LB_ACCESSIBILITY_VISITED = 1 << 9,
    // A script listens for clicks on the node, so a press does something even where its role promises nothing.
    LB_ACCESSIBILITY_HAS_CLICK_LISTENER = 1 << 10,
};

// The same values as Ladybird's AccessibilityNodeData::CheckedState, ExpandedState and PressedState: 0 where the state
// doesn't apply.
typedef enum {
    LB_ACCESSIBILITY_TRISTATE_NOT_APPLICABLE = 0,
    LB_ACCESSIBILITY_TRISTATE_OFF = 1,
    LB_ACCESSIBILITY_TRISTATE_ON = 2,
    LB_ACCESSIBILITY_TRISTATE_MIXED = 3,
} LbAccessibilityTristate;

// A node of a page's accessibility tree, as Ladybird's AccessibilityNodeData has it.
typedef struct {
    int64_t id;
    int64_t parent_id; // -1 for the root
    int64_t const* child_ids;
    size_t child_count;
    // An ARIA role, such as "button", or "text leaf" for text, or "document" for the root.
    LbString role;
    LbString name;
    LbString description;
    LbString value;
    // A link's URL.
    LbString url;
    LbString keybinding;
    // In CSS pixels, relative to the top-left of the nearest ancestor that has bounds, and the root's to the viewport.
    // A node without bounds has all four at 0.
    int32_t x;
    int32_t y;
    int32_t width;
    int32_t height;
    uint32_t states;            // LB_ACCESSIBILITY_* bits
    uint8_t checked;            // LbAccessibilityTristate
    uint8_t expanded;           // LbAccessibilityTristate, with OFF for collapsed
    uint8_t pressed;            // LbAccessibilityTristate
    int32_t heading_level;      // 0 for no heading
    int32_t hierarchical_level; // 0 for none
    // A slider's, progress bar's or meter's values, when the has_ bits say so.
    bool has_numeric_value;
    bool has_minimum_value;
    bool has_maximum_value;
    bool has_value_step;
    double numeric_value;
    double minimum_value;
    double maximum_value;
    double value_step;
    // For a table: its counts of rows and columns, or -1. For a row: its index, or -1. For a cell: its column and spans.
    int32_t table_row_count;
    int32_t table_column_count;
    int32_t table_row_index;
    int32_t cell_column_index;
    int32_t row_span;
    int32_t column_span;
} LbAccessibilityNode;

// What lb_tab_accessibility_action() does to a node.
typedef enum {
    // Clicks it, as a press of a button does.
    LB_ACCESSIBILITY_ACTION_PRESS = 0,
    // Focuses it, or shows a focus ring on it when it can't take focus, and scrolls it into view.
    LB_ACCESSIBILITY_ACTION_FOCUS = 1,
    LB_ACCESSIBILITY_ACTION_SCROLL_INTO_VIEW = 2,
    // Sets a slider to `number`.
    LB_ACCESSIBILITY_ACTION_SET_VALUE = 3,
    // Replaces the text of a text field with `text`.
    LB_ACCESSIBILITY_ACTION_SET_TEXT = 4,
    // Replaces the selected text of a text field with `text`.
    LB_ACCESSIBILITY_ACTION_REPLACE_SELECTED_TEXT = 5,
    // Selects the text of a text field from `selection_start` to `selection_end`, in UTF-16 code units.
    LB_ACCESSIBILITY_ACTION_SET_TEXT_SELECTION = 6,
} LbAccessibilityAction;

typedef struct {
    void* context;

    // The engine started, or failed to start. After a failure, lb_engine_run() returns immediately.
    void (*ready)(void* context, bool ok, char const* error, size_t error_length);
    // The engine opened a tab by itself, for example for a link with target=_blank. `opener` is 0 for none.
    // The engine puts the tab in the first of these windows that is private exactly when the tab is private: the window
    // of the opener's tab, the focused window, another window. When no window matches, `window` is 0. Then the shell
    // opens a window and puts the tab in it with lb_tab_move_to_window().
    void (*tab_opened)(void* context, LbTabId tab, LbTabId opener, LbWindowId window, bool activate, bool is_private);
    // The engine calls this when the page closed itself, and also after lb_tab_close().
    void (*tab_closed)(void* context, LbTabId tab);
    void (*title_changed)(void* context, LbTabId tab, char const* title, size_t title_length);
    void (*url_changed)(void* context, LbTabId tab, LbPageAddress const* address);
    void (*loading_changed)(void* context, LbTabId tab, bool is_loading);
    void (*navigation_changed)(void* context, LbTabId tab, bool can_go_back, bool can_go_forward);
    // A frame of the tab's page, as BGRA rows of `stride` bytes. When `opaque` is true, ignore the alpha bytes. Frames
    // come through this callback only while there is no remote layer.
    void (*frame)(void* context, LbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra, bool opaque, double device_pixel_ratio);
    // The favicon of the page as BGRA rows of `stride` bytes. There is no favicon when `bgra` is null.
    void (*favicon_changed)(void* context, LbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    void (*cursor_changed)(void* context, LbTabId tab, uint32_t cursor);
    // The URL of the link under the pointer. There is no link under the pointer when `url` is null.
    void (*link_hovered)(void* context, LbTabId tab, char const* url, size_t url_length);
    // The ID of the CoreAnimation context that the Compositor commits the frames of the pane's tab into. A CALayerHost
    // shows the context by its ID. So the frames reach the screen without going through the shell. `context_id` is 0
    // while there is no context. Then the frames of the main pane come through `frame`.
    void (*remote_layer_changed)(void* context, LbWindowId window, uint32_t pane, uint32_t context_id);
    void (*context_menu)(void* context, LbTabId tab, LbContextMenu const* menu);
    // A <select>, or a text field with a <datalist>, asks the shell to show its options under the rectangle. The shell
    // shows them until the user picks an option or dismisses them. Then it calls lb_tab_select_dropdown_closed(). The
    // shell also hides them when `select_dropdown_closed` comes.
    void (*select_dropdown)(void* context, LbTabId tab, uint64_t request_id, float x, float y, float width, float height, LbSelectItem const* items, size_t item_count);
    // The page closed the options. The shell does not report them with lb_tab_select_dropdown_closed().
    void (*select_dropdown_closed)(void* context, LbTabId tab);
    // The engine asks where to save a download. The shell answers with lb_engine_save_path_chosen() and the same ID.
    // `suggested_path` is an absolute path, or only a file name.
    void (*choose_save_path)(void* context, uint64_t request_id, char const* suggested_path, size_t suggested_path_length);
    void (*download_finished)(void* context, char const* name, size_t name_length, char const* path, size_t path_length);
    void (*error)(void* context, char const* message, size_t message_length);
    // The engine sends the appearance settings when it starts, and again each time they change.
    void (*appearance_settings_changed)(void* context, LbAppearanceSettings const* settings);
    // The shell answers with lb_tab_dialog_closed(). `frame_origin` is the origin of the document that asks, when it is
    // not the origin of the tab's page, and empty when that origin is opaque. It is null when the page itself asks.
    void (*dialog)(void* context, LbTabId tab, uint32_t kind, LbString frame_origin, LbString message, LbString default_text);
    // The shell answers with lb_tab_file_picker_closed(). `accept` lists the file types from the accept attribute: MIME
    // types such as "image/png" or "image/*", or extensions such as ".png".
    void (*file_picker)(void* context, LbTabId tab, bool allow_multiple, LbString const* accept, size_t accept_count);
    // The page asks for a date or a time for an <input> of `type`: "date", "time", "datetime-local", "month" or "week".
    // The values are in the format of the input. The shell answers with lb_tab_date_picker_closed().
    void (*date_picker)(void* context, LbTabId tab, LbString type, LbString value, LbString minimum, LbString maximum);
    // The page asks for a color, starting from `color`, as 0xRRGGBBAA. The shell answers with
    // lb_tab_color_picker_update() and the same picker ID.
    void (*color_picker)(void* context, LbTabId tab, uint64_t picker_id, uint32_t color);
    // Suggestions for the text of the lb_engine_query_suggestions() call with this ID, best first. More can follow,
    // until `final` is true.
    void (*suggestions)(void* context, uint64_t query_id, LbSuggestion const* suggestions, size_t suggestion_count, bool final);
    // The answer to lb_engine_query_top_sites() with the same ID.
    void (*top_sites)(void* context, uint64_t request_id, LbPage const* pages, size_t page_count);
    // The user asked to install an extension from a file. The shell asks the user for the file and passes it to
    // lb_engine_install_extension().
    void (*choose_extension_file)(void* context);
    // The shell answers with lb_engine_answer_extension_prompt().
    void (*extension_prompt)(void* context, LbExtensionPrompt const* prompt);
    // A message for the user about their extensions.
    void (*notice)(void* context, LbString title, LbString text);
    // The engine sends the tab settings when it starts, and again each time they change.
    void (*tab_settings_changed)(void* context, LbTabSettings const* settings);
    // No scroller of the page took the first step of the touchpad gesture, and the page did not cancel the gesture. So
    // the shell can track it as a swipe through the history of the tab. The tab can go in the direction of `back`.
    void (*swipe_available)(void* context, LbTabId tab, uint64_t gesture, bool back);
    // `current_match` is the index of the lb_tab_find() match that the page shows, from 0. `match_count` is the number
    // of matches, or -1 while the page does not know it yet.
    void (*find_result)(void* context, LbTabId tab, uint64_t current_match, int64_t match_count);
    // The result of the script that lb_tab_evaluate() ran with this ID, as a string. There is no text when the result
    // is not a string, or when the script throws.
    void (*script_result)(void* context, LbTabId tab, uint64_t request_id, char const* text, size_t text_length);
    // The answer to lb_tab_request_preview(): a small picture of what the tab's page last showed, as BGRA rows of
    // `stride` bytes. There is no picture when `bgra` is null.
    void (*tab_preview)(void* context, LbTabId tab, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    // A download started or changed. The engine also calls this when the progress of a running download changes.
    void (*download_changed)(void* context, LbDownload const* download);
    // The toolbar buttons of the extensions for the active tab of `window`, each time they change. `window` is 0 when no
    // window is open: then the buttons show what the extensions set for every tab. Only extensions that may run in the
    // window have a button there. `has_extensions` is true when such an extension is loaded, also when it has no button.
    void (*extension_actions_changed)(void* context, LbWindowId window, LbExtensionAction const* actions, size_t action_count, bool has_extensions);
    // The popup of an extension opened for `owner_tab`, changed its size, or closed. `width` and `height` are in CSS
    // pixels. Send the input of the popup's page to `popup_tab`, as for a tab. The pane LB_PANE_EXTENSION_POPUP shows
    // the popup.
    void (*extension_popup)(void* context, uint32_t event, LbTabId popup_tab, LbTabId owner_tab, LbString extension_id, uint32_t width, uint32_t height);
    void (*download_removed)(void* context, uint64_t id);
    // The tab's page asks for a permission. `permission_prompt_cancelled` says that it no longer asks, for example
    // after it navigated away.
    void (*permission_prompt)(void* context, LbTabId tab, LbPermissionPrompt const* prompt);
    void (*permission_prompt_cancelled)(void* context, LbTabId tab, uint64_t request_id);
    void (*input_method_state)(void* context, LbTabId tab, LbInputMethodState const* state);
    // `zoom_level` is a factor of the size of the tab's pages. 1 is no zoom.
    void (*zoom_changed)(void* context, LbTabId tab, double zoom_level);
    // A form control of the page did not accept what the user entered. The shell shows `message` next to the control,
    // at (x, y) in device pixels of the page.
    void (*validation_message)(void* context, LbTabId tab, int32_t x, int32_t y, char const* message, size_t message_length);
    // The pointer rests on an element with this title, at (x, y) in device pixels of the page. When `text` is null, the
    // pointer left the element.
    void (*tooltip_changed)(void* context, LbTabId tab, int32_t x, int32_t y, char const* text, size_t text_length);
    // `indicators` is a mask of LB_TAB_INDICATOR_* bits. The engine calls this each time `indicators` or `muted`
    // changes.
    void (*tab_indicators_changed)(void* context, LbTabId tab, uint32_t indicators, bool muted);
    // The page wants to open a link with another application, for example a mailto: link. The shell answers with
    // lb_tab_answer_external_url(). `initiator` is the origin of the page that asks, or empty for an opaque origin.
    // `application` is the name of the application, or empty when it is not known.
    void (*external_url_confirmation)(void* context, LbTabId tab, uint64_t request_id, LbString url, LbString initiator, LbString application);
    // The page wants to read the clipboard. The user allows it with a Paste button at (x, y) in device pixels of the
    // page. The shell answers with lb_tab_answer_paste(). The page can stop asking before the answer.
    void (*paste_confirmation)(void* context, LbTabId tab, uint64_t request_id, int32_t x, int32_t y);
    void (*paste_confirmation_cancelled)(void* context, LbTabId tab, uint64_t request_id);
    // The server of the developer tools started and listens on `port`, or it stopped.
    void (*devtools_changed)(void* context, bool enabled, uint16_t port);
    // A step of a WebAuthn ceremony of the tab's page. It replaces the previous step. The shell answers with
    // lb_tab_answer_passkey_prompt().
    void (*passkey_prompt)(void* context, LbTabId tab, LbPasskeyPrompt const* prompt);
    // `state` is a LbPhonePromptState, for the security key step that shows.
    void (*passkey_phone_state)(void* context, LbTabId tab, uint32_t state);
    // The ceremony continued or ended without the user. The shell removes the step, unless the step is a message.
    void (*passkey_prompt_dismissed)(void* context, LbTabId tab);
    // The settings of the site of the tab's page, while lb_tab_watch_site_settings() watches them. The engine sends
    // them when the watch starts, and again when the settings or the blocked resources of the page change.
    void (*site_settings)(void* context, LbTabId tab, LbSiteSettings const* settings);
    // The answer to lb_tab_take_screenshot() with the same ID, in device pixels. There is no screenshot when `bgra` is
    // null.
    void (*screenshot)(void* context, LbTabId tab, uint64_t request_id, uint32_t width, uint32_t height, size_t stride, uint8_t const* bgra);
    // The engine closed the tab's page to free memory, as it does to a tab that stayed hidden for long or that the user
    // unloaded. The shell keeps the tab, and calls lb_tab_create() with the same ID when the user shows it again. The
    // tab then comes back with its history.
    void (*tab_discarded)(void* context, LbTabId tab);
    // The user asked about:downloads to open a downloaded file, or with `reveal`, to show it in the file manager.
    void (*open_downloaded_file)(void* context, LbString path, bool reveal);
    // Outside macOS, the clipboard belongs to the shell's connection to the display, so the engine asks the shell to
    // read and write it. The engine wants the text on the clipboard, and what write_clipboard() put there with it. The
    // shell answers with lb_engine_clipboard_read() and the same ID.
    void (*read_clipboard)(void* context, uint64_t request_id);
    // The shell puts `data` on the clipboard: a PNG image when `is_png` is true, and UTF-8 text otherwise.
    // `web_custom_data` is what the page copied with the text under types of its own, or null. Only the shell may read
    // it back: other applications must not see it.
    void (*write_clipboard)(void* context, uint8_t const* data, size_t length, bool is_png, uint8_t const* web_custom_data, size_t web_custom_data_length);
    // The page shows an image as the cursor over it, in place of the one `cursor_changed` gave: BGRA rows of
    // `width * 4` bytes, not premultiplied, one pixel to a point. The hot spot is in the same pixels.
    void (*image_cursor_changed)(void* context, LbTabId tab, uint32_t width, uint32_t height, uint8_t const* bgra, int32_t hotspot_x, int32_t hotspot_y);
    // An extension asks the shell to change its windows or tabs. The request and its strings are valid for the call.
    void (*window_request)(void* context, LbWindowRequest const* request);
    // The color of the page's canvas changed, as 0xRRGGBBAA. Before the page paints, it is the canvas color of the
    // theme. The shell fills the page area with it where the page has no frame, as while the window grows.
    void (*page_background_changed)(void* context, LbTabId tab, uint32_t color);
    // A picture-in-picture window opens, changes or closes. The update is valid for the call.
    void (*picture_in_picture)(void* context, LbPictureInPicture const* update);
    // The answer to lb_tab_query_session_history(): the pages that the tab can go to in the direction of `back`, the
    // nearest first.
    void (*session_history)(void* context, LbTabId tab, bool back, LbSessionHistoryEntry const* entries, size_t entry_count);
    // The user clicked a notification of the tab's page, or an extension showed the tab, such as its options page. The
    // shell brings the tab and its window to the front.
    void (*show_tab)(void* context, LbTabId tab);
    // What the tab shares changed. The engine calls this before it sets LB_TAB_INDICATOR_SHARING_DISPLAY, and with no
    // displays once the indicator goes off. The displays are valid for the call.
    void (*display_sharing_changed)(void* context, LbTabId tab, LbSharedDisplay const* displays, size_t display_count);
    // The page that a new tab of a normal window opens: about:newtab, or the page of an extension, or the page that the
    // user chose in Ladybird's settings. The engine sends it when it starts, and again each time it changes. A new tab of
    // a private window always opens about:newtab.
    void (*new_tab_page_changed)(void* context, LbString url);
    // An extension made the tab the current tab of its window, with tabs.update(). The shell shows the tab, without
    // bringing its window to the front.
    void (*activate_tab)(void* context, LbTabId tab);
    // A server asks for a user name and password, for a page of the tab or a part of it. The shell answers with
    // lb_tab_answer_authentication(). The engine asks one at a time, and cancels a request that is no longer needed with
    // authentication_cancelled. `origin` is the origin of the server. `other_site` is true when the server is of another
    // site than the page of the tab. `not_private` is true when the connection to it is not secure.
    void (*authentication)(void* context, LbTabId tab, uint64_t request_id, LbString origin, bool other_site, bool not_private);
    void (*authentication_cancelled)(void* context, LbTabId tab, uint64_t request_id);
    // The answer to lb_tab_look_up() or to LB_CONTEXT_MENU_LOOK_UP: the shell shows the definition of the text over it.
    // The lookup is valid for the call. The engine does not answer when there is no text to look up.
    void (*dictionary_lookup)(void* context, LbTabId tab, LbDictionaryLookup const* lookup);
    // The page asks to lock the pointer, with `locked`, or its lock ended. The shell holds the pointer and answers with
    // lb_tab_pointer_captured(), or refuses with lb_tab_exit_pointer_lock(). The shell names `host` to the user: the host
    // of the page that locks the pointer, empty for an opaque origin, and always empty when `locked` is false.
    void (*pointer_lock_changed)(void* context, LbTabId tab, bool locked, LbString host);
    // An extension opened its sidebar in `window`. The sidebar's page is `sidebar_tab`: send its size and input to it, as
    // for a tab. The pane LB_PANE_EXTENSION_SIDEBAR shows the sidebar that is visible. Once the sidebar is in the
    // window, the shell calls lb_extension_sidebar_placed(). `name` is the extension's name.
    void (*extension_sidebar_opened)(void* context, LbWindowId window, LbTabId sidebar_tab, LbString extension_id, LbString name);
    // The sidebar shows or hides, as when the user switches to a tab without the sidebar of a tab. A window shows one
    // sidebar at a time. A sidebar starts visible.
    void (*extension_sidebar_visibility)(void* context, LbTabId sidebar_tab, bool visible);
    void (*extension_sidebar_closed)(void* context, LbTabId sidebar_tab);
    // The extensions whose sidebar the user can show in `window`, for its active tab, each time they may have changed.
    void (*extension_sidebars_changed)(void* context, LbWindowId window, LbExtensionSidebarChoice const* choices, size_t choice_count);
    // The tab's accessibility tree, after lb_tab_request_accessibility_tree(), and each change to it from then on. With
    // `whole_tree`, `nodes` are every node of the tree, in tree order, and replace the tree that the shell holds.
    // Otherwise, they are the nodes that are new or changed, and `removed_ids` are those no longer in the tree. The
    // nodes are valid for the call.
    void (*accessibility_tree)(void* context, LbTabId tab, bool whole_tree, int64_t root_id, LbAccessibilityNode const* nodes, size_t node_count, int64_t const* removed_ids, size_t removed_count);
    // The node that has the focus changed, after the tree that holds it.
    void (*accessibility_focus)(void* context, LbTabId tab, int64_t node_id);
    // A live region of the page changed. The shell has the assistive technology announce `text`, at once when
    // `assertive`, and after what it says now otherwise.
    void (*accessibility_announcement)(void* context, LbTabId tab, LbString text, bool assertive);
    // The engine sends the welcome settings when it starts, and again each time they change. The settings are valid for
    // the call.
    void (*welcome_settings_changed)(void* context, LbWelcomeSettings const* settings);
    // The process of the tab's page crashed, with `crashed`, or was stopped for its memory use, with `out_of_memory` too.
    // The tab has an empty page then, and the shell shows what happened over it. When the tab shows a page again, as
    // after lb_tab_reload(), `crashed` is false.
    void (*page_crash_changed)(void* context, LbTabId tab, bool crashed, bool out_of_memory);
    // The bookmarks of the profile, once before `ready` and then after each change. `items` is JSON, as Ladybird's
    // BookmarkStore::serialize_items() makes it. The icons that it names came through `bookmark_icon` before.
    void (*bookmarks_changed)(void* context, LbString items);
    // An icon that bookmarks name with `hash`, as PNG data. It comes only once.
    void (*bookmark_icon)(void* context, LbString hash, uint8_t const* png, size_t png_length);
    // An open about:bookmarks page asks for something that needs a window: `newFolder`, `showContextMenu` or
    // `exportBookmarks`. `data` is the JSON of the message of Ladybird's page.
    void (*bookmarks_page_message)(void* context, uint64_t page_id, LbString name, LbString data);
    // The page or the frame that asked is gone. The shell closes the question of this kind, and gives no answer.
    void (*question_withdrawn)(void* context, LbTabId tab, uint32_t kind); // LbPageQuestion
    // The answer to lb_tab_ask_to_close(). With `may_close`, the shell closes the tab with lb_tab_close(). Otherwise, the
    // user chose to stay on the page.
    void (*close_answered)(void* context, LbTabId tab, bool may_close);
    // An extension chose the tab that becomes active when `tab` closes while it is active. 0 when none is chosen anymore.
    void (*tab_successor_changed)(void* context, LbTabId tab, LbTabId successor);
    // An extension changed its items in the open menu with the ID, with menus.refresh(). `items` are all its items in
    // that menu now, valid for the call. The items that stay keep their IDs. This is also the answer to
    // lb_tab_open_extension_menu(), once for each extension that has items in the menu.
    void (*extension_menu_changed)(void* context, LbTabId tab, uint64_t menu_id, LbString extension_id, LbExtensionMenuItem const* items, size_t item_count);
    // The extension that asked for more permissions stopped, or its page closed. The shell closes the prompt of
    // LB_EXTENSION_PROMPT_PERMISSIONS with this ID, and gives no answer.
    void (*extension_permission_prompt_withdrawn)(void* context, uint64_t request_id);
    // The answer to lb_history_query(). `pages` is a JSON array of objects with a `url`, a `title` and the time of the
    // last visit as `visited`.
    void (*history_pages)(void* context, uint64_t request_id, LbString pages);
    // The user removed pages from the history. `urls` is a JSON array of them. With `cleared`, the user cleared all pages
    // visited since the time `since`. lb_history_apply() does not cause this.
    void (*history_removed)(void* context, LbString urls, bool cleared, int64_t since);
    // What the history knows about the page at an address. This is the answer to lb_engine_query_site_details(), with the
    // address as it was asked for, and `page` is null when the address is not a URL. It also comes when a page outside
    // private windows gets its favicon, once for the page's URL and once for each URL that redirected to it.
    void (*site_details)(void* context, LbString address, LbPage const* page);
    // An extension asks to reopen the closed tab or window with this ID in lb_engine_set_closed_sessions(), or the one that
    // closed last when `closed_session` is 0. The shell answers with lb_closed_session_reopened().
    void (*reopen_closed_session)(void* context, uint64_t request_id, uint64_t closed_session);
    // An extension asks that the user can no longer reopen the closed tab or, with `is_window`, the closed window.
    // `window` is the open window that the tab closed in, or 0 when that window is gone. The shell does nothing when it is
    // another window, and answers with lb_closed_session_forgotten().
    void (*forget_closed_session)(void* context, uint64_t request_id, uint64_t closed_session, bool is_window, LbWindowId window);
    // The colors that an extension gave the window, by their names in WebExtensions, each as [red, green, blue, alpha].
    // The JSON object can also have a `color_scheme`, "light" or "dark". It is empty when the window has its own colors.
    void (*extension_colors_changed)(void* context, LbWindowId window, LbString colors);
    // The keywords of all extensions, for lb_omnibox_set_extension_keywords().
    void (*extension_keywords_changed)(void* context, LbExtensionKeyword const* keywords, size_t keyword_count);
    // All that the extension suggests so far for the lb_tab_extension_input_changed() call with this query ID.
    void (*extension_suggestions)(void* context, LbTabId tab, uint64_t extension_load, uint64_t query_id, LbExtensionSuggestion const* suggestions, size_t suggestion_count);
    // These items of the open menu with the ID have an icon now. Nothing else about them changed.
    void (*extension_menu_icons_changed)(void* context, LbTabId tab, uint64_t menu_id, LbExtensionMenuItem const* items, size_t item_count);
} LbCallbacks;

typedef struct {
    // On macOS, the Contents/MacOS directory of a Ladybird.app. It holds the helper processes of Ladybird. Its
    // ../Resources directory holds the resources. Elsewhere, the bin directory of a Ladybird build or installation. Its
    // ../libexec directory holds the helper processes, and its ../share/Lagom directory the resources.
    char const* ladybird_app_directory;
    char const* profile_directory;
    // More command line options for Ladybird, for example "--devtools".
    char const* const* extra_arguments;
    size_t extra_argument_count;
    // The browser's own keyboard shortcuts, which no extension gets by default. They are written as in the manifest of
    // an extension, for example "Ctrl+Shift+T", where Ctrl is the Command key on macOS and MacCtrl its Control key.
    char const* const* browser_shortcuts;
    size_t browser_shortcut_count;
} LbConfig;

// Runs the engine on the calling thread until a call to lb_engine_quit(). Returns the exit code of the engine.
LB_API int lb_engine_run(LbConfig const* config, LbCallbacks const* callbacks);
// Returns whether the engine runs. If so, lb_engine_run() returns once the engine saved its data.
LB_API bool lb_engine_quit(void);

// Returns a new tab ID for lb_tab_create().
LB_API LbTabId lb_allocate_tab_id(void);

// The shell tells the engine that a window opened, that it closed, or that it has focus. The shell closes a window only
// after its tabs closed. The tabs of a private window are in the private session. The private session keeps nothing
// after its tabs close.
LB_API void lb_window_open(LbWindowId window, bool is_private);
LB_API void lb_window_close(LbWindowId window);
// The bridge keeps what extensions stored on a normal window from the report that it closes until one of these calls. The
// first gives it to the window that takes the place of the closed one, after the first lb_window_report() of that window.
LB_API void lb_window_restore_closed(LbWindowId closed_window, LbWindowId window);
LB_API void lb_window_forget_closed(LbWindowId closed_window);
LB_API void lb_window_set_focused(LbWindowId window);
// The pages of the window render at `refresh_rate` frames a second. On macOS, `display_id` is the CGDirectDisplayID of
// the window's screen, whose display link times the frames. `screen_width` and `screen_height` are the size of the part
// of the screen that windows can use, in CSS pixels. A picture-in-picture window takes its size from them.
LB_API void lb_window_set_display(LbWindowId window, bool has_display_id, uint64_t display_id, double refresh_rate, uint32_t screen_width, uint32_t screen_height);

typedef enum {
    LB_WINDOW_STATE_NORMAL = 0,
    LB_WINDOW_STATE_MINIMIZED = 1,
    LB_WINDOW_STATE_MAXIMIZED = 2,
    LB_WINDOW_STATE_FULLSCREEN = 3,
} LbWindowState;

// What extensions see of a window, all of it, which the shell reports at each change.
typedef struct {
    bool is_focused;
    // The shell reports that the window closes before it closes the window's tabs, and then reports nothing more.
    bool is_closing;
    uint32_t state; // LbWindowState
    // The window's frame, in points of the screen.
    int32_t x;
    int32_t y;
    int32_t width;
    int32_t height;
    // The tabs in the order of the tab strip.
    LbTabId const* tabs;
    size_t tab_count;
    bool has_current_tab;
    // The position in `tabs` of the tab that the window shows.
    uint32_t current_tab_index;
    // The tab that the user moved, when a move made this report, as the order alone cannot always tell which tab moved.
    // 0 for none.
    LbTabId moved_tab;
    // What an extension put before the page's title in the title of the window.
    LbString title_preface;
} LbWindowReport;

// Extensions see the window as the report says, from then on. A tab that has no page in the engine, as a tab that it
// unloaded, is in no window for them.
LB_API void lb_window_report(LbWindowId window, LbWindowReport const* report);

// The shell did the request with this ID, or failed to, with `error`. `error` is null when it did. `new_window` is the
// window that LB_WINDOW_REQUEST_OPEN_WINDOW opened, after its first report, and 0 otherwise.
LB_API void lb_window_request_done(uint64_t request_id, char const* error, size_t error_length, LbWindowId new_window);

// These functions resize a pane of the page area together with the window, so that neither one shows before the other.
// 1. Before the shell tells the pane's tab its new size, it calls lb_window_begin_synchronized_resize(). From then on,
//    the engine holds the frames of the page.
// 2. Before the window commits its new size, the shell calls lb_window_await_synchronized_resize_frame(). It waits up
//    to `timeout_ms` for a frame of the page at that size, and returns whether the frame came.
// 3. After the commit, the shell calls lb_window_commit_synchronized_resize(). It releases the frames of the page, and
//    waits up to `timeout_ms` until they show.
LB_API uint64_t lb_window_begin_synchronized_resize(LbWindowId window, uint32_t pane);
LB_API bool lb_window_await_synchronized_resize_frame(LbWindowId window, uint32_t pane, uint64_t token, uint32_t width, uint32_t height, uint32_t timeout_ms);
LB_API void lb_window_commit_synchronized_resize(LbWindowId window, uint32_t pane, uint64_t token, uint32_t timeout_ms);

// Opens a tab in the window. The tab loads `text` as lb_tab_load() does, or the new tab page when `text_length` is 0.
// `destination_kind` is an LbLocationBarDestination.
LB_API void lb_tab_create(LbTabId tab, LbWindowId window, char const* text, size_t text_length, uint32_t destination_kind, uint32_t width, uint32_t height, double device_pixel_ratio, bool active);
// Moves the tab to another window. The tab stays hidden until that window shows it.
LB_API void lb_tab_move_to_window(LbTabId tab, LbWindowId window);
// Lets window.close() close the tab, as in a tab that a page opened. The tab may have no page yet. Call this right after
// lb_tab_create(), before a script of the page can run.
LB_API void lb_tab_allow_scripts_to_close(LbTabId tab);
// With `keep_history`, the engine keeps the history of a tab in a normal window, so that the user can reopen the tab.
// The engine then keeps it until lb_tab_restore_closed_history() or lb_tab_forget_closed_history().
// The page of the tab cannot keep the user from closing it.
LB_API void lb_tab_close(LbTabId tab, bool keep_history);
// Whether the page may ask the user to stay when the tab closes, as when the user would lose what they typed. Waits up
// to `timeout_ms` for the engine, and returns true when it does not answer.
LB_API bool lb_tab_may_ask_before_closing(LbTabId tab, uint32_t timeout_ms);
// Lets the page ask the user to stay, through `dialog`. The engine answers with `close_answered`. The page's other
// dialogs do not show until then.
LB_API void lb_tab_ask_to_close(LbTabId tab);
// Whether the tab can close without a question to the user: the page has none, or it has the same documents as when it let
// the user leave. A frame that came later agreed to nothing. Waits up to `timeout_ms` for the engine, and returns true
// when it does not answer, since the user already chose to leave.
LB_API bool lb_tab_still_agrees_to_close(LbTabId tab, uint32_t timeout_ms);
// The engine keeps the back and forward history of a tab of a normal window in the profile under `key`, which is below
// 2^63, from now on. When lb_tab_create() opens a tab whose key has a kept history, the tab comes back with it. So the
// shell keeps the key with the tab in its session, and gives it to the tab again before it opens the tab.
LB_API void lb_tab_set_history_key(LbTabId tab, uint64_t key);
// The profile keeps the histories of only these keys, the keys of the shell's session, and deletes the others.
LB_API void lb_engine_keep_tab_histories(uint64_t const* keys, size_t key_count);
// The tab that lb_tab_create() opens with the ID `tab` comes back with the history of the closed tab.
LB_API void lb_tab_restore_closed_history(LbTabId closed_tab, LbTabId tab);
// The tab that lb_tab_create() opens with the ID `tab` starts as a copy of the open or unloaded tab `source`: with its
// history, its sessionStorage, whether it is muted, and what extensions keep for it.
LB_API void lb_tab_copy(LbTabId source, LbTabId tab);
LB_API void lb_tab_forget_closed_history(LbTabId tab);
LB_API void lb_tab_set_active(LbTabId tab, bool active);
// Ladybird does not discard a pinned tab.
LB_API void lb_tab_set_pinned(LbTabId tab, bool pinned);
// The user asked to unload the tab, which must be hidden. The engine also unloads the other tabs that its process shows,
// so that the process ends. Then `tab_discarded` comes for each tab. If the engine cannot unload the tab, `notice` says
// why.
LB_API void lb_tab_unload(LbTabId tab);
// What lb_tab_unload_check() answers when no number of tabs applies.
enum {
    // The tab can't unload now. lb_tab_unload() would say why.
    LB_UNLOAD_CHECK_KEPT = -1,
    // The engine did not answer in time.
    LB_UNLOAD_CHECK_UNKNOWN = -2,
};
// Asks the engine whether the user can unload the tab, and waits up to `timeout_ms` for the answer: the number of other
// tabs that lb_tab_unload() would unload with it, or one of the values above.
LB_API int64_t lb_tab_unload_check(LbTabId tab, uint32_t timeout_ms);
LB_API void lb_tab_set_focused(LbTabId tab, bool focused);
// Shows the tab in the second pane of the split, beside the active tab. A `tab` of 0 ends the split.
LB_API void lb_engine_set_split_tab(LbWindowId window, LbTabId tab);
// Clicks a toolbar button of the extension for the tab. This opens the popup of the button, or tells the extension about
// the click. `button` is a LbExtensionButton. A middle click tells the extension even if the button has a popup.
// `modifiers` are the LB_MOD_* bits of the keys that the user held.
LB_API void lb_tab_click_extension_action(LbTabId tab, char const* extension_id, size_t extension_id_length, uint32_t button, bool is_middle_click, uint32_t modifiers);
LB_API void lb_tab_open_extension_options(LbTabId tab, char const* extension_id, size_t extension_id_length);
LB_API void lb_engine_set_extension_pinned(char const* extension_id, size_t extension_id_length, bool pinned);
// The shell now shows the popup. From then on, the popup takes input.
LB_API void lb_engine_extension_popup_shown(LbTabId popup_tab);
LB_API void lb_engine_close_extension_popup(LbTabId owner_tab);
// Shows the sidebar of the extension in the window of the tab, or closes it when it shows.
LB_API void lb_tab_toggle_extension_sidebar(LbTabId tab, char const* extension_id, size_t extension_id_length);
// The shell now shows the sidebar in its window. The extension hears that its sidebar opened.
LB_API void lb_extension_sidebar_placed(LbTabId sidebar_tab);
// The user closed the sidebar.
LB_API void lb_extension_sidebar_close(LbTabId sidebar_tab);
// The user closed the picture-in-picture window of `tab` without its controls. The video stops.
LB_API void lb_picture_in_picture_close(LbTabId tab);
// Asks for the toolbar buttons of the extensions. The answer comes through `extension_actions_changed`.
LB_API void lb_engine_send_extension_actions(void);
// Asks for a picture of what the tab's page last showed. The answer comes through `tab_preview`.
LB_API void lb_tab_request_preview(LbTabId tab);
// Asks for a screenshot of what the tab's page shows, or of the whole page. The answer comes through `screenshot` with
// the same ID.
LB_API void lb_tab_take_screenshot(LbTabId tab, uint64_t request_id, bool full_page);
LB_API void lb_tab_resize(LbTabId tab, uint32_t width, uint32_t height, double device_pixel_ratio);
// Loads a URL, or a search for the text. `destination_kind` is an LbLocationBarDestination: a search goes to the search
// engine, also when the text reads as an address. The history counts a load `from_location_bar` as a direct visit.
// Ladybird completes only the addresses that the user went to directly.
LB_API void lb_tab_load(LbTabId tab, char const* text, size_t text_length, uint32_t destination_kind, bool from_location_bar);
LB_API void lb_tab_go_back(LbTabId tab);
LB_API void lb_tab_go_forward(LbTabId tab);
// Asks for the pages that the tab can go back to, or forward to when `back` is false. The answer comes through
// `session_history`.
LB_API void lb_tab_query_session_history(LbTabId tab, bool back);
// Goes to the page of the session history with this step, from an entry of `session_history`.
LB_API void lb_tab_go_to_history_step(LbTabId tab, int32_t step);
// With `bypass_cache`, the page and what it loads come from the network and not from the HTTP cache.
LB_API void lb_tab_reload(LbTabId tab, bool bypass_cache);
LB_API void lb_tab_stop(LbTabId tab);
// Opens the source of the tab's page in a new tab.
LB_API void lb_tab_view_source(LbTabId tab);
// Starts the server of the developer tools if it does not run. Then opens Firefox as its client, for the tab of the
// focused window.
LB_API void lb_engine_open_devtools(void);
// Stops the server of the developer tools. This also closes its client.
LB_API void lb_engine_close_devtools(void);
// For the automation channel only. From now on, the engine keeps the pages' notifications to itself, in place of
// showing them on the desktop.
LB_API void lb_engine_record_notifications(void);
// For the automation channel only. Clicks the last kept notification with this title, as the user would.
LB_API void lb_engine_click_notification(char const* title, size_t title_length);
LB_API void lb_tab_set_muted(LbTabId tab, bool muted);
// Ends the tab's capture of screens and windows. The page sees its tracks end.
LB_API void lb_tab_stop_sharing_display(LbTabId tab);
// Starts or stops the `site_settings` callbacks for the tab.
LB_API void lb_tab_watch_site_settings(LbTabId tab, bool watch);
// These change a setting of the site of the tab's page. `origin` is the one that the `site_settings` callback gave. The
// page can go to another site before the call arrives. Then the call changes nothing. Without `has_policy`, autoplay goes
// back to the default. A change to content blocking reloads the page, because content blocking applies while the page
// loads.
LB_API void lb_tab_set_site_autoplay(LbTabId tab, char const* origin, size_t origin_length, bool has_policy, uint32_t policy);
LB_API void lb_tab_set_site_force_dark(LbTabId tab, char const* origin, size_t origin_length, bool enabled);
LB_API void lb_tab_set_site_content_blocking(LbTabId tab, char const* origin, size_t origin_length, bool enabled);
LB_API void lb_tab_set_site_permission(LbTabId tab, char const* origin, size_t origin_length, uint32_t permission, uint32_t decision);
// Forgets the site's own choices of autoplay, dark mode and permissions.
LB_API void lb_tab_reset_site_settings(LbTabId tab, char const* origin, size_t origin_length);
LB_API void lb_tab_zoom(LbTabId tab, uint32_t zoom);
LB_API void lb_tab_edit(LbTabId tab, uint32_t command);
LB_API void lb_tab_mouse_event(LbTabId tab, LbMouseEvent const* event);
// A step of a touchpad pinch over the page, centered at (x, y) in device pixels. The scale of the page grows by
// `scale_delta`: 0.1 is 10% more. `continues_gesture` is false for the first step of each pinch.
LB_API void lb_tab_pinch_event(LbTabId tab, float x, float y, double scale_delta, uint32_t modifiers, bool continues_gesture);
// Files from outside the browser are dragged over the page, at (x, y) in device pixels. `type` is a LbDragEventType.
// Only LB_DRAG_ENTER gives the files, as absolute paths: the page reads them then. LB_DRAG_LEAVE ignores the position.
LB_API void lb_tab_drag_event(LbTabId tab, uint32_t type, float x, float y, uint32_t modifiers, LbString const* paths, size_t path_count);
// Finds the text in the page. The page highlights the matches and shows the first one. `find_result` tells which match
// shows.
LB_API void lb_tab_find(LbTabId tab, char const* text, size_t text_length, bool case_sensitive);
LB_API void lb_tab_find_next(LbTabId tab);
LB_API void lb_tab_find_previous(LbTabId tab);
LB_API void lb_tab_find_end(LbTabId tab);
// Runs the script in the top-level document of the page, as its console does. The answer comes through
// `script_result`.
LB_API void lb_tab_evaluate(LbTabId tab, uint64_t request_id, char const* script, size_t script_length);
// Runs the script in the top-level document of the page, as a javascript: URL does, with no answer.
LB_API void lb_tab_run_script(LbTabId tab, char const* script, size_t script_length);
LB_API void lb_tab_key_event(LbTabId tab, LbKeyEvent const* event);
// The user pressed the LbMediaKey `key` in the window of the tab. It runs the command that an extension has for the key,
// unless a page has the system's media controls, which the key then belongs to.
LB_API void lb_tab_media_key(LbTabId tab, uint32_t key);
// Does the action that the user picked from the last context menu of the tab.
LB_API void lb_tab_context_menu_action(LbTabId tab, uint32_t action, uint32_t argument);
// The user clicked an item of an extension in the tab's last context menu, with the LbModifiers that were held.
LB_API void lb_tab_click_extension_menu_item(LbTabId tab, uint64_t item_id, uint32_t modifiers);
// The user opened a menu of the browser that extensions add items to: the menu of the tab, of the button or the
// tools of an extension, or of a bookmark, whose ID is `owner_id`. The menu of a button also has the extension's items for the Tools menu. `owner` is a LbExtensionMenuOwner. The items come through
// `extension_menu_changed`. The shell chooses the ID of the menu, from the upper half of the IDs: the engine numbers the
// menus of pages from 1.
LB_API void lb_tab_open_extension_menu(LbTabId tab, uint64_t menu_id, uint32_t owner, char const* owner_id, size_t owner_id_length);
// The menu with items of extensions closed, which menus.onHidden tells them. A click on an item can still follow.
LB_API void lb_tab_hide_extension_menu(LbTabId tab, uint64_t menu_id);
// Looks up the word, or the selected text, at (x, y) in device pixels of the page, as a force click does. The engine
// answers with the `dictionary_lookup` callback. It does nothing outside macOS.
LB_API void lb_tab_look_up(LbTabId tab, int32_t x, int32_t y);
// The engine sends the tab's whole accessibility tree with `accessibility_tree`, and every change to it from then on.
// Ask only for an assistive technology: the page then keeps the tree up to date, which costs it time. Asking again sends
// the whole tree again.
LB_API void lb_tab_request_accessibility_tree(LbTabId tab);
// `action` is an LbAccessibilityAction. The others are the action's arguments, and ignored by the actions without them.
LB_API void lb_tab_accessibility_action(LbTabId tab, int64_t node_id, uint32_t action, double number, char const* text, size_t text_length, uint32_t selection_start, uint32_t selection_end);
// The shell holds the pointer that `pointer_lock_changed` asked it to lock. Mouse events then carry the locked movement.
LB_API void lb_tab_pointer_captured(LbTabId tab);
// Refuses the page's request to lock the pointer, or takes the lock from the page. The engine answers with
// `pointer_lock_changed` when the page had asked for the lock or held it.
LB_API void lb_tab_exit_pointer_lock(LbTabId tab);
// The user picked the item with this ID from the options, or none when `has_item` is false.
LB_API void lb_tab_select_dropdown_closed(LbTabId tab, uint64_t request_id, bool has_item, uint32_t item_id);

// Answers the tab's dialog: whether the user accepted it, and for a prompt, the text that the user typed.
LB_API void lb_tab_dialog_closed(LbTabId tab, bool accepted, char const* text, size_t text_length);
// An input method composes text in the focused field of the page. lb_tab_set_marked_text() gives the text so far,
// which shows as marked. lb_tab_commit_text() gives the text that replaces it. lb_tab_unmark_text() ends the
// composition and keeps the marked text.
LB_API void lb_tab_set_marked_text(LbTabId tab, char const* text, size_t text_length);
LB_API void lb_tab_commit_text(LbTabId tab, char const* text, size_t text_length);
LB_API void lb_tab_unmark_text(LbTabId tab);
// The shell shows the permission prompt. The shell can call this more than once, for example when the tab shows again.
LB_API void lb_tab_permission_prompt_shown(LbTabId tab, uint64_t request_id);
// Answers the permission prompt. If the prompt offered devices, `device_id` is the device that the user allowed.
// `open_system_settings` opens the privacy settings of the system, for the "Open Settings" button of a system notice.
LB_API void lb_tab_answer_permission_prompt(LbTabId tab, uint64_t request_id, uint32_t outcome, char const* device_id, size_t device_id_length, bool open_system_settings);
// Answers a step of a WebAuthn ceremony with `choice`, the index of the chosen option, or with the PIN. When `answered`
// is false, there is no answer, for example because the user cancelled.
LB_API void lb_tab_answer_passkey_prompt(LbTabId tab, uint64_t request_id, bool answered, uint32_t choice, char const* pin, size_t pin_length);
// Whether the user lets the page open its link with another application.
LB_API void lb_tab_answer_external_url(LbTabId tab, uint64_t request_id, bool accepted);
// Whether the user lets the page read the clipboard.
LB_API void lb_tab_answer_paste(LbTabId tab, uint64_t request_id, bool accepted);
// The user name and password that the user gave for a request of authentication(), or nothing when `signed_in` is
// false.
LB_API void lb_tab_answer_authentication(LbTabId tab, uint64_t request_id, bool signed_in, char const* username, size_t username_length, char const* password, size_t password_length);
// The files that the user picked, as absolute paths, or none when the user cancelled.
LB_API void lb_tab_file_picker_closed(LbTabId tab, LbString const* paths, size_t path_count);
// The value that the user picked, in the format of the input, or none when `has_value` is false.
LB_API void lb_tab_date_picker_closed(LbTabId tab, bool has_value, char const* value, size_t value_length);
// The color that the user is choosing, as 0xRRGGBBAA, or none when `has_color` is false. `closed` ends the picking.
// The engine ignores the answer to a picker that is no longer open.
LB_API void lb_tab_color_picker_update(LbTabId tab, uint64_t picker_id, bool has_color, uint32_t color, bool closed);

// Where to save the download that `choose_save_path` asked about. When `path` is null, the engine does not save it.
LB_API void lb_engine_save_path_chosen(uint64_t request_id, char const* path, size_t path_length);

// The text on the clipboard, for the `read_clipboard` request with this ID. `text` is null when the clipboard holds no
// text. `web_custom_data` is what `write_clipboard` gave with that text, or null.
LB_API void lb_engine_clipboard_read(uint64_t request_id, char const* text, size_t text_length, uint8_t const* web_custom_data, size_t web_custom_data_length);

// Asks for suggestions for the text that the user typed in the location bar. The suggestions come from the history,
// the pages of the browser, and the search engine. The answer comes through `suggestions` with the same ID. A new
// query replaces the last one. With `is_private`, the search engine gets the cookies of the private windows.
LB_API void lb_engine_query_suggestions(uint64_t query_id, char const* text, size_t text_length, bool is_private);
LB_API void lb_engine_cancel_suggestions(void);
// The user typed `input` in the location bar and went to `destination`. The engine learns from this what to suggest
// and complete for that input next time, as Ladybird's location bar does. `was_explicit` is true when the user chose
// the suggestion themselves, not by taking the completion or the first suggestion. Call this only for windows that
// are not private.
LB_API void lb_engine_record_location_bar_use(char const* input, size_t input_length, char const* destination,
    size_t destination_length, uint32_t destination_kind, bool was_explicit);

// The user types text for an extension in the location bar of the tab's window. `text` starts with the keyword, and is
// empty when the user stops. The answer comes through `extension_suggestions`.
LB_API void lb_tab_extension_input_changed(LbTabId tab, uint64_t extension_load, uint64_t query_id, char const* text, size_t text_length);
// The user gives the extension `text`, or the suggestion with the ID when `suggestion_id` is not 0.
LB_API void lb_tab_extension_input_entered(LbTabId tab, uint64_t extension_load, uint64_t suggestion_id, char const* text, size_t text_length, bool in_new_tab);
LB_API void lb_tab_delete_extension_suggestion(LbTabId tab, uint64_t extension_load, uint64_t suggestion_id);

// The state of a location bar that the user edits: what the field shows, the rows under it, and where Enter goes. It is
// Ladybird's WebView::Omnibox. It works without the engine, and all calls and callbacks are on the main thread. The
// callbacks come during a call, and must not call the omnibox again. What they get is valid for the callback.
typedef struct LbOmnibox LbOmnibox;

typedef struct {
    void* context;
    // The shell asks for suggestions, as with lb_engine_query_suggestions(), and answers with
    // lb_omnibox_suggestions_arrived(). A new query replaces the last one.
    void (*query)(void* context, uint64_t query_id, LbString text);
    void (*cancel_query)(void* context);
    // The field shows `text`, with the caret at its end, and selected from the byte `selection_start` to its end.
    void (*display_changed)(void* context, LbString text, size_t selection_start);
    // The rows to show under the field, or none. `selected` is the index of the highlighted row, or -1.
    void (*popup_changed)(void* context, LbSuggestion const* suggestions, size_t suggestion_count, int64_t selected);
    // What to learn from the `committed` that follows, as lb_engine_record_location_bar_use() takes it.
    void (*used)(void* context, LbString input, LbString destination, uint32_t destination_kind, bool was_explicit);
    // The user goes to `text`. `destination_kind` is an LbLocationBarDestination.
    void (*committed)(void* context, LbString text, uint32_t destination_kind);
    // For lb_tab_extension_input_changed(), lb_tab_extension_input_entered() and lb_tab_delete_extension_suggestion().
    void (*extension_input_changed)(void* context, uint64_t extension_load, uint64_t query_id, LbString text);
    void (*extension_input_entered)(void* context, uint64_t extension_load, uint64_t suggestion_id, LbString text);
    void (*delete_extension_suggestion)(void* context, uint64_t extension_load, uint64_t suggestion_id);
    // The user pressed Enter on text for an extension, so the editing ends. No `extension_input_entered` comes before
    // this when the extension is gone.
    void (*extension_input_accepted)(void* context);
} LbOmniboxCallbacks;

LB_API LbOmnibox* lb_omnibox_create(LbOmniboxCallbacks const* callbacks);
LB_API void lb_omnibox_destroy(LbOmnibox* omnibox);
// The user starts to edit, with `text` in the field. The omnibox ignores the other calls until then.
LB_API void lb_omnibox_begin_editing(LbOmnibox* omnibox, char const* text, size_t text_length);
LB_API void lb_omnibox_end_editing(LbOmnibox* omnibox);
// A suspended omnibox keeps the suggestions that arrive, and changes nothing until it resumes.
LB_API void lb_omnibox_set_suspended(LbOmnibox* omnibox, bool suspended);
// The user changed the text of the field. `deleted` is true when they deleted a part of it.
LB_API void lb_omnibox_text_edited(LbOmnibox* omnibox, char const* text, size_t text_length, bool deleted, bool caret_at_end);
// The user moved the caret. A selection that reaches the end of the text counts as at the end.
LB_API void lb_omnibox_caret_moved(LbOmnibox* omnibox, bool at_end);
// The completion becomes the user's own text. It does nothing without a completion.
LB_API void lb_omnibox_accept_completion(LbOmnibox* omnibox);
LB_API void lb_omnibox_return_pressed(LbOmnibox* omnibox);
// Returns whether Escape closed the suggestions. Otherwise it ends the editing, which is up to the shell.
LB_API bool lb_omnibox_escape_pressed(LbOmnibox* omnibox);
LB_API void lb_omnibox_select_next(LbOmnibox* omnibox);
LB_API void lb_omnibox_select_previous(LbOmnibox* omnibox);
// `index` is that of a row of the last `popup_changed`.
LB_API void lb_omnibox_suggestion_clicked(LbOmnibox* omnibox, size_t index);
LB_API void lb_omnibox_suggestions_arrived(LbOmnibox* omnibox, uint64_t query_id, LbSuggestion const* suggestions, size_t suggestion_count, bool final);
// Leave out the keywords of extensions that do not run in the omnibox's window.
LB_API void lb_omnibox_set_extension_keywords(LbOmnibox* omnibox, LbExtensionKeyword const* keywords, size_t keyword_count);
LB_API void lb_omnibox_extension_suggestions_arrived(LbOmnibox* omnibox, uint64_t extension_load, uint64_t query_id, LbExtensionSuggestion const* suggestions, size_t suggestion_count);
// Returns whether the highlighted row is a suggestion of an extension, which the key to delete one is then for.
LB_API bool lb_omnibox_delete_selected_suggestion(LbOmnibox* omnibox);

// Asks for the sites that the user visits most, with one page for each site. The answer comes through `top_sites` with
// the same ID.
LB_API void lb_engine_query_top_sites(uint64_t request_id, size_t limit);
// Reads what the user typed as a URL. The answer comes through `site_details`.
LB_API void lb_engine_query_site_details(char const* address, size_t address_length);

// Installs the packed extension in the file. First this shows a prompt, and it installs only after the user accepts.
LB_API void lb_engine_install_extension(char const* path, size_t path_length);
LB_API void lb_engine_answer_extension_prompt(uint32_t kind, uint64_t request_id, bool accepted);

// Tells the engine whether the appearance of the system is dark. Pages follow it, unless the settings say otherwise.
// Call this on the main thread, because it also reads the colors of the system.
LB_API void lb_engine_set_system_appearance(bool dark);
// Changes the setting for when the bookmarks bar shows.
LB_API void lb_engine_set_show_bookmarks_bar(uint32_t show);
// These change the bookmarks, and `bookmarks_changed` reports the result. A bookmark or folder that is gone changes
// nothing. A `folder` or `parent` that is empty is the bookmarks bar.
//
// The bookmark gets the icon of the tab's page, if that is the page it is for. A text that is no URL shows a notice.
// It goes before the item that has the `index` in the folder now, or at the end for a greater one.
LB_API void lb_bookmark_add(LbTabId tab_id, char const* folder, size_t folder_length, char const* url, size_t url_length, char const* title, size_t title_length, size_t index);
LB_API void lb_bookmark_add_folder(char const* parent, size_t parent_length, char const* title, size_t title_length);
LB_API void lb_bookmark_edit(char const* id, size_t id_length, char const* url, size_t url_length, char const* title, size_t title_length);
LB_API void lb_bookmark_rename_folder(char const* id, size_t id_length, char const* title, size_t title_length);
// `index` is a place in the folder as it was before the move. A larger index than the folder has is its end.
LB_API void lb_bookmark_move(char const* id, size_t id_length, char const* folder, size_t folder_length, size_t index);
LB_API void lb_bookmark_remove(char const* id, size_t id_length);

// These are for the sync with other machines. Times are in milliseconds since 1970.
//
// Makes the bookmarks equal to `items`, JSON as `bookmarks_changed` gives it, if they are still equal to `expected`, the
// JSON that `bookmarks_changed` gave last.
LB_API void lb_bookmarks_apply(char const* expected, size_t expected_length, char const* items, size_t items_length);
// Asks for the pages that were last visited from `visited_since` to `visited_until`. `history_pages` answers after the
// engine did everything that the shell asked for before.
LB_API void lb_history_query(uint64_t request_id, int64_t visited_since, int64_t visited_until);
// `changes` is a JSON object. In this order, it removes the pages last visited in the ranges of `cleared`, which have
// `since` and `until`, removes the URLs of `removed`, and adds the pages of `visited`, as `history_pages` gives them.
LB_API void lb_history_apply(char const* changes, size_t changes_length);
// The closed tabs and windows that extensions see, none of them private, the last closed first. `sessions` is a JSON array
// of objects with an `id`, which is not 0, and the time as `closedAt`. A tab has the ID that it had as `tab`, its `url`,
// the `window` that it closed in, its `index` there, and whether it was `pinned`. A window has whether it was `maximized`,
// and its `tabs`, each with `tab`, `url`, `pinned`, and whether it was `active`.
LB_API void lb_engine_set_closed_sessions(char const* sessions, size_t sessions_length);
// The answer to `reopen_closed_session`: the tab, after lb_tab_create() for it, or the window, after its first
// lb_window_report(). The other is 0, and both are 0 when nothing reopened.
LB_API void lb_closed_session_reopened(uint64_t request_id, LbTabId tab, LbWindowId window);
// The answer to `forget_closed_session`, after lb_engine_set_closed_sessions() when `forgotten`.
LB_API void lb_closed_session_forgotten(uint64_t request_id, bool forgotten);
// Tells an about:bookmarks page to move or to delete the items that it has selected. It asks the user first. A page that
// has closed gets nothing.
LB_API void lb_bookmarks_page_move_selection(uint64_t page_id);
LB_API void lb_bookmarks_page_delete_selection(uint64_t page_id);
// Applies the action to the download. Then `download_changed` or `download_removed` reports the result.
LB_API void lb_engine_download_action(uint64_t id, uint32_t action);
// Sends each download that the engine knows through `download_changed`.
LB_API void lb_engine_send_downloads(void);
LB_API void lb_engine_set_tab_settings(LbTabSettings const* settings);
// Chooses the location bar's search engine by its name, or no search engine with an empty name.
LB_API void lb_engine_set_search_engine(char const* name, size_t name_length, bool suggestions);
// Turned on, the content blocker downloads the enabled filter lists, and keeps them up to date.
LB_API void lb_engine_set_content_blocking(bool enabled);
LB_API void lb_engine_set_filter_list_enabled(char const* identifier, size_t identifier_length, bool enabled);
// Chooses the Ladybird color theme that tints the interface, by its name in the settings: "neutral", "harbor", ...
LB_API void lb_engine_set_color_theme(char const* name, size_t name_length);
// Records that the user finished the welcome screen.
LB_API void lb_engine_complete_first_run(void);
// Returns the accent color of the user as 0xRRGGBBAA. Call this on the main thread.
LB_API uint32_t lb_system_accent_color(void);
#ifdef __APPLE__
// Shows the system's definition popover for the lookup over `ns_view`, an NSView, with the start of the text's baseline
// at `x` and `y` in the coordinates of the view. The position in the lookup is not used. Call this on the main thread:
// it calls AppKit before it returns, and does not need the engine to run.
LB_API void lb_show_definition(void* ns_view, LbDictionaryLookup const* lookup, double x, double y);
#endif
// Returns the commit of Ladybird that the engine was built from, as a NUL-terminated string that lives as long as the
// process.
LB_API char const* lb_ladybird_commit(void);

#ifdef __cplusplus
}
#endif
