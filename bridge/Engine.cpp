/*
 * Copyright (c) 2026, the Zedbird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/LexicalPath.h>
#include <LibCore/EventLoop.h>
#include <LibGfx/SystemTheme.h>
#include <LibWebCommon/WebView/Utilities.h>
#include <LibWebView/PageHost.h>
#include <LibWebView/URL.h>

#include "Clipboard.h"
#include "Engine.h"
#include "View.h"

#include <stdlib.h>

namespace Zedbird {

// The window has one page area, which shows the active tab.
static constexpr u64 PAGE_HOST_ID = 1;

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
}

Engine::~Engine()
{
    close_all_tabs();
}

void Engine::close_all_tabs()
{
    m_active_tab.clear();
    m_tabs.clear();
}

View* Engine::find_tab(ZbTabId tab_id)
{
    auto it = m_tabs.find(tab_id);
    if (it == m_tabs.end())
        return nullptr;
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
        view->set_active(false);
        return;
    }

    if (m_active_tab.has_value() && *m_active_tab != tab_id) {
        if (auto* previous_view = find_tab(*m_active_tab))
            previous_view->set_active(false);
    }
    m_active_tab = tab_id;
    view->set_active(true);
    // NB: The tab that was shown before stays in the layer until this one replaces it, so the page area never goes
    //     blank in between.
    if (auto* page_host = WebView::PageHost::find(PAGE_HOST_ID))
        page_host->show_view(view);
}

void Engine::add_to_page_host(View& view)
{
    if (!m_page_host_created) {
        m_page_host_created = true;
        // ZEDBIRD_COPY_FRAMES=1 has the shell paint copies of the frames instead, as where there are no remote layers.
        if (auto copy_frames = getenv("ZEDBIRD_COPY_FRAMES"); copy_frames && *copy_frames && *copy_frames != '0') {
            dbgln("Zedbird: Copying the frames of pages to the shell");
            m_callbacks.remote_layer_changed(m_callbacks.context, 0);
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
    m_callbacks.remote_layer_changed(m_callbacks.context, context_id);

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
        if (representation.name != "text/plain"sv)
            continue;
        if (auto const* text = representation.data.get_pointer<ByteString>()) {
            write_text_to_system_clipboard(*text);
            return;
        }
    }
}

}
