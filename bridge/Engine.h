/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/HashMap.h>
#include <AK/NonnullOwnPtr.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibWebView/Application.h>
#include <LibWebView/ExtensionToolbarIcons.h>
#include <LibWebView/FileDownloader.h>
#include <LibWebView/Settings.h>

#include "Places.h"
#include "SystemColors.h"
#include "zanybird_bridge.h"

namespace Zanybird {

class Engine;
class View;

// Each window of the shell has a page host for each of its panes: the page area, which shows the window's active tab, the
// second pane of a split, and the popup of an extension's toolbar button.
constexpr u64 page_host_id(ZbWindowId window, ZbPane pane)
{
    return window * 4 + static_cast<u64>(pane) + 1;
}

// The page host held a frame for a synchronized resize, or let it go; see zanybird_bridge.cpp.
void synchronized_resize_frame_held(u64 token);
void synchronized_resize_committed(u64 token);

// Tells the engine when the settings that the shell's interface follows change.
class AppearanceObserver final : public WebView::SettingsObserver {
    AK_ALLOC_WITH_KMALLOC;

public:
    explicit AppearanceObserver(Engine& engine);

private:
    virtual void appearance_changed() override;
    virtual void tab_settings_changed() override;
    virtual void restore_previous_session_changed() override;

    Engine& m_engine;
};

// Tells the shell when a download finishes or fails.
class DownloadObserver final : public WebView::FileDownloaderObserver {
    AK_ALLOC_WITH_KMALLOC;

public:
    explicit DownloadObserver(ZbCallbacks const& callbacks)
        : m_callbacks(callbacks)
    {
    }

    // Tells the shell of the download as it is now.
    void send(WebView::FileDownloader::Download const&) const;

private:
    virtual void download_added(WebView::FileDownloader::Download const&) override;
    virtual void download_updated(WebView::FileDownloader::Download const&) override;
    virtual void download_removed(u64 id, WebView::IsPrivate) override;

    ZbCallbacks const& m_callbacks;

    HashMap<u64, WebView::FileDownloader::DownloadStatus> m_download_statuses;
};

// The browser, which runs in the process of the GPUI shell rather than in a Hub of its own. Each tab is a View, which
// hands its frames and its state to the shell through the callbacks.
class Engine final : public WebView::Application {
    WEB_VIEW_APPLICATION(Engine)

public:
    virtual ~Engine() override;

    ZbCallbacks const& callbacks() const { return m_callbacks; }

    void open_window(ZbWindowId, WebView::IsPrivate);
    void close_window(ZbWindowId);
    void set_focused_window(ZbWindowId);

    void create_tab(ZbTabId, ZbWindowId, StringView text, Web::DevicePixelSize, double device_pixel_ratio, bool active);
    void close_tab(ZbTabId);
    void set_tab_active(ZbTabId, bool);
    void move_tab_to_window(ZbTabId, ZbWindowId);
    // Shows the tab in the second pane of the window's split, beside its active tab, or ends the split.
    void set_split_tab(ZbWindowId, Optional<ZbTabId>);
    void begin_synchronized_resize(ZbWindowId, u64 token);
    void await_synchronized_resize_frame(ZbWindowId, u64 token, Gfx::IntSize);
    void commit_synchronized_resize(ZbWindowId, u64 token);
    View* find_tab(ZbTabId);
    Optional<ZbWindowId> window_of(ZbTabId) const;
    Optional<ZbTabId> active_tab_of_focused_window() const;

    // A tab that the engine opened for a page, as one that the page opened with window.open().
    View& adopt_tab(NonnullOwnPtr<View>, Optional<ZbTabId> opener, bool activate);
    void tab_did_close(View&);

    Core::AnonymousBuffer const& theme() const { return m_theme; }
    Places& places() { return *m_places; }
    bool theme_is_dark() const { return m_theme_is_dark.value_or(false); }

    // The viewport of the tab the shell opened last, which the tabs that pages open start out with.
    void set_last_viewport(Web::DevicePixelSize size, double device_pixel_ratio)
    {
        m_last_viewport_size = size;
        m_last_device_pixel_ratio = device_pixel_ratio;
    }

    void close_all_tabs();

    // Whether the frames of the active tab go to the screen through the remote layer, rather than through the shell.
    bool shows_remote_layer() const { return m_remote_layer_context_id != 0; }

    // The user chose where to save a download, or chose not to save it.
    void save_path_chosen(u64 request_id, Optional<ByteString> path);

    // Starts what needs the settings, which the application reads once it is created.
    void did_start();
    void set_system_appearance(bool dark, SystemColors);
    void appearance_settings_changed();
    void send_tab_settings() const;
    void set_tab_settings(ZbTabSettings const&);
    void send_downloads() const;

    // Starts the developer tools' server and opens its client, Firefox, or stops the server.
    void open_devtools();
    void close_devtools();

    // The toolbar buttons of the extensions, and their popups; see Extensions.cpp.
    void send_extension_actions();
    void click_extension_action(ZbTabId, StringView extension_id);
    void open_extension_options(ZbTabId, StringView extension_id);
    void set_extension_pinned(StringView extension_id, bool pinned);
    void show_extension_popup_view(View&, ZbWindowId);
    void extension_popup_view_will_close(View&, ZbWindowId);
    void extension_popup_shown(ZbTabId popup_tab);
    void close_extension_popup_of(ZbTabId owner_tab);

private:
    Engine(ByteString ladybird_app_directory, ZbCallbacks callbacks);

    // ^WebView::Application
    // NB: The engine is the browser of its profile, as Ladybird is: a second one started with the profile hands its URLs
    //     to this one and stops. Owning the profile is what lets it install and remove extensions.
    virtual bool should_coordinate_browser_process() const override { return true; }
    virtual bool should_use_os_geolocation() const override { return false; }
    virtual Optional<WebView::ViewImplementation&> active_web_view() const override;
    virtual bool ui_places_tabs_in_windows() const override { return true; }
    virtual Optional<WebView::ViewImplementation&> open_blank_new_tab(Web::HTML::ActivateTab, WebView::ViewImplementation const* related_view, MayBePrivate) const override;
    virtual bool supports_system_menu_bar() const override { return true; }
    virtual bool supports_vertical_tabs() const override { return true; }
    virtual bool supports_clipboard_type(ClipboardType) const override;
    virtual Utf16String clipboard_text(ClipboardType) const override;
    virtual void set_clipboard_text(String, ClipboardType) override;
    virtual Web::Clipboard::SystemClipboardItem clipboard_item() const override;
    virtual void insert_clipboard_item(Web::Clipboard::SystemClipboardItem) override;
    virtual NonnullRefPtr<Core::Promise<ByteString>> ask_user_for_download_path(ByteString const& file) const override;
    virtual void display_download_confirmation_dialog(StringView download_name, LexicalPath const& path) const override;
    virtual void display_error_dialog(StringView error_message) const override;
    virtual Web::CSS::PreferredColorScheme interface_color_scheme() const override;
    virtual void did_clear_history_since(UnixDateTime) const override;
    virtual void resolve_external_url_handler(URL::URL const&, WebView::ExternalURLHandlerCallback) const override;
    virtual void on_devtools_enabled() const override;
    virtual void on_devtools_disabled() const override;
    virtual void choose_extension_to_install() override;
    virtual void show_extension_install_prompt(WebView::ExtensionInstallPrompt const&) override;
    virtual void show_extension_permission_prompt(WebView::ExtensionPermissionPrompt const&) override;
    virtual void show_extension_notice(String const& title, String const& text) override;
    virtual void extensions_did_change() override;
    virtual OwnPtr<WebView::ExtensionPopup> create_extension_popup(WebView::ViewImplementation& owner_view, String extension_id) override;

    // Whether pages get the dark palette: as the settings say, or as the system's appearance is.
    bool websites_prefer_dark() const;
    // Gives every page the palette of the appearance they follow.
    void update_theme();
    void send_appearance_settings() const;
    // Opens tabs for the URLs that a second Zanybird started with the profile was asked to open.
    void open_urls_from_another_browser(Vector<URL::URL>);

    // Puts a tab in the page host of the window, which shows the active one in its remote layer.
    void add_to_page_host(View&, ZbWindowId);
    WebView::IsPrivate window_is_private(ZbWindowId) const;
    // The window that a tab the engine opened goes in: the opener's, the focused one, or any other, whichever is as
    // private as the tab. None is, when the tab is the first of its kind.
    Optional<ZbWindowId> window_for_opened_tab(View const&, Optional<ZbTabId> opener) const;
    void remote_layer_changed(ZbWindowId, Compositing::RemoteLayerHostHandle);
    static u32 context_id_of(Compositing::RemoteLayerHostHandle);

    struct WindowState {
        Optional<ZbTabId> active_tab;
        Optional<ZbTabId> split_tab;
        bool main_host_created { false };
        WebView::IsPrivate is_private { WebView::IsPrivate::No };
    };

    ZbCallbacks m_callbacks;
    Core::AnonymousBuffer m_theme;
    HashMap<ZbTabId, NonnullOwnPtr<View>> m_tabs;
    HashMap<ZbWindowId, WindowState> m_windows;
    HashMap<ZbTabId, ZbWindowId> m_tab_windows;
    // The window that the user works in, which the tabs that come from elsewhere go to.
    ZbWindowId m_focused_window { 0 };
    // The view of the extension popup that is open, if any, whose input comes as a tab's does.
    View* m_popup_view { nullptr };
    OwnPtr<WebView::ExtensionToolbarIcons> m_toolbar_icons;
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
