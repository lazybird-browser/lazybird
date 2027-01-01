/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/AllOf.h>
#include <AK/AnyOf.h>
#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/LexicalPath.h>
#include <AK/QuickSort.h>
#include <LibCore/EventLoop.h>
#include <LibCore/Timer.h>
#include <LibGfx/Palette.h>
#include <LibGfx/SystemTheme.h>
#include <LibWebCommon/WebView/Utilities.h>
#include <LibWebView/CanonicalTraversable.h>
#include <LibWebView/ExtensionIdle.h>
#include <LibWebView/ExtensionOmnibox.h>
#include <LibWebView/ExtensionPlaces.h>
#include <LibWebView/ExtensionRegistry.h>
#include <LibWebView/ExtensionTheme.h>
#include <LibWebView/NotificationManager.h>
#include <LibWebView/Omnibox.h>
#include <LibWebView/PageHost.h>
#include <LibWebView/PictureInPictureManager.h>
#include <LibWebView/RecordingNotificationBackend.h>
#include <LibWebView/SearchEngine.h>
#include <LibWebView/URL.h>
#include <LibWebView/WebContentPage.h>
#if defined(AK_OS_WINDOWS)
#    include <UI/Qt/DefaultBrowserWindows.h>
#endif
#include <UI/Qt/DownloadPresentation.h>
#include <UI/Qt/ExternalURLHandler.h>

#include "Clipboard.h"
#include "Engine.h"
#include "Extensions.h"
#include "ExternalURLHandler.h"
#include "LbString.h"
#include "Location.h"
#include "MediaControls.h"
#include "Notifications.h"
#include "PictureInPicture.h"
#include "SpellChecking.h"
#include "SystemIdleTime.h"
#include "View.h"

#include <stdlib.h>

namespace Lazybird {

Engine::Engine(ByteString ladybird_app_directory, Vector<String> browser_shortcuts, LbCallbacks callbacks)
    : WebView::Application(move(ladybird_app_directory))
    , m_callbacks(callbacks)
    , m_browser_shortcuts(move(browser_shortcuts))
{
    // The constructor of WebView::Application finds the resources next to the helper processes. So
    // s_ladybird_resource_root is ready here.
    auto theme_path = LexicalPath::join(WebView::s_ladybird_resource_root, "themes"sv, "Default.ini"sv);
    if (auto theme = Gfx::load_system_theme(theme_path.string()); !theme.is_error())
        m_theme = theme.release_value();
    else
        warnln("Lazybird: Unable to load the theme at {}: {}", theme_path, theme.error());

    m_download_observer = make<DownloadObserver>(m_callbacks);
}

void DownloadObserver::send(WebView::FileDownloader::Download const& download, u64 shown_id) const
{
    // The shell also gets private downloads. It forgets them when the private session ends. The private session ends
    // when the last private window closes.
    auto url = download.url.serialize();
    auto const& path = download.destination.string();
    auto status_text = Ladybird::download_status_text(download);
    LbDownload shell_download {
        .id = shown_id,
        .url = lb_string(url),
        .path = lb_string(path),
        .status = static_cast<u32>(download.status),
        .status_text = lb_string(status_text),
        .downloaded_size = download.downloaded_size,
        .total_size = download.total_size.has_value() ? static_cast<i64>(*download.total_size) : -1,
        .bytes_per_second = download.bytes_per_second.value_or(0),
        .can_resume = download.can_resume,
        .can_retry = download.can_retry,
        .created_time = download.created_time.seconds_since_epoch(),
    };
    m_callbacks.download_changed(m_callbacks.context, &shell_download);
}

void DownloadObserver::download_added(WebView::FileDownloader::Download const& download)
{
    m_download_statuses.set(download.id, download.status);
    send(download, shown_download_id(download.id));
}

void DownloadObserver::download_removed(u64 id, WebView::IsPrivate)
{
    m_download_statuses.remove(id);
    m_callbacks.download_removed(m_callbacks.context, shown_download_id(id));
}

void DownloadObserver::download_updated(WebView::FileDownloader::Download const& download)
{
    send(download, shown_download_id(download.id));
    using Status = WebView::FileDownloader::DownloadStatus;
    // Ladybird updates a download often while it runs, and once more each time it ends. A retry can make a download end
    // again. So tell the shell only when the status changes.
    Optional<Status> previous_status = m_download_statuses.get(download.id);
    m_download_statuses.set(download.id, download.status);
    if (previous_status == download.status)
        return;
    if (WebView::FileDownloader::status_is_active(download.status) || download.status == Status::Canceled)
        return;

    auto name = download.destination.basename();

    if (download.status == Status::Completed) {
        auto const& path = download.destination.string();
        m_callbacks.download_finished(m_callbacks.context, name.characters_without_null_termination(), name.length(), path.characters(), path.length());
        return;
    }
    auto message = ByteString::formatted("Unable to download {}: {}", name, download.error.value_or("the download failed"_string));
    m_callbacks.error(m_callbacks.context, message.characters(), message.length());
}

Engine::~Engine()
{
    WebView::ExtensionTabs::set_ui_window_request_handler({});
    WebView::ExtensionTabs::set_ui_tab_successor_handler({});
    WebView::ExtensionTheme::set_ui({});
    WebView::ExtensionIdle::set_ui({});
    WebView::ExtensionPlaces::set_ui({});
    WebView::ExtensionOmnibox::set_ui({});
    // The application ends the windows only after the engine's own members are gone, which the windows use.
    WebView::PictureInPictureManager::the().destroy_all_windows();
    save_tab_histories();
    close_all_tabs();
}

void Engine::close_all_tabs()
{
    // ~Application closes the sidebars too, but only after the members that they use are gone.
    close_all_extension_sidebars();
    m_windows.clear();
    m_tab_windows.clear();
    m_tabs.clear();
    // The history's requests and its omnibox thread must stop before the event loop stops. So destroy the places here.
    m_places = nullptr;
}

View* Engine::find_tab(LbTabId tab_id)
{
    auto it = m_tabs.find(tab_id);
    if (it == m_tabs.end()) {
        // The shell sends input to an extension's popup by its tab ID, as it does to a tab.
        if (m_popup && m_popup->popup_view().tab_id() == tab_id)
            return &m_popup->popup_view();
        if (auto picture_in_picture = m_picture_in_pictures.get(tab_id); picture_in_picture.has_value())
            return &(*picture_in_picture)->view();
        if (auto sidebar = m_sidebars.get(tab_id); sidebar.has_value())
            return &(*sidebar)->sidebar_view();
        return nullptr;
    }
    return it->value.ptr();
}

void Engine::resize_tab(LbTabId tab_id, Web::DevicePixelSize size, double device_pixel_ratio)
{
    // A picture-in-picture window is no viewport for new tabs to start with.
    if (auto picture_in_picture = m_picture_in_pictures.get(tab_id); picture_in_picture.has_value()) {
        (*picture_in_picture)->did_resize(size, device_pixel_ratio);
        return;
    }
    set_last_viewport(size, device_pixel_ratio);
    if (auto* view = find_tab(tab_id))
        view->resize(size, device_pixel_ratio);
}

// Each picture-in-picture window has a page host of its own, apart from those of the browser windows.
static u64 picture_in_picture_page_host_id(LbTabId tab_id)
{
    return (1ull << 63) | tab_id;
}

OwnPtr<WebView::PictureInPictureWindow> Engine::create_picture_in_picture_window(WebView::WebContentPage& requesting_page, WebView::CanonicalTraversable& traversable, Gfx::IntSize video_size)
{
    auto& owner_view = requesting_page.view();
    Optional<LbTabId> owner_tab;
    for (auto const& [tab_id, view] : m_tabs) {
        if (view.ptr() == &owner_view)
            owner_tab = tab_id;
    }
    // Only a tab's video goes to a window. An extension's popup has no place to show the video when it closes.
    if (!owner_tab.has_value())
        return {};

    auto screen_size = WindowState {}.screen_size;
    auto window_id = window_of(*owner_tab);
    if (auto window = window_id.has_value() ? m_windows.get(*window_id) : Optional<WindowState&> {}; window.has_value())
        screen_size = window->screen_size;

    auto size = WebView::PictureInPictureWindow::initial_size(video_size, screen_size);
    auto device_pixel_ratio = owner_view.device_pixel_ratio();
    auto device_size = (size.to_type<double>() * device_pixel_ratio).to_rounded<int>().to_type<Web::DevicePixels>();
    auto view = View::create_picture_in_picture(*this, lb_allocate_tab_id(), owner_view, traversable, device_size, device_pixel_ratio);
    if (view.is_error()) {
        warnln("Lazybird: Unable to open a picture-in-picture window: {}", view.error());
        return {};
    }
    if (window_id.has_value()) {
        if (auto window = m_windows.get(*window_id); window.has_value())
            apply_window_display(*view.value(), *window);
    }
    return make<PictureInPictureInShell>(*this, view.release_value(), *owner_tab, size, video_size, screen_size);
}

void Engine::picture_in_picture_did_open(PictureInPictureInShell& picture_in_picture)
{
    auto tab_id = picture_in_picture.tab_id();
    m_picture_in_pictures.set(tab_id, &picture_in_picture);
    // A view in a page host presents into its remote layer. Where the shell paints copies of the frames, the view must
    // present from CPU memory, as the tabs do outside a page host.
    if (!shows_remote_layer())
        return;
    auto host_id = picture_in_picture_page_host_id(tab_id);
    create_page_host(host_id,
        [this, tab_id](auto host_handle) {
                if (auto picture_in_picture = m_picture_in_pictures.get(tab_id); picture_in_picture.has_value())
                    (*picture_in_picture)->remote_layer_changed(context_id_of(host_handle)); });
    if (auto* page_host = WebView::PageHost::find(host_id)) {
        page_host->add_view(picture_in_picture.view());
        page_host->show_view(&picture_in_picture.view());
    }
}

void Engine::picture_in_picture_will_close(PictureInPictureInShell& picture_in_picture)
{
    auto tab_id = picture_in_picture.tab_id();
    auto host_id = picture_in_picture_page_host_id(tab_id);
    if (auto* page_host = WebView::PageHost::find(host_id)) {
        page_host->remove_view(picture_in_picture.view());
        WebView::PageHost::destroy(host_id);
    }
    m_picture_in_pictures.remove(tab_id);
}

void Engine::close_picture_in_picture(LbTabId tab_id)
{
    if (auto picture_in_picture = m_picture_in_pictures.get(tab_id); picture_in_picture.has_value())
        (*picture_in_picture)->close_by_user();
}

void Engine::create_page_host(u64 host_id, WebView::PageHost::RemoteLayerChangeCallback on_remote_layer_change)
{
    if constexpr (uses_page_hosts)
        WebView::PageHost::create(host_id, move(on_remote_layer_change));
    else
        on_remote_layer_change({});
}

Optional<LbTabId> Engine::tab_showing(WebView::ViewImplementation const& view) const
{
    for (auto const& [tab_id, tab_view] : m_tabs) {
        if (tab_view.ptr() == &view)
            return tab_id;
    }
    return {};
}

NonnullOwnPtr<WebView::NotificationBackend> Engine::create_notification_backend()
{
    return Lazybird::create_notification_backend();
}

#if defined(AK_OS_WINDOWS)
NonnullOwnPtr<WebView::DefaultBrowser> Engine::create_default_browser()
{
    auto default_browser = make<Ladybird::DefaultBrowserWindows>();
    default_browser->refresh();
    return default_browser;
}
#endif

void Engine::system_preferences_changed(SystemPreferences preferences)
{
    auto old = exchange(m_system_preferences, preferences);
    if (old.prefers_reduced_motion != preferences.prefers_reduced_motion)
        platform_motion_preference_changed();
    if (old.prefers_more_contrast != preferences.prefers_more_contrast) {
        platform_contrast_preference_changed();
        for (auto window : m_extension_colors.keys())
            send_extension_colors(window);
    }
    if (old.scrollbars_always_shown != preferences.scrollbars_always_shown)
        platform_scrollbar_visibility_changed();
    if (old.scrollbar_track_press_jumps != preferences.scrollbar_track_press_jumps)
        platform_scrollbar_track_press_behavior_changed();
}

// High contrast needs the colors that the user chose.
void Engine::send_extension_colors(LbWindowId window)
{
    auto colors = m_extension_colors.get(window).copy();
    if (!colors.has_value() || colors->is_empty() || m_system_preferences.prefers_more_contrast)
        colors = "{}"_string;
    m_callbacks.extension_colors_changed(m_callbacks.context, window, lb_string(*colors));
}

bool Engine::should_use_os_geolocation() const
{
    return system_provides_location();
}

void Engine::location_use_may_have_changed()
{
    auto in_use = any_of(m_tabs, [](auto const& entry) { return entry.value->tab_indicator_visible(WebView::TabIndicator::UsingLocation); });
    if (!in_use) {
        if (m_location_delivery_timer)
            m_location_delivery_timer->stop();
        return;
    }
    if (!m_location_delivery_timer) {
        m_location_delivery_timer = Core::Timer::create_repeating(AK::Duration::from_milliseconds(100), [this] {
            deliver_location_updates();
            // A closed tab says nothing as it goes. So the timer looks again each time.
            location_use_may_have_changed();
        });
    }
    if (!m_location_delivery_timer->is_active())
        m_location_delivery_timer->start();
}

OwnPtr<WebView::MediaSessionPlatformBackend> Engine::create_media_session_platform_backend()
{
    auto backend = create_media_controls_backend();
    // Ladybird leaves the backend's commands to the application. Without this, the media keys do nothing.
    if (backend) {
        backend->on_action = [this](auto action, auto seek_offset, auto seek_time, auto fast_seek) {
            media_session_coordinator().handle_action(action, seek_offset, seek_time, fast_seek);
        };
    }
    return backend;
}

void Engine::focus_page_from_notification(WebView::WebContentPage& page)
{
    if (auto tab_id = tab_showing(page.view()); tab_id.has_value())
        m_callbacks.show_tab(m_callbacks.context, *tab_id);
}

void Engine::open_url_in_new_tab_from_notification(URL::URL const& url, Web::PageId, WebView::CanonicalTraversable* traversable, WebView::IsPrivate is_private)
{
    // The tab goes next to the tab of the page that showed the notification, when that tab is still open.
    Optional<LbTabId> opener;
    if (traversable) {
        if (auto view = traversable->view(); view.has_value())
            opener = tab_showing(*view);
    }
    auto view = View::create(*this, lb_allocate_tab_id(), is_private, m_last_viewport_size, m_last_device_pixel_ratio);
    if (view.is_error()) {
        warnln("Lazybird: Unable to open a tab: {}", view.error());
        return;
    }
    auto& tab = adopt_tab(view.release_value(), opener, true);
    tab.load_from_browser_ui(url);
    m_callbacks.show_tab(m_callbacks.context, tab.tab_id());
}

void Engine::record_notifications()
{
    WebView::NotificationManager::the().set_backend(make<WebView::RecordingNotificationBackend>());
}

void Engine::click_notification(StringView title)
{
    auto* recording = WebView::NotificationManager::the().backend().as_recording_backend();
    if (!recording)
        return;
    auto const& shown = recording->shown();
    for (size_t i = shown.size(); i > 0; --i) {
        if (shown[i - 1].data.title.to_utf8() == title) {
            recording->click(shown[i - 1].id);
            return;
        }
    }
}

Optional<LbTabId> Engine::tab_of_view(u64 view_id) const
{
    for (auto const& [tab_id, view] : m_tabs) {
        if (view->view_id() == view_id)
            return tab_id;
    }
    return {};
}

Optional<LbWindowId> Engine::window_of(LbTabId tab_id) const
{
    return m_tab_windows.get(tab_id);
}

Optional<LbTabId> Engine::active_tab_of_focused_window() const
{
    auto window = m_windows.get(m_focused_window);
    if (!window.has_value())
        return {};
    return window->active_tab;
}

void Engine::open_window(LbWindowId window, WebView::IsPrivate is_private)
{
    m_windows.ensure(window).is_private = is_private;
    if (m_focused_window == 0)
        m_focused_window = window;
    // The window starts with the buttons that the shell last heard of, which can be another window's. Extensions that
    // may not run in a private window must not show there.
    send_extension_actions_of(window);
}

WebView::IsPrivate Engine::window_is_private(LbWindowId window_id) const
{
    auto window = m_windows.get(window_id);
    return window.has_value() ? window->is_private : WebView::IsPrivate::No;
}

Optional<LbWindowId> Engine::window_for_opened_tab(View const& view, Optional<LbTabId> opener) const
{
    auto is_private = view.is_private();
    if (opener.has_value()) {
        if (auto window = window_of(*opener); window.has_value() && window_is_private(*window) == is_private)
            return window;
    }
    if (m_windows.contains(m_focused_window) && window_is_private(m_focused_window) == is_private)
        return m_focused_window;
    for (auto const& [window_id, window] : m_windows) {
        if (window.is_private == is_private)
            return window_id;
    }
    return {};
}

void Engine::close_window(LbWindowId window)
{
    // The shell closes the window's tabs before the window. A page host goes away when it holds no view.
    for (auto pane : { LB_PANE_MAIN, LB_PANE_SPLIT, LB_PANE_EXTENSION_POPUP, LB_PANE_EXTENSION_SIDEBAR }) {
        if (auto* page_host = WebView::PageHost::find(page_host_id(window, pane)))
            page_host->show_view(nullptr);
    }
    auto was_private = window_is_private(window);
    m_windows.remove(window);
    m_extension_colors.remove(window);
    if (m_focused_window == window)
        m_focused_window = m_windows.is_empty() ? 0 : m_windows.begin()->key;

    // The private session ends when its last window closes. Its data, its downloads and the zoom levels of its sites go
    // away. The next private window starts a new session.
    if (was_private == WebView::IsPrivate::Yes) {
        bool another_is_private = false;
        for (auto const& [_, other] : m_windows) {
            if (other.is_private == WebView::IsPrivate::Yes)
                another_is_private = true;
        }
        if (!another_is_private)
            reset_private_browsing_session();
    }
}

void Engine::set_focused_window(LbWindowId window)
{
    if (!m_windows.contains(window) || m_focused_window == window)
        return;
    m_focused_window = window;
}

void Engine::set_window_display(LbWindowId window_id, Optional<u64> display_id, double refresh_rate, Gfx::IntSize screen_size)
{
    auto& window = m_windows.ensure(window_id);
    if (!screen_size.is_empty())
        window.screen_size = screen_size;
    if (window.display_id == display_id && window.refresh_rate == refresh_rate)
        return;
    window.display_id = display_id;
    window.refresh_rate = refresh_rate;
    for (auto const& [tab_id, tab_window] : m_tab_windows) {
        if (tab_window != window_id)
            continue;
        if (auto* view = find_tab(tab_id))
            apply_window_display(*view, window);
    }
    if (m_popup && m_popup->window() == window_id)
        apply_window_display(m_popup->popup_view(), window);
    for (auto& [_, sidebar] : m_sidebars) {
        if (sidebar->window() == window_id)
            apply_window_display(sidebar->sidebar_view(), window);
    }
}

void Engine::apply_window_display(View& view, WindowState const& window)
{
    view.set_display_metadata(window.display_id, window.refresh_rate, {});
}

void Engine::report_window(LbWindowId window_id, ShellWindowReport const& shell_report)
{
    WebView::WindowReport report {
        .window_key = window_id,
        .is_popup = false,
        .state = shell_report.state,
        .is_focused = shell_report.is_focused,
        .is_closing = shell_report.is_closing,
        .bounds = shell_report.bounds,
        .title_preface = shell_report.title_preface,
        .view_ids = {},
        .current_index = shell_report.current_index,
        .moved_view_id = {},
        .is_private = window_is_private(window_id) == WebView::IsPrivate::Yes,
    };
    auto count = min(shell_report.tabs.size(), WebView::WindowReport::max_view_count);
    report.view_ids.ensure_capacity(count);
    for (size_t index = 0; index < count; ++index) {
        // A tab that the engine unloaded, or did not load yet, shows no page.
        auto* view = find_tab(shell_report.tabs[index]);
        report.view_ids.unchecked_append(view ? Optional<u64> { view->view_id() } : Optional<u64> {});
    }
    if (report.current_index.has_value() && *report.current_index >= count)
        report.current_index.clear();
    if (shell_report.moved_tab.has_value()) {
        if (auto* view = find_tab(*shell_report.moved_tab))
            report.moved_view_id = view->view_id();
    }
    // Extensions lose the window, with what they stored on it, once they hear that it closes.
    if (report.is_closing && !report.is_private)
        WebView::ExtensionPlaces::keep_session_values(window_id, true, nullptr);
    if (!WebView::ExtensionTabs::window_did_report(report))
        dbgln("Lazybird: Ladybird did not take the report of window {}", window_id);

#if defined(AK_OS_WINDOWS)
    // The user chooses the default browser in the Settings app, and then comes back to a window.
    if (auto window = m_windows.get(window_id); window.has_value()) {
        if (!exchange(window->is_focused, shell_report.is_focused) && shell_report.is_focused)
            default_browser().refresh();
    }
#endif

    if (m_startup_windows_reported)
        return;
    if (auto window = m_windows.get(window_id); window.has_value())
        window->is_reported = true;
    if (all_of(m_windows, [](auto const& entry) { return entry.value.is_reported; })) {
        m_startup_windows_reported = true;
        WebView::ExtensionTabs::ui_did_start();
    }
}

Optional<URL::URL> Engine::url_for_destination(StringView text, u32 destination_kind)
{
    auto kind = destination_kind == LB_LOCATION_BAR_DESTINATION_SEARCH ? WebView::OmniboxDestinationKind::Search : WebView::OmniboxDestinationKind::URL;
    auto destination = WebView::resolve_omnibox_destination(text, kind, settings().search_engine_settings().engine, WebView::AppendTLD::No);
    return destination.visit(
        [](Empty) -> Optional<URL::URL> { return {}; },
        [](auto const& destination) -> Optional<URL::URL> { return destination.url; });
}

void Engine::create_tab(LbTabId tab_id, LbWindowId window, StringView text, u32 destination_kind, Web::DevicePixelSize viewport_size, double device_pixel_ratio, bool active)
{
    set_last_viewport(viewport_size, device_pixel_ratio);

    auto view_or_error = View::create(*this, tab_id, window_is_private(window), viewport_size, device_pixel_ratio);
    if (view_or_error.is_error()) {
        warnln("Lazybird: Unable to open a tab: {}", view_or_error.error());
        m_callbacks.tab_closed(m_callbacks.context, tab_id);
        return;
    }

    auto& view = *view_or_error.value();
    m_tabs.set(tab_id, view_or_error.release_value());
    m_tab_windows.set(tab_id, window);
    add_to_page_host(view, window);
    if (m_tabs_that_scripts_may_close.contains(tab_id))
        view.allow_scripts_to_close();
    if (active)
        set_tab_active(tab_id, true);

    if (auto source = m_kept_extension_values.take(tab_id); source.has_value())
        WebView::ExtensionPlaces::release_session_values(*source, false, view.view_id());
    if (auto source = m_tabs_to_copy.take(tab_id); source.has_value() && copy_tab_into(view, *source))
        return;
    if (auto discarded = m_discarded_tabs.take(tab_id); discarded.has_value()) {
        view.restore_state_of_discarded_tab(discarded->state_id);
        auto restored = view.restore_session_history_from_snapshot(move(discarded->history));
        if (!restored.is_error())
            return;
        warnln("Lazybird: Unable to restore the history of a discarded tab: {}", restored.error());
    }
    if (auto history = m_closed_tabs.take(tab_id); history.has_value()) {
        auto restored = view.restore_session_history_from_snapshot(history.release_value());
        if (!restored.is_error())
            return;
        warnln("Lazybird: Unable to restore the history of a closed tab: {}", restored.error());
    }
    if (auto key = m_history_keys.get(tab_id); key.has_value() && m_tab_histories) {
        if (auto history = m_tab_histories->load(*key); history.has_value()) {
            auto restored = view.restore_session_history_from_snapshot(history.release_value());
            if (!restored.is_error())
                return;
            warnln("Lazybird: Unable to restore the saved history of a tab: {}", restored.error());
        }
    }

    Optional<URL::URL> url;
    if (!text.is_empty())
        url = url_for_destination(text, destination_kind);
    view.load_from_browser_ui(url.value_or_lazy_evaluated([&] { return new_tab_page_url(view.is_private()); }));
}

bool Engine::copy_tab_into(View& view, LbTabId source_id)
{
    // The state goes first: the page must find its sessionStorage as it loads.
    if (auto* source = find_tab(source_id)) {
        view.copy_tab_state_from(source->view_id(), false);
        return view.copy_session_history_from(*source);
    }
    Optional<WebView::SessionHistorySnapshot> history;
    if (auto discarded = m_discarded_tabs.get(source_id); discarded.has_value()) {
        view.copy_tab_state_from(discarded->state_id, true);
        history = discarded->history;
    } else if (auto key = m_history_keys.get(source_id); key.has_value() && m_tab_histories) {
        history = m_tab_histories->load(*key);
    }
    if (!history.has_value())
        return false;
    auto restored = view.restore_session_history_from_snapshot(history.release_value());
    if (restored.is_error())
        warnln("Lazybird: Unable to copy the history of a tab: {}", restored.error());
    return !restored.is_error();
}

void Engine::close_tab(LbTabId tab_id, ClosedTabHistory history)
{
    if (history == ClosedTabHistory::Forget)
        forget_closed_tab_history(tab_id);
    if (auto* view = find_tab(tab_id)) {
        auto window = window_of(tab_id);
        if (history == ClosedTabHistory::Keep && window.has_value() && window_is_private(*window) == WebView::IsPrivate::No) {
            m_closed_tabs.set(tab_id, view->session_history_snapshot());
            keep_extension_values(*view);
        }
        view->close();
    } else {
        m_tabs_that_scripts_may_close.remove(tab_id);
    }
    // A discarded tab keeps its history and its state, as when the engine discarded it.
}

void Engine::allow_scripts_to_close_tab(LbTabId tab_id)
{
    m_tabs_that_scripts_may_close.set(tab_id);
    if (auto* view = find_tab(tab_id))
        view->allow_scripts_to_close();
}

void Engine::set_tab_history_key(LbTabId tab_id, u64 key)
{
    m_history_keys.set(tab_id, key);
    // A tab that the engine opened, such as one from window.open(), has its key only once the shell has the tab.
    if (find_tab(tab_id))
        tab_history_changed(tab_id);
}

void Engine::keep_tab_histories(ReadonlySpan<u64> keys)
{
    if (m_tab_histories)
        m_tab_histories->keep_only(keys);
}

void Engine::tab_history_changed(LbTabId tab_id)
{
    if (!m_tab_histories || !m_history_keys.contains(tab_id))
        return;
    m_unsaved_histories.set(tab_id);
    if (!m_history_save_timer)
        m_history_save_timer = Core::Timer::create_single_shot(AK::Duration::from_seconds(1), [this] { save_tab_histories(); });
    if (!m_history_save_timer->is_active())
        m_history_save_timer->start();
}

void Engine::save_tab_histories()
{
    if (m_history_save_timer)
        m_history_save_timer->stop();
    for (auto tab_id : exchange(m_unsaved_histories, {})) {
        auto key = m_history_keys.get(tab_id);
        auto* view = find_tab(tab_id);
        if (key.has_value() && view && m_tab_histories)
            m_tab_histories->store(*key, view->session_history_snapshot());
    }
}

void Engine::restore_closed_tab_history(LbTabId closed_tab, LbTabId tab_id)
{
    if (auto history = m_closed_tabs.take(closed_tab); history.has_value())
        m_closed_tabs.set(tab_id, history.release_value());
    if (auto source = m_kept_extension_values.take(closed_tab); source.has_value())
        m_kept_extension_values.set(tab_id, *source);
    if (auto discarded = m_discarded_tabs.take(closed_tab); discarded.has_value())
        m_discarded_tabs.set(tab_id, discarded.release_value());
}

void Engine::forget_closed_tab_history(LbTabId tab_id)
{
    m_closed_tabs.remove(tab_id);
    if (auto source = m_kept_extension_values.take(tab_id); source.has_value())
        WebView::ExtensionPlaces::release_session_values(*source, false, {});
    if (auto discarded = m_discarded_tabs.take(tab_id); discarded.has_value())
        WebView::ViewImplementation::forget_state_of_discarded_tab(discarded->state_id);
}

void Engine::discard_tab(View& view, u64 generation)
{
    // Ladybird gives the final answer. The tab may have started to do something that the user would miss. It also gives
    // no state for a tab that an extension discards, as Ladybird unloads the page of such a tab and keeps its view.
    auto state_id = view.keep_state_for_discarding(generation);
    if (!state_id.has_value())
        return;
    m_discarded_tabs.set(view.tab_id(), { .history = view.session_history_snapshot(), .state_id = *state_id });
    keep_extension_values(view);
    view.close_to_discard();
}

void Engine::keep_extension_values(View const& view)
{
    WebView::ExtensionPlaces::keep_session_values(view.view_id(), false, &view);
    m_kept_extension_values.set(view.tab_id(), view.view_id());
}

void Engine::set_closed_sessions(StringView json)
{
    auto sessions = JsonValue::from_string(json);
    VERIFY(!sessions.is_error());
    m_closed_sessions = sessions.release_value().as_array();
    WebView::ExtensionPlaces::closed_sessions_changed();
}

String Engine::closed_sessions_for_extensions(u64 max_results) const
{
    // Ladybird finds the title and the icon of a closed tab by the ID of its view.
    auto with_source_view = [this](JsonObject tab) {
        if (auto tab_id = tab.get_u64("tab"sv); tab_id.has_value()) {
            if (auto view_id = m_kept_extension_values.get(*tab_id); view_id.has_value())
                tab.set("sourceView"sv, *view_id);
        }
        tab.remove("tab"sv);
        return tab;
    };
    Vector<JsonObject> entries;
    for (auto const& session : m_closed_sessions.values()) {
        if (entries.size() >= max_results)
            break;
        auto entry = with_source_view(session.as_object());
        if (auto tabs = entry.get_array("tabs"sv); tabs.has_value()) {
            JsonArray tabs_with_source_views;
            for (auto const& tab : tabs->values())
                tabs_with_source_views.must_append(with_source_view(tab.as_object()));
            entry.set("tabs"sv, move(tabs_with_source_views));
        }
        entries.append(move(entry));
    }
    return WebView::ExtensionPlaces::serialize_closed_sessions(entries);
}

void Engine::closed_session_reopened(u64 request_id, LbTabId tab_id, LbWindowId window_id)
{
    auto on_done = m_reopen_callbacks.take(request_id);
    if (!on_done.has_value())
        return;
    if (window_id != 0)
        (*on_done)({}, 0, window_id);
    else if (auto* view = find_tab(tab_id))
        (*on_done)({}, view->view_id(), {});
    else
        (*on_done)("Could not restore object using sessionId."_string, 0, {});
}

void Engine::closed_session_forgotten(u64 request_id, bool forgotten)
{
    if (auto on_done = m_forget_callbacks.take(request_id); on_done.has_value())
        (*on_done)(forgotten);
}

void Engine::answer_extensions_about_places()
{
    auto ui = m_places->ui_for_extensions();
    ui.read_closed_sessions = [this](u64 max_results, auto on_done) { on_done(closed_sessions_for_extensions(max_results)); };
    ui.restore_closed_session = [this](Optional<u64> closed_session, auto on_done) {
        auto request_id = m_next_closed_session_request_id++;
        m_reopen_callbacks.set(request_id, move(on_done));
        m_callbacks.reopen_closed_session(m_callbacks.context, request_id, closed_session.value_or(0));
    };
    ui.forget_closed_session = [this](Optional<u64> window_id, u64 closed_session, bool is_window, auto on_done) {
        auto request_id = m_next_closed_session_request_id++;
        m_forget_callbacks.set(request_id, move(on_done));
        m_callbacks.forget_closed_session(m_callbacks.context, request_id, closed_session, is_window, window_id.value_or(0));
    };
    WebView::ExtensionPlaces::set_ui(move(ui));
}

void Engine::unload_tab(LbTabId tab_id)
{
    auto* view = find_tab(tab_id);
    if (!view)
        return;
    auto reason = view->unload_by_user_or_explain();
    if (!reason.has_value())
        return;
    m_callbacks.notice(m_callbacks.context, lb_string("Lazybird can't unload this tab"sv), lb_string(*reason));
}

int64_t Engine::tabs_unloaded_along(LbTabId tab_id)
{
    auto* view = find_tab(tab_id);
    if (!view)
        return LB_UNLOAD_CHECK_KEPT;
    auto other_tabs = view->other_tabs_to_unload_by_user(MonotonicTime::now());
    if (!other_tabs.has_value())
        return LB_UNLOAD_CHECK_KEPT;
    return static_cast<int64_t>(other_tabs->size());
}

void Engine::set_tab_pinned(LbTabId tab_id, bool pinned)
{
    if (auto* view = find_tab(tab_id))
        view->set_pinned(pinned);
}

void Engine::set_tab_active(LbTabId tab_id, bool active)
{
    auto* view = find_tab(tab_id);
    auto window_id = window_of(tab_id);
    if (!view || !window_id.has_value())
        return;
    auto& window = m_windows.ensure(*window_id);

    if (!active) {
        if (window.active_tab == tab_id)
            window.active_tab.clear();
        // The tab in the second pane of the split stays visible while the split is open.
        if (window.split_tab != tab_id)
            view->set_active(false);
        return;
    }

    // The user moved between the two panes of the split. Both panes stay visible, so do not hide the other tab.
    if (window.split_tab == tab_id) {
        window.active_tab = tab_id;
        view->set_active(true);
        send_extension_actions_of(*window_id);
        return;
    }

    if (window.active_tab.has_value() && *window.active_tab != tab_id && window.active_tab != window.split_tab) {
        if (auto* previous_view = find_tab(*window.active_tab))
            previous_view->set_active(false);
    }
    window.active_tab = tab_id;
    view->set_active(true);
    // The page host shows the previous tab until this tab replaces it. So the page area does not go blank between the
    // two tabs.
    if (auto* page_host = WebView::PageHost::find(page_host_id(*window_id, LB_PANE_MAIN)))
        page_host->show_view(view);
    // The toolbar buttons of extensions show their state for the active tab.
    send_extension_actions_of(*window_id);
}

void Engine::move_tab_to_window(LbTabId tab_id, LbWindowId new_window)
{
    auto* view = find_tab(tab_id);
    auto old_window = window_of(tab_id);
    if (!view || old_window == new_window)
        return;
    // The engine opens a tab in no window when no window is as private as the tab. Then the shell opens a window for
    // the tab.
    if (!old_window.has_value()) {
        m_tab_windows.set(tab_id, new_window);
        m_windows.ensure(new_window);
        add_to_page_host(*view, new_window);
        view->send_state();
        return;
    }
    if (auto window = m_windows.get(*old_window); window.has_value() && window->split_tab == tab_id)
        set_split_tab(*old_window, {});
    auto& window = m_windows.ensure(*old_window);
    if (window.active_tab == tab_id)
        window.active_tab.clear();
    if (auto* page_host = WebView::PageHost::find(page_host_id(*old_window, LB_PANE_MAIN)))
        page_host->remove_view(*view);
    view->set_active(false);
    m_tab_windows.set(tab_id, new_window);
    m_windows.ensure(new_window);
    add_to_page_host(*view, new_window);
}

void Engine::set_split_tab(LbWindowId window_id, Optional<LbTabId> tab_id)
{
    auto& window = m_windows.ensure(window_id);
    if (window.split_tab == tab_id)
        return;
    auto main_host_id = page_host_id(window_id, LB_PANE_MAIN);
    auto split_host_id = page_host_id(window_id, LB_PANE_SPLIT);

    if (window.split_tab.has_value()) {
        if (auto* view = find_tab(*window.split_tab)) {
            if (auto* page_host = WebView::PageHost::find(split_host_id))
                page_host->remove_view(*view);
            if (auto* page_host = WebView::PageHost::find(main_host_id))
                page_host->add_view(*view);
            if (window.active_tab != window.split_tab)
                view->set_active(false);
        }
    }
    window.split_tab = tab_id;

    auto* view = tab_id.has_value() ? find_tab(*tab_id) : nullptr;
    if (!view || window_of(*tab_id) != window_id) {
        window.split_tab.clear();
        if (auto* page_host = WebView::PageHost::find(split_host_id))
            page_host->show_view(nullptr);
        return;
    }

    if (!WebView::PageHost::find(split_host_id)) {
        create_page_host(split_host_id,
            [this, window_id](auto host_handle) { m_callbacks.remote_layer_changed(m_callbacks.context, window_id, LB_PANE_SPLIT, context_id_of(host_handle)); });
    }
    if (window.active_tab == tab_id)
        window.active_tab.clear();
    if (auto* page_host = WebView::PageHost::find(main_host_id))
        page_host->remove_view(*view);
    if (auto* page_host = WebView::PageHost::find(split_host_id)) {
        page_host->add_view(*view);
        page_host->show_view(view);
    }
    view->set_active(true);
}

void Engine::begin_synchronized_resize(LbWindowId window_id, LbPane pane, u64 token)
{
    if (auto* page_host = WebView::PageHost::find(page_host_id(window_id, pane)))
        page_host->begin_synchronized_resize(token);
}

void Engine::await_synchronized_resize_frame(LbWindowId window_id, LbPane pane, u64 token, Gfx::IntSize size)
{
    // A pane without a page host has no frames to hold. The shell waits for the token, so send it at once.
    auto* page_host = WebView::PageHost::find(page_host_id(window_id, pane));
    if (!page_host) {
        synchronized_resize_frame_held(token);
        return;
    }
    // An error is a missed deadline or a lost layer. The shell still waits for the token.
    page_host->await_synchronized_resize_frame(token, size, [token](IPC::ReplyOr<void>) { synchronized_resize_frame_held(token); });
}

void Engine::commit_synchronized_resize(LbWindowId window_id, LbPane pane, u64 token)
{
    auto* page_host = WebView::PageHost::find(page_host_id(window_id, pane));
    if (!page_host) {
        synchronized_resize_committed(token);
        return;
    }
    page_host->commit_synchronized_resize(token, [token](IPC::ReplyOr<void>) { synchronized_resize_committed(token); });
}

u32 Engine::context_id_of(Compositing::RemoteLayerHostHandle host_handle)
{
    if (host_handle.kind == Compositing::RemoteLayerHostKind::CoreAnimationContext)
        return static_cast<u32>(host_handle.id);
    return 0;
}

void Engine::add_to_page_host(View& view, LbWindowId window_id)
{
    auto& window = m_windows.ensure(window_id);
    apply_window_display(view, window);
    auto host_id = page_host_id(window_id, LB_PANE_MAIN);
    if (!window.main_host_created) {
        window.main_host_created = true;
        // With LAZYBIRD_COPY_FRAMES=1, the shell paints copies of the frames, as it does without remote layers.
        if (auto copy_frames = getenv("LAZYBIRD_COPY_FRAMES"); copy_frames && *copy_frames && *copy_frames != '0') {
            dbgln("Lazybird: Copying the frames of pages to the shell");
            m_callbacks.remote_layer_changed(m_callbacks.context, window_id, LB_PANE_MAIN, 0);
            return;
        }
        create_page_host(host_id,
            [this, window_id](auto host_handle) { remote_layer_changed(window_id, host_handle); });
    }
    if (auto* page_host = WebView::PageHost::find(host_id))
        page_host->add_view(view);
}

void Engine::remote_layer_changed(LbWindowId window_id, Compositing::RemoteLayerHostHandle host_handle)
{
    auto context_id = context_id_of(host_handle);
    if (context_id != 0)
        dbgln("Lazybird: The page area of window {} shows CoreAnimation context {}", window_id, context_id);

    // The Compositor has remote layers for all windows or for none. So one context ID applies to all windows.
    m_remote_layer_context_id = context_id;
    // The Compositor commits frames into a remote layer only when the frames can stay on the GPU. Without a remote
    // layer, the pages present their frames from CPU memory.
    for (auto& [_, view] : m_tabs)
        view->set_presents_from_cpu_memory(!shows_remote_layer());
    for (auto& [_, picture_in_picture] : m_picture_in_pictures)
        picture_in_picture->view().set_presents_from_cpu_memory(!shows_remote_layer());
    for (auto& [_, sidebar] : m_sidebars)
        sidebar->sidebar_view().set_presents_from_cpu_memory(!shows_remote_layer());
    m_callbacks.remote_layer_changed(m_callbacks.context, window_id, LB_PANE_MAIN, context_id);

    if (!shows_remote_layer()) {
        if (auto window = m_windows.get(window_id); window.has_value() && window->active_tab.has_value()) {
            if (auto* view = find_tab(*window->active_tab))
                view->send_frame();
        }
    }
}

View& Engine::adopt_tab(NonnullOwnPtr<View> view, Optional<LbTabId> opener, bool activate, InNewWindow in_new_window)
{
    auto tab_id = view->tab_id();
    auto& adopted_view = *view;
    m_tabs.set(tab_id, move(view));
    // The shell opens a window for a tab that has none.
    auto window_id = in_new_window == InNewWindow::Yes ? Optional<LbWindowId> {} : window_for_opened_tab(adopted_view, opener);
    if (window_id.has_value()) {
        m_tab_windows.set(tab_id, *window_id);
        add_to_page_host(adopted_view, *window_id);
    }
    // The shell looks for the opener in the tab's window. So send 0 (no opener) when the opener is in another window.
    auto opener_in_window = opener.has_value() && window_id.has_value() && window_of(*opener) == window_id ? *opener : 0;
    m_callbacks.tab_opened(m_callbacks.context, tab_id, opener_in_window, window_id.value_or(0), activate, adopted_view.is_private() == WebView::IsPrivate::Yes);
    adopted_view.report_page_background();
    return adopted_view;
}

void Engine::tab_did_close(View& view)
{
    auto tab_id = view.tab_id();
    if (auto window_id = window_of(tab_id); window_id.has_value()) {
        // A tab ends only after its page does, so its window can be gone by now. The window must not come back here:
        // window_for_opened_tab() would choose it for tabs that the shell then has no window for.
        auto window = m_windows.get(*window_id);
        if (window.has_value() && window->active_tab == tab_id)
            window->active_tab.clear();
        if (window.has_value() && window->split_tab == tab_id) {
            window->split_tab.clear();
            if (auto* page_host = WebView::PageHost::find(page_host_id(*window_id, LB_PANE_SPLIT)))
                page_host->show_view(nullptr);
        }
    }
    if (auto window_id = m_tab_windows.take(tab_id); window_id.has_value())
        m_closing_tab_windows.set(tab_id, *window_id);
    // The profile keeps the history that the tab has as it closes. A discarded tab keeps its key for when it comes back.
    if (m_unsaved_histories.contains(tab_id))
        save_tab_histories();
    if (!view.is_discarding()) {
        m_history_keys.remove(tab_id);
        m_tabs_that_scripts_may_close.remove(tab_id);
    }
    if (view.is_discarding()) {
        m_callbacks.tab_discarded(m_callbacks.context, tab_id);
    } else {
        m_callbacks.tab_closed(m_callbacks.context, tab_id);
    }

    // The view calls this function from its own code. So destroy the view later, after that call returns.
    Core::deferred_invoke([this, tab_id] {
        m_tabs.remove(tab_id);
        m_closing_tab_windows.remove(tab_id);
        answer_window_removals();
    });
}

Optional<WebView::ViewImplementation&> Engine::active_web_view() const
{
    auto active_tab = active_tab_of_focused_window();
    if (!active_tab.has_value())
        return {};
    auto it = m_tabs.find(*active_tab);
    if (it == m_tabs.end())
        return {};
    return const_cast<View&>(*it->value);
}

Optional<WebView::ViewImplementation&> Engine::open_blank_new_tab(Web::HTML::ActivateTab activate_tab, WebView::ViewImplementation const* related_view, MayBePrivate may_be_private) const
{
    auto& engine = const_cast<Engine&>(*this);

    auto is_private = WebView::IsPrivate::No;
    if (may_be_private == MayBePrivate::Yes) {
        if (related_view)
            is_private = related_view->is_private();
        else if (auto active_view = active_web_view(); active_view.has_value())
            is_private = active_view->is_private();
    }

    Optional<LbTabId> opener;
    if (related_view) {
        for (auto const& [tab_id, view] : m_tabs) {
            if (view.ptr() == related_view) {
                opener = tab_id;
                break;
            }
        }
    }

    auto view = View::create(engine, lb_allocate_tab_id(), is_private, m_last_viewport_size, m_last_device_pixel_ratio);
    if (view.is_error()) {
        warnln("Lazybird: Unable to open a tab: {}", view.error());
        return {};
    }
    return engine.adopt_tab(view.release_value(), opener, activate_tab == Web::HTML::ActivateTab::Yes);
}

bool Engine::supports_clipboard_type(ClipboardType type) const
{
    return type == ClipboardType::Text;
}

void Engine::read_clipboard_text(ClipboardType, Function<void(Utf16String)> on_read) const
{
    read_item_from_system_clipboard(m_callbacks, [on_read = move(on_read)](Web::Clipboard::SystemClipboardItem item) mutable {
        for (auto const& representation : item.system_clipboard_representations) {
            auto const* text = representation.data.get_pointer<ByteString>();
            if (text && representation.name == "text/plain"sv) {
                on_read(Utf16String::from_utf8_with_replacement_character(text->view()));
                return;
            }
        }
        on_read({});
    });
}

void Engine::set_clipboard_text(String text, ClipboardType)
{
    Web::Clipboard::SystemClipboardItem item;
    item.system_clipboard_representations.append({ .name = "text/plain"_string, .data = text.to_byte_string() });
    write_item_to_system_clipboard(m_callbacks, item);
}

void Engine::read_clipboard_item(Function<void(Web::Clipboard::SystemClipboardItem)> on_read) const
{
    read_item_from_system_clipboard(m_callbacks, move(on_read));
}

void Engine::insert_clipboard_item(Web::Clipboard::SystemClipboardItem item)
{
    write_item_to_system_clipboard(m_callbacks, item);
}

NonnullRefPtr<Core::Promise<ByteString>> Engine::ask_user_for_download_path(ByteString const& file) const
{
    auto promise = Core::Promise<ByteString>::construct();
    auto request_id = m_next_save_path_request_id++;
    m_pending_save_paths.set(request_id, promise);
    m_callbacks.choose_save_path(m_callbacks.context, request_id, file.characters(), file.length());
    return promise;
}

void Engine::save_path_chosen(u64 request_id, Optional<ByteString> path)
{
    auto promise = m_pending_save_paths.take(request_id);
    if (!promise.has_value())
        return;
    if (path.has_value())
        (*promise)->resolve(path.release_value());
    else
        (*promise)->reject(Error::from_errno(ECANCELED));
}

void Engine::display_download_confirmation_dialog(StringView download_name, LexicalPath const& path) const
{
    auto const& path_string = path.string();
    m_callbacks.download_finished(m_callbacks.context, download_name.characters_without_null_termination(), download_name.length(), path_string.characters(), path_string.length());
}

void Engine::display_error_dialog(StringView error_message) const
{
    m_callbacks.error(m_callbacks.context, error_message.characters_without_null_termination(), error_message.length());
}

AppearanceObserver::AppearanceObserver(Engine& engine)
    : WebView::SettingsObserver(WebView::Application::settings())
    , m_engine(engine)
{
}

void AppearanceObserver::appearance_changed()
{
    m_engine.appearance_settings_changed();
}

void AppearanceObserver::tab_settings_changed()
{
    m_engine.send_tab_settings();
}

void AppearanceObserver::restore_previous_session_changed()
{
    m_engine.send_tab_settings();
}

void AppearanceObserver::new_tab_page_url_changed()
{
    m_engine.send_new_tab_page();
}

void AppearanceObserver::search_engine_settings_changed()
{
    m_engine.send_welcome_settings();
}

void AppearanceObserver::content_blocker_settings_changed()
{
    m_engine.send_welcome_settings();
}

void Engine::clear_history_since(UnixDateTime since, Function<void(bool)> on_complete) const
{
    on_complete(!m_places || m_places->clear_history_since(since));
}

void Engine::resolve_external_url_handler(URL::URL const& url, WebView::ExternalURLHandlerCallback callback) const
{
#if defined(AK_OS_LINUX)
    // A link that this browser would open itself stays in it. This ID is the APP_ID of script/bundle-linux.
    Ladybird::resolve_external_url_handler(url, "com.lazybirdbrowser.Lazybird"_string, move(callback));
#elif defined(AK_OS_WINDOWS)
    Ladybird::resolve_external_url_handler(url, move(callback));
#else
    Lazybird::resolve_external_url_handler(url, move(callback));
#endif
}

void Engine::open_devtools()
{
    if (!devtools_enabled()) {
        if (auto result = toggle_devtools_enabled(); result.is_error()) {
            display_error_dialog(ByteString::formatted("Unable to start the developer tools: {}", result.error()));
            return;
        }
    }
    auto port = bound_devtools_port().value_or(WebView::default_devtools_port);
    if (auto result = launch_devtools_client(); result.is_error()) {
        // A client that is already connected shows the developer tools. So do nothing.
        if (result.error().string_literal() == "A DevTools client is already connected"sv)
            return;
        // Ladybird finds only /Applications/Firefox.app or a firefox on the PATH. Any other Firefox can connect from
        // about:debugging. So the message tells the user how.
        display_error_dialog(ByteString::formatted("{}. Connect Firefox to localhost:{} from about:debugging to use the developer tools.", result.error(), port));
    }
}

void Engine::close_devtools()
{
    if (devtools_enabled())
        (void)toggle_devtools_enabled();
}

void Engine::on_devtools_enabled() const
{
    m_callbacks.devtools_changed(m_callbacks.context, true, *bound_devtools_port());
}

void Engine::on_devtools_disabled() const
{
    m_callbacks.devtools_changed(m_callbacks.context, false, 0);
}

void Engine::did_close_devtools_connection()
{
    // Any program on the computer can connect to the server and run scripts in the pages. So the server stops with its
    // client. This also ends the Firefox that Ladybird started, as Ladybird's own version of this function does. The
    // server calls this function, so it must not be destroyed before the function returns.
    Core::deferred_invoke([this] { close_devtools(); });
}

void Engine::choose_extension_to_install()
{
    m_callbacks.choose_extension_file(m_callbacks.context);
}

static void add_prompt_lines(Vector<LbPromptLine>& lines, Vector<WebView::ExtensionPermissionGroup> const& groups)
{
    for (auto const& group : groups) {
        lines.append({ .is_heading = true, .text = lb_string(group.heading) });
        for (auto const& line : group.lines)
            lines.append({ .is_heading = false, .text = lb_string(line) });
    }
}

void Engine::show_extension_install_prompt(WebView::ExtensionInstallPrompt const& prompt)
{
    Vector<LbPromptLine> lines;
    add_prompt_lines(lines, prompt.groups);
    // The user accepted the kept permissions before. So the prompt shows them after the new permissions.
    if (prompt.kept_intro.has_value()) {
        lines.append({ .is_heading = true, .text = lb_string(*prompt.kept_intro) });
        add_prompt_lines(lines, prompt.kept_groups);
    }
    auto accept_label = prompt.is_reapproval ? "Keep"_string : prompt.is_update ? "Update"_string
                                                                                : "Add"_string;
    LbExtensionPrompt shell_prompt {
        .kind = LB_EXTENSION_PROMPT_INSTALL,
        .request_id = prompt.request_id,
        .title = lb_string(prompt.title),
        .subtitle = lb_string(prompt.version_line),
        .intro = lb_string(prompt.intro),
        .lines = lines.data(),
        .line_count = lines.size(),
        .notice = lb_string(prompt.notice),
        .accept_label = lb_string(accept_label),
    };
    m_callbacks.extension_prompt(m_callbacks.context, &shell_prompt);
}

void Engine::show_extension_permission_prompt(WebView::ExtensionPermissionPrompt const& prompt)
{
    Vector<LbPromptLine> lines;
    add_prompt_lines(lines, prompt.groups);
    auto accept_label = "Allow"_string;
    LbExtensionPrompt shell_prompt {
        .kind = LB_EXTENSION_PROMPT_PERMISSIONS,
        .request_id = prompt.request_id,
        .title = lb_string(prompt.title),
        .subtitle = {},
        .intro = lb_string(prompt.intro),
        .lines = lines.data(),
        .line_count = lines.size(),
        .notice = {},
        .accept_label = lb_string(accept_label),
    };
    m_callbacks.extension_prompt(m_callbacks.context, &shell_prompt);
}

void Engine::close_extension_permission_prompt(u64 request_id)
{
    m_callbacks.extension_permission_prompt_withdrawn(m_callbacks.context, request_id);
}

void Engine::show_extension_notice(String const& title, String const& text)
{
    m_callbacks.notice(m_callbacks.context, lb_string(title), lb_string(text));
}

void Engine::open_urls_from_another_browser(Vector<URL::URL> urls, WebView::IsPrivate is_private)
{
    if (urls.is_empty())
        urls.append(new_tab_page_url(is_private));
    Optional<LbTabId> last_tab;
    for (auto const& url : urls) {
        auto view = View::create(*this, lb_allocate_tab_id(), is_private, m_last_viewport_size, m_last_device_pixel_ratio);
        if (view.is_error())
            continue;
        auto& tab = adopt_tab(view.release_value(), {}, true);
        tab.load_from_browser_ui(url);
        last_tab = tab.tab_id();
    }
    // The user is in the application that opened the link, so the window has to come to the front.
    if (last_tab.has_value())
        m_callbacks.show_tab(m_callbacks.context, *last_tab);
}

void Engine::did_start()
{
#if defined(AK_OS_LINUX)
    Ladybird::initialize_external_url_handler(Core::EventLoop::current());
#endif
    browser_process().on_new_tab = [this](Vector<URL::URL> const& urls) { open_urls_from_another_browser(urls, WebView::IsPrivate::No); };
    browser_process().on_new_window = [this](Vector<URL::URL> const& urls, WebView::IsPrivate is_private) { open_urls_from_another_browser(urls, is_private); };

    // Each page asks whether there is a spell checker when it starts. So it's set before the shell opens a tab.
    set_spell_checker(create_spell_checker());
    m_download_history = DownloadHistory::open(m_callbacks);
    m_places = make<Places>(m_callbacks, m_download_history.ptr());
    m_tab_histories = TabHistories::open();
    m_appearance_observer = make<AppearanceObserver>(*this);
    update_theme();
    send_appearance_settings();
    send_tab_settings();
    send_extension_actions();
    send_extension_keywords();
    send_new_tab_page();
    send_welcome_settings();
    watch_system_preferences([this](SystemPreferences preferences) { system_preferences_changed(preferences); });
    WebView::ExtensionTheme::set_ui([this](u64 window_key, String const& colors_json) {
        m_extension_colors.set(window_key, colors_json);
        send_extension_colors(window_key);
    });
    WebView::ExtensionTabs::set_ui_window_request_handler([this](WebView::WindowRequest const& request, WebView::ExtensionTabs::WindowRequestCallback on_done) { window_requested(request, move(on_done)); });
    WebView::ExtensionTabs::set_ui_tab_successor_handler([this](u64 view_id, Optional<u64> successor_view_id) {
        auto tab = tab_of_view(view_id);
        if (!tab.has_value())
            return;
        auto successor = successor_view_id.has_value() ? tab_of_view(*successor_view_id) : Optional<LbTabId> {};
        // Ladybird names an unloaded tab by the view that it had, whose ID is also the ID of the tab's kept state.
        if (successor_view_id.has_value() && !successor.has_value()) {
            for (auto const& [discarded_tab, discarded] : m_discarded_tabs) {
                if (discarded.state_id == *successor_view_id)
                    successor = discarded_tab;
            }
        }
        m_callbacks.tab_successor_changed(m_callbacks.context, *tab, successor.value_or(0));
    });
    answer_extensions_about_places();
    answer_extensions_about_location_bar();
    WebView::ExtensionIdle::set_ui([](Function<void(IPC::ReplyOr<u64>)> on_reply) {
        query_system_idle_seconds([on_reply = move(on_reply)](u64 seconds) { on_reply(seconds); });
    });
}

void Engine::set_system_appearance(bool dark, SystemColors colors)
{
    m_system_prefers_dark = dark;
    m_system_colors = colors;
    // The selection colors can change when the appearance does not. So clear the cached value. Then update_theme()
    // applies the new colors.
    m_theme_is_dark.clear();
    update_theme();
    // An extension can have another toolbar icon for a dark interface.
    send_extension_actions();
}

void Engine::appearance_settings_changed()
{
    update_theme();
    send_appearance_settings();
    send_extension_actions();
}

bool Engine::websites_prefer_dark() const
{
    auto const& appearance = settings().appearance();
    switch (appearance.website_color_scheme) {
    case WebView::ThemePreference::System:
        return m_system_prefers_dark;
    case WebView::ThemePreference::Light:
        return false;
    case WebView::ThemePreference::Dark:
        return true;
    }
    VERIFY_NOT_REACHED();
}

// The browser's own pages follow the interface theme, not the color scheme of websites.
Web::CSS::PreferredColorScheme Engine::interface_color_scheme() const
{
    switch (settings().appearance().interface_theme) {
    case WebView::ThemePreference::System:
        return m_system_prefers_dark ? Web::CSS::PreferredColorScheme::Dark : Web::CSS::PreferredColorScheme::Light;
    case WebView::ThemePreference::Light:
        return Web::CSS::PreferredColorScheme::Light;
    case WebView::ThemePreference::Dark:
        return Web::CSS::PreferredColorScheme::Dark;
    }
    VERIFY_NOT_REACHED();
}

void Engine::update_theme()
{
    auto dark = websites_prefer_dark();
    if (m_theme_is_dark == dark) {
        // The interface theme can change when the theme of websites does not. The browser's own pages follow the
        // interface theme, so update them.
        for (auto& [_, view] : m_tabs)
            view->update_interface_color_scheme();
        return;
    }

    auto theme_path = LexicalPath::join(WebView::s_ladybird_resource_root, "themes"sv, dark ? "Dark.ini"sv : "Default.ini"sv);
    auto theme = Gfx::load_system_theme(theme_path.string());
    if (theme.is_error()) {
        warnln("Lazybird: Unable to load the theme at {}: {}", theme_path, theme.error());
        return;
    }
    m_theme_is_dark = dark;

    // The palette writes into the buffer of the theme. The pages get that buffer, so they get these colors.
    auto palette = Gfx::Palette(Gfx::PaletteImpl::create_with_anonymous_buffer(theme.value()));
    palette.set_color(Gfx::ColorRole::Selection, dark ? m_system_colors.dark_selection : m_system_colors.light_selection);
    palette.set_color(Gfx::ColorRole::LightSelection, m_system_colors.light_selection);
    palette.set_color(Gfx::ColorRole::DarkSelection, m_system_colors.dark_selection);
    palette.set_color(Gfx::ColorRole::InactiveSelection, Gfx::Color(183, 183, 183, 153));
    palette.set_flag(Gfx::FlagRole::IsDark, dark);

    m_theme = theme.release_value();
    set_browser_system_theme(m_theme);
    for (auto& [_, view] : m_tabs)
        view->apply_theme(m_theme, dark);
}

static StringView color_theme_name(WebView::ColorTheme color_theme)
{
    switch (color_theme) {
    case WebView::ColorTheme::Neutral:
        return "neutral"sv;
    case WebView::ColorTheme::Harbor:
        return "harbor"sv;
    case WebView::ColorTheme::Glacier:
        return "glacier"sv;
    case WebView::ColorTheme::Lagoon:
        return "lagoon"sv;
    case WebView::ColorTheme::Moss:
        return "moss"sv;
    case WebView::ColorTheme::Saffron:
        return "saffron"sv;
    case WebView::ColorTheme::Copper:
        return "copper"sv;
    case WebView::ColorTheme::Cherry:
        return "cherry"sv;
    case WebView::ColorTheme::Blossom:
        return "blossom"sv;
    case WebView::ColorTheme::Lavender:
        return "lavender"sv;
    }
    VERIFY_NOT_REACHED();
}

// Ladybird keeps the setters of some settings to its own settings page. But Settings takes changes from another process
// in the format of the settings file, with only the members that change, and tells its observers of them.
static void change_setting(StringView name, JsonValue value)
{
    JsonObject changes;
    changes.set(name, move(value));
    WebView::Application::settings().apply_changes(changes.serialized());
}

void Engine::set_color_theme(StringView name)
{
    JsonObject appearance;
    appearance.set("colorTheme"sv, name);
    change_setting("appearance"sv, move(appearance));
}

void Engine::send_appearance_settings() const
{
    auto const& appearance = settings().appearance();
    auto color_theme = color_theme_name(appearance.color_theme);
    LbAppearanceSettings shell_settings {
        .interface_theme = static_cast<u32>(appearance.interface_theme),
        .website_color_scheme = static_cast<u32>(appearance.website_color_scheme),
        .color_theme = { color_theme.characters_without_null_termination(), color_theme.length() },
        .show_bookmarks_bar = static_cast<u32>(appearance.show_bookmarks_bar),
        .show_home_button = appearance.show_home_button,
    };
    m_callbacks.appearance_settings_changed(m_callbacks.context, &shell_settings);
}

void Engine::send_downloads() const
{
    if (m_download_history) {
        for (auto const& download : m_download_history->earlier_downloads())
            m_download_observer->send(download, download.id);
    }
    for (auto const& download : const_cast<Engine*>(this)->file_downloader().downloads())
        m_download_observer->send(download, shown_download_id(download.id));
}

void Engine::send_tab_settings() const
{
    auto const& tabs = settings().tab_settings();
    LbTabSettings shell_settings {
        .horizontal_tab_width = static_cast<u32>(tabs.horizontal_tab_min_width_preset),
        .vertical_tabs = tabs.vertical_tabs_enabled,
        .vertical_tabs_expanded = tabs.vertical_tabs_expanded,
        .vertical_tabs_expand_on_hover = tabs.vertical_tabs_expand_on_hover,
        .vertical_tabs_on_right = tabs.vertical_tabs_position == WebView::VerticalTabsPosition::Right,
        .everything_in_sidebar = tabs.everything_in_sidebar,
        .vertical_tabs_width = tabs.vertical_tabs_expanded_width.value_or(0),
        .restore_previous_session = settings().restore_previous_session(),
    };
    m_callbacks.tab_settings_changed(m_callbacks.context, &shell_settings);
}

URL::URL Engine::new_tab_page_url(WebView::IsPrivate is_private) const
{
    if (!has_extension_registry())
        return settings().new_tab_page_url();
    // Ladybird picks the page of the newest extension that names one, unless the user chose a page.
    return extension_registry().resolve_new_tab_page_url(is_private, settings().new_tab_page_url());
}

void Engine::send_new_tab_page()
{
    auto url = new_tab_page_url(WebView::IsPrivate::No);
    if (m_sent_new_tab_page == url)
        return;
    m_sent_new_tab_page = url;
    auto serialized = url.serialize().to_byte_string();
    m_callbacks.new_tab_page_changed(m_callbacks.context, lb_string(serialized));
}

void Engine::set_tab_settings(LbTabSettings const& shell_settings)
{
    auto tabs = settings().tab_settings();
    if (shell_settings.horizontal_tab_width <= LB_HORIZONTAL_TAB_WIDTH_LARGE)
        tabs.horizontal_tab_min_width_preset = static_cast<WebView::HorizontalTabMinWidthPreset>(shell_settings.horizontal_tab_width);
    tabs.vertical_tabs_enabled = shell_settings.vertical_tabs;
    tabs.vertical_tabs_expanded = shell_settings.vertical_tabs_expanded;
    tabs.vertical_tabs_expand_on_hover = shell_settings.vertical_tabs_expand_on_hover;
    tabs.vertical_tabs_position = shell_settings.vertical_tabs_on_right ? WebView::VerticalTabsPosition::Right : WebView::VerticalTabsPosition::Left;
    tabs.everything_in_sidebar = shell_settings.everything_in_sidebar;
    if (shell_settings.vertical_tabs_width == 0)
        tabs.vertical_tabs_expanded_width.clear();
    else
        tabs.vertical_tabs_expanded_width = static_cast<u16>(min(shell_settings.vertical_tabs_width, NumericLimits<u16>::max()));
    settings().set_tab_settings(tabs);
    if (settings().restore_previous_session() != shell_settings.restore_previous_session)
        change_setting("restorePreviousSession"sv, shell_settings.restore_previous_session);
}

// Settings lists the built-in search engines first, and does not tell where the user's own start.
static ReadonlySpan<WebView::SearchEngine> builtin_search_engines()
{
    auto& settings = WebView::Application::settings();
    size_t custom_engine_count = 0;
    if (auto json = JsonValue::from_string(settings.serialized()); !json.is_error() && json.value().is_object()) {
        if (auto search = json.value().as_object().get_object("searchEngine"sv); search.has_value()) {
            if (auto custom = search->get_array("custom"sv); custom.has_value())
                custom_engine_count = custom->size();
        }
    }
    auto engines = settings.search_engines();
    return engines.slice(0, engines.size() - min(custom_engine_count, engines.size()));
}

struct GeneralFilterList {
    StringView identifier;
    StringView description;
};

// The built-in lists that are not for one language, as in Ladybird's settings/content_blocker_lists.rs. Settings does
// not give their descriptions, and does not tell them from the other lists.
static constexpr Array GENERAL_FILTER_LISTS {
    GeneralFilterList { "easyList"sv, "Blocks advertising on English-language websites."sv },
    GeneralFilterList { "easyPrivacy"sv, "Blocks tracking scripts, pixels, and other tracking requests."sv },
    GeneralFilterList { "easyListCookie"sv, "Blocks cookie banners and other cookie notices."sv },
    GeneralFilterList { "fanboyAnnoyances"sv, "Blocks pop-ups, social widgets, newsletters, and other annoyances."sv },
    GeneralFilterList { "fanboySocial"sv, "Blocks social media widgets and other social content."sv },
    GeneralFilterList { "adblockWarningRemoval"sv, "Blocks warnings aimed at people who use a content blocker."sv },
};

void Engine::set_search_engine(StringView name, bool suggestions)
{
    JsonObject search;
    search.set("engine"sv, name.is_empty() ? JsonValue {} : JsonValue { name });
    search.set("suggestions"sv, suggestions);
    change_setting("searchEngine"sv, move(search));
}

void Engine::send_welcome_settings() const
{
    auto const& search = settings().search_engine_settings();

    Vector<LbSearchEngine> shell_engines;
    for (auto const& engine : builtin_search_engines())
        shell_engines.append({ .name = lb_string(engine.name), .has_suggestions = engine.suggestions_url.has_value() });
    quick_sort(shell_engines, [](auto const& a, auto const& b) {
        return StringView { a.name.characters, a.name.length } < StringView { b.name.characters, b.name.length };
    });

    Vector<LbFilterList> shell_lists;
    for (auto const& general_list : GENERAL_FILTER_LISTS) {
        auto found = settings().content_blocker_list(general_list.identifier);
        if (!found.has_value())
            continue;
        auto const& list = *found;
        shell_lists.append({
            .identifier = lb_string(list.identifier),
            .name = lb_string(list.name),
            .description = lb_string(general_list.description),
            .enabled = list.enabled,
        });
    }

    LbWelcomeSettings shell_settings {
        .first_run_complete = settings().first_run_complete(),
        .search_engines = shell_engines.data(),
        .search_engine_count = shell_engines.size(),
        .search_engine = search.engine.has_value() ? lb_string(search.engine->name) : LbString {},
        .search_suggestions = search.suggestions,
        .content_blocking = settings().content_blocker_enabled(),
        .filter_lists = shell_lists.data(),
        .filter_list_count = shell_lists.size(),
    };
    m_callbacks.welcome_settings_changed(m_callbacks.context, &shell_settings);
}

// As about:welcome does: the content blocker downloads the enabled lists, and keeps them up to date.
void Engine::set_content_blocking(bool enabled)
{
    settings().set_content_blocker_enabled(enabled);
    JsonObject features;
    features.set("contentBlockerSubscriptionUpdates"sv, enabled);
    JsonObject background_networking;
    background_networking.set("features"sv, move(features));
    change_setting("backgroundNetworking"sv, move(background_networking));
    if (!enabled)
        return;
    for (auto const& list : settings().content_blocker_lists()) {
        if (list.enabled)
            download_content_blocker_list_if_needed(Badge<Engine> {}, list.identifier);
    }
}

void Engine::set_filter_list_enabled(StringView identifier, bool enabled)
{
    JsonObject built_in_lists;
    built_in_lists.set(identifier, enabled);
    JsonObject content_blockers;
    content_blockers.set("builtInLists"sv, move(built_in_lists));
    change_setting("contentBlockers"sv, move(content_blockers));
    if (enabled && settings().content_blocker_enabled())
        download_content_blocker_list_if_needed(Badge<Engine> {}, identifier);
}

void Engine::complete_first_run()
{
    if (auto result = settings().complete_first_run(); result.is_error())
        warnln("Lazybird: Unable to save the settings: {}", result.error());
    // No observer hears of the change.
    send_welcome_settings();
}

}
