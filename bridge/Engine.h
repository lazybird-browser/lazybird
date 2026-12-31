/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/HashMap.h>
#include <AK/NonnullOwnPtr.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibWebView/Application.h>
#include <LibWebView/ContextMenuRequest.h>
#include <LibWebView/ExtensionTabs.h>
#include <LibWebView/ExtensionToolbarIcons.h>
#include <LibWebView/FileDownloader.h>
#include <LibWebView/PageHost.h>
#include <LibWebView/SessionHistory.h>
#include <LibWebView/Settings.h>

#include "DownloadHistory.h"
#include "Places.h"
#include "SystemColors.h"
#include "SystemPreferences.h"
#include "TabHistories.h"
#include "lazybird_bridge.h"

namespace Lazybird {

// The shell's report of a window, with its tabs, which the engine reports to extensions with the views of the tabs.
struct ShellWindowReport {
    bool is_focused { false };
    bool is_closing { false };
    WebView::WindowState state { WebView::WindowState::Normal };
    Gfx::IntRect bounds;
    Vector<LbTabId> tabs;
    Optional<u32> current_index;
    Optional<LbTabId> moved_tab;
    String title_preface;
};

enum class ClosedTabHistory {
    Keep,
    Forget,
};

class Engine;
class ExtensionPopupInShell;
class ExtensionSidebarInShell;
class PictureInPictureInShell;
class View;

// Each window has one page host for each pane: the main pane with the active tab, the second pane of a split, the popup
// of an extension's toolbar button, and the visible sidebar of an extension. Four panes fill the IDs of a window.
constexpr u64 page_host_id(LbWindowId window, LbPane pane)
{
    return window * 4 + static_cast<u64>(pane) + 1;
}

// On Windows, the remote layer of a page host is a child window of the Compositor, which the shell can't show. The
// frames of a view in such a host go only to that window. So the views stay out of page hosts there, and the shell
// paints copies of their frames.
#if defined(AK_OS_WINDOWS)
constexpr bool uses_page_hosts = false;
#else
constexpr bool uses_page_hosts = true;
#endif

// A page host calls these when it holds the frame of a synchronized resize, or lets it go. They wake the shell, which
// waits on its own thread.
void synchronized_resize_frame_held(u64 token);
void synchronized_resize_committed(u64 token);

class AppearanceObserver final : public WebView::SettingsObserver {
    AK_ALLOC_WITH_KMALLOC;

public:
    explicit AppearanceObserver(Engine& engine);

private:
    virtual void appearance_changed() override;
    virtual void tab_settings_changed() override;
    virtual void restore_previous_session_changed() override;
    virtual void new_tab_page_url_changed() override;
    virtual void search_engine_settings_changed() override;
    virtual void content_blocker_settings_changed() override;

    Engine& m_engine;
};

class DownloadObserver final : public WebView::FileDownloaderObserver {
    AK_ALLOC_WITH_KMALLOC;

public:
    explicit DownloadObserver(LbCallbacks const& callbacks)
        : m_callbacks(callbacks)
    {
    }

    // The shell sees the IDs of shown_download_id(), and those of the downloads of earlier runs.
    void send(WebView::FileDownloader::Download const&, u64 shown_id) const;

private:
    virtual void download_added(WebView::FileDownloader::Download const&) override;
    virtual void download_updated(WebView::FileDownloader::Download const&) override;
    virtual void download_removed(u64 id, WebView::IsPrivate) override;

    LbCallbacks const& m_callbacks;

    HashMap<u64, WebView::FileDownloader::DownloadStatus> m_download_statuses;
};

// The engine runs in the process of the GPUI shell. It does not run in a Hub process of its own.
class Engine final : public WebView::Application {
    WEB_VIEW_APPLICATION(Engine)

public:
    virtual ~Engine() override;

    LbCallbacks const& callbacks() const { return m_callbacks; }

    void open_window(LbWindowId, WebView::IsPrivate);
    void close_window(LbWindowId);
    void set_focused_window(LbWindowId);
    void set_window_display(LbWindowId, Optional<u64> display_id, double refresh_rate, Gfx::IntSize screen_size);
    void report_window(LbWindowId, ShellWindowReport const&);
    // The shell did an extension's request for its windows, or failed to with the error.
    void window_request_done(u64 request_id, Optional<ByteString> error, Optional<LbWindowId> new_window);

    // The kind is an LbLocationBarDestination.
    static Optional<URL::URL> url_for_destination(StringView text, u32 destination_kind);

    // A tab that the engine discarded comes back where the user left it, and a closed tab that the shell reopens comes
    // back with its history. Then `text` is not used.
    void create_tab(LbTabId, LbWindowId, StringView text, u32 destination_kind, Web::DevicePixelSize, double device_pixel_ratio, bool active);
    void close_tab(LbTabId, ClosedTabHistory);
    void set_tab_history_key(LbTabId, u64 key);
    void keep_tab_histories(ReadonlySpan<u64> keys);
    void tab_history_changed(LbTabId);
    void save_tab_histories();
    void restore_closed_tab_history(LbTabId closed_tab, LbTabId tab);
    void copy_tab(LbTabId source, LbTabId tab) { m_tabs_to_copy.set(tab, source); }
    void forget_closed_tab_history(LbTabId);
    void set_closed_sessions(StringView json);
    void closed_session_reopened(u64 request_id, LbTabId, LbWindowId);
    void closed_session_forgotten(u64 request_id, bool forgotten);
    void discard_tab(View&, u64 generation);
    void unload_tab(LbTabId);
    // The number of other tabs that unload with the tab, or LB_UNLOAD_CHECK_KEPT.
    int64_t tabs_unloaded_along(LbTabId);
    void set_tab_pinned(LbTabId, bool);
    void set_tab_active(LbTabId, bool);
    void move_tab_to_window(LbTabId, LbWindowId);
    void allow_scripts_to_close_tab(LbTabId);
    // An empty tab ID ends the split.
    void set_split_tab(LbWindowId, Optional<LbTabId>);
    void begin_synchronized_resize(LbWindowId, LbPane, u64 token);
    void await_synchronized_resize_frame(LbWindowId, LbPane, u64 token, Gfx::IntSize);
    void commit_synchronized_resize(LbWindowId, LbPane, u64 token);
    // Also finds the view of an extension's popup or of a picture-in-picture window, to which the shell sends input as
    // to a tab.
    View* find_tab(LbTabId);
    void resize_tab(LbTabId, Web::DevicePixelSize, double device_pixel_ratio);
    Optional<LbTabId> tab_of_view(u64 view_id) const;
    Optional<LbWindowId> window_of(LbTabId) const;
    Optional<LbTabId> active_tab_of_focused_window() const;

    // The engine calls this for a tab that it opened itself, such as a tab from window.open(). The shell opens tabs
    // with create_tab().
    enum class InNewWindow : bool {
        No,
        Yes,
    };
    View& adopt_tab(NonnullOwnPtr<View>, Optional<LbTabId> opener, bool activate, InNewWindow = InNewWindow::No);
    void tab_did_close(View&);

    Core::AnonymousBuffer const& theme() const { return m_theme; }
    Places& places() { return *m_places; }
    DownloadHistory* download_history() { return m_download_history.ptr(); }
    bool theme_is_dark() const { return m_theme_is_dark.value_or(false); }

    // The tabs that the engine opens start with the viewport of the tab that the shell opened last.
    void set_last_viewport(Web::DevicePixelSize size, double device_pixel_ratio)
    {
        m_last_viewport_size = size;
        m_last_device_pixel_ratio = device_pixel_ratio;
    }

    void close_all_tabs();

    // If false, the shell paints copies of the frames.
    bool shows_remote_layer() const { return m_remote_layer_context_id != 0; }

    // An empty path means that the user chose not to save the download.
    void save_path_chosen(u64 request_id, Optional<ByteString> path);

    // The application reads the settings after it is created. So start what needs the settings here, not in the
    // constructor.
    void did_start();
    void set_system_appearance(bool dark, SystemColors);
    void appearance_settings_changed();
    void send_tab_settings() const;
    void send_new_tab_page();
    void location_use_may_have_changed();
    void set_tab_settings(LbTabSettings const&);
    void send_welcome_settings() const;
    // An empty name means that the location bar does not search.
    void set_search_engine(StringView name, bool suggestions);
    void set_color_theme(StringView name);
    void set_content_blocking(bool enabled);
    void set_filter_list_enabled(StringView identifier, bool enabled);
    void complete_first_run();
    void send_downloads() const;

    void open_devtools();
    void close_devtools();

    void record_notifications();
    void click_notification(StringView title);

    // For each window.
    void send_extension_actions();
    void send_extension_keywords();
    void prepare_tools_item_icons();
    // Returns false when the icon is not decoded. Once it is, View::tools_item_icons_did_change() asks again.
    bool fill_tools_item_icon(WebView::ExtensionMenuItem&, WebView::Extension const&, String const& path);
    void answer_extensions_about_location_bar();
    void send_extension_actions_of(LbWindowId);
    void click_extension_action(LbTabId, StringView extension_id, WebView::ExtensionButton, bool is_middle_click, u32 modifiers);
    void open_extension_options(LbTabId, StringView extension_id);
    void set_extension_pinned(StringView extension_id, bool pinned);
    void show_extension_popup_view(ExtensionPopupInShell&, LbWindowId);
    void extension_popup_view_will_close(ExtensionPopupInShell&, LbWindowId);
    void extension_popup_shown(LbTabId popup_tab);
    void close_extension_popup_of(LbTabId owner_tab);
    void toggle_extension_sidebar(LbTabId, StringView extension_id);
    void extension_sidebar_did_open(ExtensionSidebarInShell&);
    void extension_sidebar_will_close(ExtensionSidebarInShell&);
    // Shows the visible sidebar of the window in the window's sidebar pane, or nothing.
    void show_visible_extension_sidebar(LbWindowId);
    void extension_sidebar_placed(LbTabId sidebar_tab);
    void close_extension_sidebar_by_user(LbTabId sidebar_tab);

    void picture_in_picture_did_open(PictureInPictureInShell&);
    void picture_in_picture_will_close(PictureInPictureInShell&);
    void close_picture_in_picture(LbTabId);

private:
    Engine(ByteString ladybird_app_directory, Vector<String> browser_shortcuts, LbCallbacks callbacks);
    void system_preferences_changed(SystemPreferences);
    void send_extension_colors(LbWindowId);

    // ^WebView::Application
    // The engine owns its profile, as Ladybird does. A second engine that starts with the same profile sends its URLs
    // to this one and stops. Only the owner of the profile can install and remove extensions.
    virtual bool should_coordinate_browser_process() const override { return true; }
    virtual bool should_use_os_geolocation() const override;
    virtual OwnPtr<WebView::MediaSessionPlatformBackend> create_media_session_platform_backend() override;
    virtual bool platform_scrolls_elastically() const override { return system_scrolls_elastically(); }
    virtual bool platform_scrollbar_track_press_jumps() const override { return m_system_preferences.scrollbar_track_press_jumps; }
    virtual bool platform_scrollbars_always_shown() const override { return m_system_preferences.scrollbars_always_shown; }
    virtual bool platform_prefers_reduced_motion() const override { return m_system_preferences.prefers_reduced_motion; }
    virtual bool platform_prefers_more_contrast() const override { return m_system_preferences.prefers_more_contrast; }
    virtual Vector<String> platform_preferred_languages() const override { return system_preferred_languages(); }
    virtual Optional<WebView::ViewImplementation&> active_web_view() const override;
    virtual bool ui_places_tabs_in_windows() const override { return true; }
    virtual Optional<WebView::ViewImplementation&> open_blank_new_tab(Web::HTML::ActivateTab, WebView::ViewImplementation const* related_view, MayBePrivate) const override;
    virtual bool supports_system_menu_bar() const override { return true; }
    virtual bool supports_vertical_tabs() const override { return true; }
    virtual Vector<String> browser_shortcuts() const override { return m_browser_shortcuts; }
    virtual bool supports_clipboard_type(ClipboardType) const override;
    // The clipboard is read only asynchronously, since outside macOS the shell reads it. So the views read it through
    // these functions too.
    virtual void read_clipboard_text(ClipboardType, Function<void(Utf16String)>) const override;
    virtual void set_clipboard_text(String, ClipboardType) override;
    virtual void read_clipboard_item(Function<void(Web::Clipboard::SystemClipboardItem)>) const override;
    virtual void insert_clipboard_item(Web::Clipboard::SystemClipboardItem) override;
    virtual NonnullRefPtr<Core::Promise<ByteString>> ask_user_for_download_path(ByteString const& file) const override;
    virtual void display_download_confirmation_dialog(StringView download_name, LexicalPath const& path) const override;
    virtual void display_error_dialog(StringView error_message) const override;
    virtual Web::CSS::PreferredColorScheme interface_color_scheme() const override;
    virtual void clear_history_since(UnixDateTime, Function<void(bool)> on_complete) const override;
    virtual void resolve_external_url_handler(URL::URL const&, WebView::ExternalURLHandlerCallback) const override;
    virtual void on_devtools_enabled() const override;
    virtual void on_devtools_disabled() const override;
    virtual void did_close_devtools_connection() override;
    virtual void choose_extension_to_install() override;
    virtual void show_extension_install_prompt(WebView::ExtensionInstallPrompt const&) override;
    virtual void show_extension_permission_prompt(WebView::ExtensionPermissionPrompt const&) override;
    virtual void close_extension_permission_prompt(u64 request_id) override;
    virtual void show_extension_notice(String const& title, String const& text) override;
    virtual void extensions_did_change() override;
    virtual OwnPtr<WebView::ExtensionPopup> create_extension_popup(WebView::ViewImplementation& owner_view, String extension_id, WebView::ExtensionButton) override;
    virtual OwnPtr<WebView::ExtensionSidebar> create_extension_sidebar(WebView::ViewImplementation& tab, u64 window_id, String extension_id) override;
    virtual bool supports_picture_in_picture() const override { return true; }
    virtual OwnPtr<WebView::PictureInPictureWindow> create_picture_in_picture_window(WebView::WebContentPage& requesting_page, WebView::CanonicalTraversable&, Gfx::IntSize video_size) override;
    virtual NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend() override;
#if defined(AK_OS_WINDOWS)
    virtual NonnullOwnPtr<WebView::DefaultBrowser> create_default_browser() override;
#endif
    virtual void focus_page_from_notification(WebView::WebContentPage&) override;
    virtual void open_url_in_new_tab_from_notification(URL::URL const&, Web::PageId originating_page, WebView::CanonicalTraversable*, WebView::IsPrivate) override;

    Optional<LbTabId> tab_showing(WebView::ViewImplementation const&) const;
    bool websites_prefer_dark() const;
    void update_theme();
    void send_appearance_settings() const;
    void open_urls_from_another_browser(Vector<URL::URL>, WebView::IsPrivate);
    URL::URL new_tab_page_url(WebView::IsPrivate) const;
    void keep_extension_values(View const&);
    void answer_extensions_about_places();
    String closed_sessions_for_extensions(u64 max_results) const;
    // Returns whether the view loads the page of the source.
    bool copy_tab_into(View&, LbTabId source);
    void window_requested(WebView::WindowRequest const&, WebView::ExtensionTabs::WindowRequestCallback);
    bool remove_tab_for_extension(View&);
    void answer_window_request(u64 request_id, Optional<String> error, Optional<LbWindowId> new_window);
    bool window_has_tabs(LbWindowId) const;
    void answer_window_removals();

    void add_to_page_host(View&, LbWindowId);
    WebView::IsPrivate window_is_private(LbWindowId) const;
    // The window must be as private as the tab. The function tries the opener's window, then the focused window, then
    // any other window. It returns an empty value when no window is as private as the tab.
    Optional<LbWindowId> window_for_opened_tab(View const&, Optional<LbTabId> opener) const;
    void remote_layer_changed(LbWindowId, Compositing::RemoteLayerHostHandle);
    void create_page_host(u64 host_id, WebView::PageHost::RemoteLayerChangeCallback);
    static u32 context_id_of(Compositing::RemoteLayerHostHandle);

    struct WindowState {
        Optional<LbTabId> active_tab;
        Optional<LbTabId> split_tab;
        bool main_host_created { false };
        WebView::IsPrivate is_private { WebView::IsPrivate::No };
        Optional<u64> display_id;
        double refresh_rate { 60.0 };
        // The size of HeadlessWebView's screen, until the shell tells the window's own.
        Gfx::IntSize screen_size { 1920, 1080 };
        bool is_reported { false };
        bool is_focused { false };
    };
    static void apply_window_display(View&, WindowState const&);

    // What a discarded tab needs to come back as the user left it. Ladybird keeps the rest, such as the sessionStorage of
    // the tab, under the state ID.
    struct DiscardedTab {
        WebView::SessionHistorySnapshot history;
        u64 state_id { 0 };
    };

    LbCallbacks m_callbacks;
    Vector<String> m_browser_shortcuts;
    Core::AnonymousBuffer m_theme;
    HashMap<LbTabId, NonnullOwnPtr<View>> m_tabs;
    HashMap<LbTabId, DiscardedTab> m_discarded_tabs;
    // A tab stays here while it has no view, so that its next view gets this too.
    HashTable<LbTabId> m_tabs_that_scripts_may_close;
    // Until this is set, the calls of extensions about windows and tabs wait.
    bool m_startup_windows_reported { false };
    // The history of each tab that the user closed and may reopen, until the shell forgets it.
    HashMap<LbTabId, WebView::SessionHistorySnapshot> m_closed_tabs;
    // What extensions store for a closed or unloaded tab, by the ID of the view that the tab had.
    HashMap<LbTabId, u64> m_kept_extension_values;
    JsonArray m_closed_sessions;
    HashMap<u64, Function<void(Optional<String> error, u64 view_id, Optional<u64> window_key)>> m_reopen_callbacks;
    HashMap<u64, Function<void(IPC::ReplyOr<bool>)>> m_forget_callbacks;
    u64 m_next_closed_session_request_id { 1 };
    // The tab that each new tab starts as a copy of, until the new tab opens.
    HashMap<LbTabId, LbTabId> m_tabs_to_copy;
    OwnPtr<TabHistories> m_tab_histories;
    // Before m_places, whose about:downloads pages use it.
    OwnPtr<DownloadHistory> m_download_history;
    // The shell's key of each tab of a normal window, under which the profile keeps the tab's history.
    HashMap<LbTabId, u64> m_history_keys;
    // The tabs whose history changed since the last save. The engine saves them together, a moment after a change.
    HashTable<LbTabId> m_unsaved_histories;
    RefPtr<Core::Timer> m_history_save_timer;
    RefPtr<Core::Timer> m_location_delivery_timer;
    SystemPreferences m_system_preferences;
    // What the extensions gave each window, as JSON.
    HashMap<LbWindowId, String> m_extension_colors;
    HashMap<LbWindowId, WindowState> m_windows;
    HashMap<LbTabId, LbWindowId> m_tab_windows;
    // The tabs that closed and whose views go away a moment later, with their windows.
    HashMap<LbTabId, LbWindowId> m_closing_tab_windows;
    // The extensions' requests for windows, by the ID that the shell answers them with.
    u64 m_next_window_request_id { 1 };
    HashMap<u64, WebView::ExtensionTabs::WindowRequestCallback> m_window_request_callbacks;
    // The extensions' requests to close a window, which the shell did not answer yet.
    HashMap<u64, LbWindowId> m_window_removals;
    // The requests to close a window that the shell did. Extensions see a window until the views of its tabs are gone,
    // so the engine answers them only then.
    HashMap<u64, LbWindowId> m_closing_windows;
    Optional<URL::URL> m_sent_new_tab_page;
    // 0 means that no window is open.
    LbWindowId m_focused_window { 0 };
    // The shell sends input to the popup by its tab ID, as it does to a tab. The application owns the popup.
    ExtensionPopupInShell* m_popup { nullptr };
    // Ladybird's PictureInPictureManager owns the windows. A window that the manager retired stays until its page closes.
    HashMap<LbTabId, PictureInPictureInShell*> m_picture_in_pictures;
    // Ladybird owns the sidebars. The shell sends input to each by its tab ID.
    HashMap<LbTabId, ExtensionSidebarInShell*> m_sidebars;
    OwnPtr<WebView::ExtensionToolbarIcons> m_toolbar_icons;
    OwnPtr<WebView::ExtensionToolbarIcons> m_tools_item_icons;
    Web::DevicePixelSize m_last_viewport_size { 800, 600 };
    double m_last_device_pixel_ratio { 1.0 };
    u32 m_remote_layer_context_id { 0 };
    OwnPtr<DownloadObserver> m_download_observer;
    mutable HashMap<u64, NonnullRefPtr<Core::Promise<ByteString>>> m_pending_save_paths;
    mutable u64 m_next_save_path_request_id { 1 };
    OwnPtr<AppearanceObserver> m_appearance_observer;
    OwnPtr<Places> m_places;
    bool m_system_prefers_dark { false };
    SystemColors m_system_colors;
    Optional<bool> m_theme_is_dark;
};

}
