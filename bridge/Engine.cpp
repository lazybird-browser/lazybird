/*
 * Copyright (c) 2026, the Zedbird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/LexicalPath.h>
#include <LibCore/EventLoop.h>
#include <LibGfx/Palette.h>
#include <LibGfx/SystemTheme.h>
#include <LibWebCommon/WebView/Utilities.h>
#include <LibWebView/ExtensionRegistry.h>
#include <LibWebView/PageHost.h>
#include <LibWebView/URL.h>

#include "Clipboard.h"
#include "Engine.h"
#include "View.h"

#include <stdlib.h>

namespace Zedbird {

// The window has one page area, which shows the active tab.

Engine::Engine(ByteString ladybird_app_directory, ZbCallbacks callbacks)
    : WebView::Application(move(ladybird_app_directory))
    , m_callbacks(callbacks)
{
    // NB: The application found its resources next to the helper processes when it was constructed.
    auto theme_path = LexicalPath::join(WebView::s_ladybird_resource_root, "themes"sv, "Default.ini"sv);
    if (auto theme = Gfx::load_system_theme(theme_path.string()); !theme.is_error())
        m_theme = theme.release_value();
    else
        warnln("Zedbird: Unable to load the theme at {}: {}", theme_path, theme.error());

    m_download_observer = make<DownloadObserver>(m_callbacks);
}

void DownloadObserver::send(WebView::FileDownloader::Download const& download) const
{
    // NB: Private downloads are no one else's to see, and the shell has no private windows.
    if (download.is_private == WebView::IsPrivate::Yes)
        return;
    auto url = download.url.serialize();
    auto const& path = download.destination.string();
    auto error = download.error.has_value() ? download.error->to_byte_string() : ByteString {};
    auto url_bytes = url.bytes_as_string_view();
    ZbDownload shell_download {
        .id = download.id,
        .url = { url_bytes.characters_without_null_termination(), url_bytes.length() },
        .path = { path.characters(), path.length() },
        .status = static_cast<u32>(download.status),
        .downloaded_size = download.downloaded_size,
        .total_size = download.total_size.has_value() ? static_cast<i64>(*download.total_size) : -1,
        .bytes_per_second = download.bytes_per_second.has_value() ? static_cast<i64>(*download.bytes_per_second) : -1,
        .error = { download.error.has_value() ? error.characters() : nullptr, error.length() },
        .can_resume = download.can_resume,
        .can_retry = download.can_retry,
        .is_waiting_to_retry = download.is_waiting_to_retry,
        .created_time = download.created_time.seconds_since_epoch(),
    };
    m_callbacks.download_changed(m_callbacks.context, &shell_download);
}

void DownloadObserver::download_added(WebView::FileDownloader::Download const& download)
{
    m_download_statuses.set(download.id, download.status);
    send(download);
}

void DownloadObserver::download_removed(u64 id, WebView::IsPrivate is_private)
{
    m_download_statuses.remove(id);
    if (is_private == WebView::IsPrivate::No)
        m_callbacks.download_removed(m_callbacks.context, id);
}

void DownloadObserver::download_updated(WebView::FileDownloader::Download const& download)
{
    send(download);
    using Status = WebView::FileDownloader::DownloadStatus;
    // NB: A download is updated often while it runs, and once more each time it ends, which a retry can make happen
    //     again.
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
    close_all_tabs();
}

void Engine::close_all_tabs()
{
    m_active_tab.clear();
    m_tabs.clear();
    // NB: The history's requests and its omnibox thread go before the event loop does.
    m_places = nullptr;
}

View* Engine::find_tab(ZbTabId tab_id)
{
    auto it = m_tabs.find(tab_id);
    if (it == m_tabs.end()) {
        // An extension's popup takes input as a tab does.
        if (m_popup_view && m_popup_view->tab_id() == tab_id)
            return m_popup_view;
        return nullptr;
    }
    return it->value.ptr();
}

void Engine::create_tab(ZbTabId tab_id, StringView text, Web::DevicePixelSize viewport_size, double device_pixel_ratio, bool active)
{
    set_last_viewport(viewport_size, device_pixel_ratio);

    auto view_or_error = View::create(*this, tab_id, viewport_size, device_pixel_ratio);
    if (view_or_error.is_error()) {
        warnln("Zedbird: Unable to open a tab: {}", view_or_error.error());
        m_callbacks.tab_closed(m_callbacks.context, tab_id);
        return;
    }

    auto& view = *view_or_error.value();
    m_tabs.set(tab_id, view_or_error.release_value());
    add_to_page_host(view);
    if (active)
        set_tab_active(tab_id, true);

    Optional<URL::URL> url;
    if (!text.is_empty())
        url = WebView::sanitize_url(text, settings().search_engine_settings().engine);
    view.load_from_browser_ui(url.value_or(URL::URL::about("newtab"sv)));
}

void Engine::close_tab(ZbTabId tab_id)
{
    if (auto* view = find_tab(tab_id))
        view->close();
}

void Engine::set_tab_active(ZbTabId tab_id, bool active)
{
    auto* view = find_tab(tab_id);
    if (!view)
        return;

    if (!active) {
        if (m_active_tab == tab_id)
            m_active_tab.clear();
        // NB: The tab in the split's second pane shows for as long as the split does.
        if (m_split_tab != tab_id)
            view->set_active(false);
        return;
    }

    // The user moved between the two panes of the split, which both show.
    if (m_split_tab == tab_id) {
        m_active_tab = tab_id;
        view->set_active(true);
        return;
    }

    if (m_active_tab.has_value() && *m_active_tab != tab_id && m_active_tab != m_split_tab) {
        if (auto* previous_view = find_tab(*m_active_tab))
            previous_view->set_active(false);
    }
    m_active_tab = tab_id;
    view->set_active(true);
    // NB: The tab that was shown before stays in the layer until this one replaces it, so the page area never goes
    //     blank in between.
    if (auto* page_host = WebView::PageHost::find(PAGE_HOST_ID))
        page_host->show_view(view);
    // The toolbar buttons of extensions show what the extensions set for the tab that shows.
    send_extension_actions();
}

void Engine::set_split_tab(Optional<ZbTabId> tab_id)
{
    if (m_split_tab == tab_id)
        return;

    // The tab that was in the second pane goes back to the first page host, hidden unless it is the active one.
    if (m_split_tab.has_value()) {
        if (auto* view = find_tab(*m_split_tab)) {
            if (auto* page_host = WebView::PageHost::find(SPLIT_PAGE_HOST_ID))
                page_host->remove_view(*view);
            if (auto* page_host = WebView::PageHost::find(PAGE_HOST_ID))
                page_host->add_view(*view);
            if (m_active_tab != m_split_tab)
                view->set_active(false);
        }
    }
    m_split_tab = tab_id;

    auto* view = tab_id.has_value() ? find_tab(*tab_id) : nullptr;
    if (!view) {
        m_split_tab.clear();
        if (auto* page_host = WebView::PageHost::find(SPLIT_PAGE_HOST_ID))
            page_host->show_view(nullptr);
        return;
    }

    if (!WebView::PageHost::find(SPLIT_PAGE_HOST_ID)) {
        WebView::PageHost::create(SPLIT_PAGE_HOST_ID,
            {
                .on_remote_layer_change = [this](auto host_handle) {
                    u32 context_id = 0;
                    if (host_handle.kind == Compositing::RemoteLayerHostKind::CoreAnimationContext)
                        context_id = static_cast<u32>(host_handle.id);
                    m_callbacks.remote_layer_changed(m_callbacks.context, ZB_PANE_SPLIT, context_id); },
                .on_synchronized_resize_frame_held = [](u64) {},
                .on_synchronized_resize_committed = [](u64) {},
            });
    }
    if (m_active_tab == tab_id)
        m_active_tab.clear();
    if (auto* page_host = WebView::PageHost::find(PAGE_HOST_ID))
        page_host->remove_view(*view);
    if (auto* page_host = WebView::PageHost::find(SPLIT_PAGE_HOST_ID)) {
        page_host->add_view(*view);
        page_host->show_view(view);
    }
    view->set_active(true);
}

void Engine::add_to_page_host(View& view)
{
    if (!m_page_host_created) {
        m_page_host_created = true;
        // ZEDBIRD_COPY_FRAMES=1 has the shell paint copies of the frames instead, as where there are no remote layers.
        if (auto copy_frames = getenv("ZEDBIRD_COPY_FRAMES"); copy_frames && *copy_frames && *copy_frames != '0') {
            dbgln("Zedbird: Copying the frames of pages to the shell");
            m_callbacks.remote_layer_changed(m_callbacks.context, ZB_PANE_MAIN, 0);
            return;
        }
        WebView::PageHost::create(PAGE_HOST_ID,
            {
                .on_remote_layer_change = [this](auto host_handle) { remote_layer_changed(host_handle); },
                // The shell does not hold its commits for the page's frames while it resizes.
                .on_synchronized_resize_frame_held = [](u64) {},
                .on_synchronized_resize_committed = [](u64) {},
            });
    }
    if (auto* page_host = WebView::PageHost::find(PAGE_HOST_ID))
        page_host->add_view(view);
}

void Engine::remote_layer_changed(Compositing::RemoteLayerHostHandle host_handle)
{
    u32 context_id = 0;
    if (host_handle.kind == Compositing::RemoteLayerHostKind::CoreAnimationContext)
        context_id = static_cast<u32>(host_handle.id);
    dbgln("Zedbird: The page area shows CoreAnimation context {}", context_id);

    m_remote_layer_context_id = context_id;
    // The Compositor only commits frames into the layer that it can leave on the GPU.
    for (auto& [_, view] : m_tabs)
        view->set_presents_from_cpu_memory(!shows_remote_layer());
    m_callbacks.remote_layer_changed(m_callbacks.context, ZB_PANE_MAIN, context_id);

    if (!shows_remote_layer() && m_active_tab.has_value()) {
        if (auto* view = find_tab(*m_active_tab))
            view->send_frame();
    }
}

View& Engine::adopt_tab(NonnullOwnPtr<View> view, Optional<ZbTabId> opener, bool activate)
{
    auto tab_id = view->tab_id();
    auto& adopted_view = *view;
    m_tabs.set(tab_id, move(view));
    add_to_page_host(adopted_view);
    m_callbacks.tab_opened(m_callbacks.context, tab_id, opener.value_or(0), activate);
    return adopted_view;
}

void Engine::tab_did_close(View& view)
{
    auto tab_id = view.tab_id();
    if (m_active_tab == tab_id)
        m_active_tab.clear();
    if (m_split_tab == tab_id) {
        m_split_tab.clear();
        if (auto* page_host = WebView::PageHost::find(SPLIT_PAGE_HOST_ID))
            page_host->show_view(nullptr);
    }
    m_callbacks.tab_closed(m_callbacks.context, tab_id);

    // NB: The view is in the middle of telling us, so it goes once it is done.
    Core::deferred_invoke([this, tab_id] {
        m_tabs.remove(tab_id);
    });
}

Optional<WebView::ViewImplementation&> Engine::active_web_view() const
{
    if (!m_active_tab.has_value())
        return {};
    auto it = m_tabs.find(*m_active_tab);
    if (it == m_tabs.end())
        return {};
    return const_cast<View&>(*it->value);
}

Optional<WebView::ViewImplementation&> Engine::open_blank_new_tab(Web::HTML::ActivateTab activate_tab, WebView::ViewImplementation const* related_view, MayBePrivate) const
{
    auto& engine = const_cast<Engine&>(*this);

    Optional<ZbTabId> opener;
    if (related_view) {
        for (auto const& [tab_id, view] : m_tabs) {
            if (view.ptr() == related_view) {
                opener = tab_id;
                break;
            }
        }
    }

    auto view = View::create(engine, zb_allocate_tab_id(), m_last_viewport_size, m_last_device_pixel_ratio);
    if (view.is_error()) {
        warnln("Zedbird: Unable to open a tab: {}", view.error());
        return {};
    }
    return engine.adopt_tab(view.release_value(), opener, activate_tab == Web::HTML::ActivateTab::Yes);
}

bool Engine::supports_clipboard_type(ClipboardType type) const
{
    return type == ClipboardType::Text;
}

Utf16String Engine::clipboard_text(ClipboardType) const
{
    auto text = read_text_from_system_clipboard();
    return Utf16String::from_utf8_with_replacement_character(text.view());
}

void Engine::set_clipboard_text(String text, ClipboardType)
{
    write_text_to_system_clipboard(text.bytes_as_string_view());
}

Web::Clipboard::SystemClipboardItem Engine::clipboard_item() const
{
    Web::Clipboard::SystemClipboardItem item;
    auto text = read_text_from_system_clipboard();
    if (!text.is_empty())
        item.system_clipboard_representations.append({ .name = "text/plain"_string, .data = move(text) });
    return item;
}

void Engine::insert_clipboard_item(Web::Clipboard::SystemClipboardItem item)
{
    // FIXME: Put the other representations on the system clipboard too.
    for (auto const& representation : item.system_clipboard_representations) {
        auto const* data = representation.data.get_pointer<ByteString>();
        if (!data)
            continue;
        if (representation.name == "text/plain"sv) {
            write_text_to_system_clipboard(*data);
            return;
        }
        if (representation.name == "image/png"sv) {
            write_png_to_system_clipboard(data->bytes());
            return;
        }
    }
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

void Engine::did_clear_history_since(UnixDateTime since) const
{
    if (m_places)
        m_places->clear_history_since(since);
}

void Engine::choose_extension_to_install()
{
    m_callbacks.choose_extension_file(m_callbacks.context);
}

static ZbString zb_string_of(String const& string)
{
    auto bytes = string.bytes_as_string_view();
    return { bytes.characters_without_null_termination(), bytes.length() };
}

static void add_prompt_lines(Vector<ZbPromptLine>& lines, Vector<WebView::ExtensionPermissionGroup> const& groups)
{
    for (auto const& group : groups) {
        lines.append({ .is_heading = true, .text = zb_string_of(group.heading) });
        for (auto const& line : group.lines)
            lines.append({ .is_heading = false, .text = zb_string_of(line) });
    }
}

void Engine::show_extension_install_prompt(WebView::ExtensionInstallPrompt const& prompt)
{
    Vector<ZbPromptLine> lines;
    add_prompt_lines(lines, prompt.groups);
    // NB: What an update keeps was accepted before, so it comes after what is new.
    if (prompt.kept_intro.has_value()) {
        lines.append({ .is_heading = true, .text = zb_string_of(*prompt.kept_intro) });
        add_prompt_lines(lines, prompt.kept_groups);
    }
    auto accept_label = prompt.is_reapproval ? "Keep"_string : prompt.is_update ? "Update"_string
                                                                                : "Add"_string;
    ZbExtensionPrompt shell_prompt {
        .kind = ZB_EXTENSION_PROMPT_INSTALL,
        .request_id = prompt.request_id,
        .title = zb_string_of(prompt.title),
        .subtitle = zb_string_of(prompt.version_line),
        .intro = zb_string_of(prompt.intro),
        .lines = lines.data(),
        .line_count = lines.size(),
        .notice = zb_string_of(prompt.notice),
        .accept_label = zb_string_of(accept_label),
    };
    m_callbacks.extension_prompt(m_callbacks.context, &shell_prompt);
}

void Engine::show_extension_permission_prompt(WebView::ExtensionPermissionPrompt const& prompt)
{
    Vector<ZbPromptLine> lines;
    add_prompt_lines(lines, prompt.groups);
    auto accept_label = "Allow"_string;
    ZbExtensionPrompt shell_prompt {
        .kind = ZB_EXTENSION_PROMPT_PERMISSIONS,
        .request_id = prompt.request_id,
        .title = zb_string_of(prompt.title),
        .subtitle = {},
        .intro = zb_string_of(prompt.intro),
        .lines = lines.data(),
        .line_count = lines.size(),
        .notice = {},
        .accept_label = zb_string_of(accept_label),
    };
    m_callbacks.extension_prompt(m_callbacks.context, &shell_prompt);
}

void Engine::show_extension_notice(String const& title, String const& text)
{
    m_callbacks.notice(m_callbacks.context, zb_string_of(title), zb_string_of(text));
}

void Engine::open_urls_from_another_browser(Vector<URL::URL> urls)
{
    if (urls.is_empty())
        urls.append(URL::URL::about("newtab"sv));
    for (auto const& url : urls) {
        auto view = View::create(*this, zb_allocate_tab_id(), m_last_viewport_size, m_last_device_pixel_ratio);
        if (view.is_error())
            continue;
        adopt_tab(view.release_value(), {}, true).load_from_browser_ui(url);
    }
}

void Engine::did_start()
{
    // A second Zedbird started with the profile hands its URLs to this one.
    browser_process().on_new_tab = [this](Vector<URL::URL> const& urls) { open_urls_from_another_browser(urls); };
    browser_process().on_new_window = [this](Vector<URL::URL> const& urls, WebView::IsPrivate) { open_urls_from_another_browser(urls); };

    m_places = make<Places>(m_callbacks);
    m_appearance_observer = make<AppearanceObserver>(*this);
    update_theme();
    send_appearance_settings();
    send_tab_settings();
    send_extension_actions();
}

void Engine::set_system_appearance(bool dark, SystemColors colors)
{
    m_system_prefers_dark = dark;
    m_system_colors = colors;
    // NB: The selection colors may have changed even where the appearance has not.
    m_theme_is_dark.clear();
    update_theme();
}

void Engine::appearance_settings_changed()
{
    update_theme();
    send_appearance_settings();
}

bool Engine::websites_prefer_dark() const
{
    auto const& appearance = settings().appearance();
    switch (appearance.website_color_scheme) {
    case WebView::ThemePreference::System:
        if (appearance.interface_theme != WebView::ThemePreference::System)
            return appearance.interface_theme == WebView::ThemePreference::Dark;
        return m_system_prefers_dark;
    case WebView::ThemePreference::Light:
        return false;
    case WebView::ThemePreference::Dark:
        return true;
    }
    VERIFY_NOT_REACHED();
}

// The browser's own pages follow the interface, whose System preference is the system's appearance.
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
        // NB: The browser's own pages follow the interface, which may have changed on its own.
        for (auto& [_, view] : m_tabs)
            view->update_interface_color_scheme();
        return;
    }

    auto theme_path = LexicalPath::join(WebView::s_ladybird_resource_root, "themes"sv, dark ? "Dark.ini"sv : "Default.ini"sv);
    auto theme = Gfx::load_system_theme(theme_path.string());
    if (theme.is_error()) {
        warnln("Zedbird: Unable to load the theme at {}: {}", theme_path, theme.error());
        return;
    }
    m_theme_is_dark = dark;

    // NB: The palette writes into the theme's buffer, which is what the pages get.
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
#define __ENUMERATE_COLOR_THEME(name, string) \
    case WebView::ColorTheme::name:           \
        return string##sv;
        ENUMERATE_COLOR_THEMES(__ENUMERATE_COLOR_THEME)
#undef __ENUMERATE_COLOR_THEME
    }
    VERIFY_NOT_REACHED();
}

void Engine::send_appearance_settings() const
{
    auto const& appearance = settings().appearance();
    auto color_theme = color_theme_name(appearance.color_theme);
    ZbAppearanceSettings shell_settings {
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
    for (auto const& download : const_cast<Engine*>(this)->file_downloader().downloads())
        m_download_observer->send(download);
}

void Engine::send_tab_settings() const
{
    auto const& tabs = settings().tab_settings();
    ZbTabSettings shell_settings {
        .horizontal_tab_width = static_cast<u32>(tabs.horizontal_tab_min_width_preset),
        .vertical_tabs = tabs.vertical_tabs_enabled,
        .vertical_tabs_expanded = tabs.vertical_tabs_expanded,
        .vertical_tabs_expand_on_hover = tabs.vertical_tabs_expand_on_hover,
        .vertical_tabs_on_right = tabs.vertical_tabs_position == WebView::VerticalTabsPosition::Right,
        .everything_in_sidebar = tabs.everything_in_sidebar,
        .vertical_tabs_width = tabs.vertical_tabs_expanded_width.value_or(0),
    };
    m_callbacks.tab_settings_changed(m_callbacks.context, &shell_settings);
}

void Engine::set_tab_settings(ZbTabSettings const& shell_settings)
{
    auto tabs = settings().tab_settings();
    if (shell_settings.horizontal_tab_width <= ZB_HORIZONTAL_TAB_WIDTH_LARGE)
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
    settings().set_tab_settings(move(tabs));
}

}
