/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGfx/Bitmap.h>
#include <LibWebView/Application.h>
#include <LibWebView/Extension.h>
#include <LibWebView/ExtensionActions.h>
#include <LibWebView/ExtensionOmnibox.h>
#include <LibWebView/ExtensionRegistry.h>
#include <LibWebView/ExtensionTabs.h>
#include <LibWebView/ExtensionToolbarIcons.h>
#include <LibWebView/PageHost.h>

#include "Engine.h"
#include "Extensions.h"
#include "LbString.h"
#include "View.h"

namespace Lazybird {

ExtensionPopupInShell::ExtensionPopupInShell(Engine& engine, NonnullOwnPtr<View> view, u64 owner_view_id, LbTabId owner_tab, LbWindowId window, String extension_id, WebView::ExtensionButton button)
    : ExtensionPopup(owner_view_id, move(extension_id), button)
    , m_engine(engine)
    , m_view(move(view))
    , m_owner_tab(owner_tab)
    , m_window(window)
{
    attach_to_view();
    // attach_to_view() sets dialog hooks that close the popup's dialogs at once. The shell shows the dialogs over the
    // popup instead, so install the shell's hooks again.
    m_view->install_dialog_hooks();
    m_view->set_accepts_input(false);
    m_engine.show_extension_popup_view(*this, m_window);
}

ExtensionPopupInShell::~ExtensionPopupInShell()
{
    if (m_is_ready_to_show)
        send(LB_EXTENSION_POPUP_CLOSE);
    m_engine.extension_popup_view_will_close(*this, m_window);
}

WebView::ViewImplementation& ExtensionPopupInShell::view()
{
    return *m_view;
}

void ExtensionPopupInShell::did_resize(Gfx::IntSize size)
{
    auto device_pixel_ratio = m_view->device_pixel_ratio();
    auto device_size = (size.to_type<double>() * device_pixel_ratio).to_rounded<int>().to_type<Web::DevicePixels>();
    m_view->resize(device_size, device_pixel_ratio);
    if (m_is_ready_to_show)
        send(LB_EXTENSION_POPUP_RESIZE);
}

void ExtensionPopupInShell::did_become_ready_to_show()
{
    m_is_ready_to_show = true;
    send(LB_EXTENSION_POPUP_OPEN);
    // The shell drops what it hears of a popup before it knows the popup, as the color of its page.
    m_view->report_page_background();
    // The shell drops the frames of a popup that it does not know yet.
    m_view->send_frame();
    m_view->release_held_dialog();
}

void ExtensionPopupInShell::send(LbExtensionPopupEvent event) const
{
    auto const& callbacks = m_engine.callbacks();
    auto id = extension_id().bytes_as_string_view();
    callbacks.extension_popup(callbacks.context, event, m_view->tab_id(), m_owner_tab, { id.characters_without_null_termination(), id.length() }, size().width(), size().height());
}

ExtensionSidebarInShell::ExtensionSidebarInShell(Engine& engine, NonnullOwnPtr<View> view, LbWindowId window, String extension_id)
    : ExtensionSidebar(move(extension_id))
    , m_engine(engine)
    , m_view(move(view))
    , m_window(window)
{
    m_engine.extension_sidebar_did_open(*this);
}

ExtensionSidebarInShell::~ExtensionSidebarInShell()
{
    m_engine.extension_sidebar_will_close(*this);
}

WebView::ViewImplementation& ExtensionSidebarInShell::view()
{
    return *m_view;
}

void ExtensionSidebarInShell::set_view_visible(bool visible)
{
    m_view->set_system_visibility_state(visible ? Web::HTML::VisibilityState::Visible : Web::HTML::VisibilityState::Hidden);
    auto const& callbacks = m_engine.callbacks();
    callbacks.extension_sidebar_visibility(callbacks.context, m_view->tab_id(), visible);
    m_engine.show_visible_extension_sidebar(m_window);
    // The shell drops the frames of a sidebar that it hides.
    if (visible)
        m_view->send_frame();
}

static Vector<u8> bgra_pixels_of(Gfx::Bitmap const& bitmap)
{
    Vector<u8> pixels;
    pixels.resize(static_cast<size_t>(bitmap.width()) * bitmap.height() * 4);
    bool swap = bitmap.format() == Gfx::BitmapFormat::RGBA8888 || bitmap.format() == Gfx::BitmapFormat::RGBx8888;
    bool opaque = bitmap.format() == Gfx::BitmapFormat::RGBx8888 || bitmap.format() == Gfx::BitmapFormat::BGRx8888;
    for (int y = 0; y < bitmap.height(); ++y) {
        auto const* row = bitmap.scanline_u8(y);
        auto* out = pixels.data() + static_cast<size_t>(y) * bitmap.width() * 4;
        for (int x = 0; x < bitmap.width(); ++x) {
            out[x * 4 + 0] = row[x * 4 + (swap ? 2 : 0)];
            out[x * 4 + 1] = row[x * 4 + 1];
            out[x * 4 + 2] = row[x * 4 + (swap ? 0 : 2)];
            out[x * 4 + 3] = opaque ? 255 : row[x * 4 + 3];
        }
    }
    return pixels;
}

static u32 rgba_of(Optional<Array<u8, 4>> const& color)
{
    if (!color.has_value())
        return 0;
    return (static_cast<u32>((*color)[0]) << 24) | (static_cast<u32>((*color)[1]) << 16) | (static_cast<u32>((*color)[2]) << 8) | (*color)[3];
}

void Engine::extensions_did_change()
{
    send_extension_actions();
    send_extension_keywords();
    // Ladybird tells of an extension that loads or unloads here, after it took the extension's new tab page or let it go.
    send_new_tab_page();
}

// Ladybird tells only of the icons of the items that it put in a menu itself, which these items are not.
void Engine::prepare_tools_item_icons()
{
    if (!m_tools_item_icons) {
        auto on_icon_decoded = [this] {
            for (auto& [_, view] : m_tabs)
                view->tools_item_icons_did_change();
        };
        m_tools_item_icons = make<WebView::ExtensionToolbarIcons>(move(on_icon_decoded), WebView::ExtensionToolbarIcons::Use::Menu);
    }
    m_tools_item_icons->prepare_for_menu();
}

bool Engine::fill_tools_item_icon(WebView::ExtensionMenuItem& item, WebView::Extension const& extension, String const& path)
{
    auto icon = m_tools_item_icons->icon_for_path(extension, path, interface_color_scheme());
    if (!icon.has_value() || !icon->is_valid() || !icon->bitmap())
        return false;
    auto const& bitmap = *icon->bitmap();
    auto bgra = bgra_pixels_of(bitmap);
    for (size_t index = 0; index < bgra.size(); index += 4)
        swap(bgra[index], bgra[index + 2]);
    item.icon_size = bitmap.size();
    item.icon_is_premultiplied = bitmap.alpha_type() == Gfx::AlphaType::Premultiplied;
    item.icon_rgba = MUST(ByteBuffer::copy(bgra.span()));
    return true;
}

void Engine::send_extension_keywords()
{
    Vector<LbExtensionKeyword> keywords;
    for (auto const& extension : extension_registry().extensions()) {
        if (!extension->is_loaded() || extension->omnibox_keyword().is_empty())
            continue;
        keywords.append({
            .extension_load = extension->load_serial(),
            .keyword = lb_string(extension->omnibox_keyword()),
            .description = lb_string(extension->omnibox_description()),
            .runs_in_private_windows = extension->may_run_in(WebView::IsPrivate::Yes),
        });
    }
    m_callbacks.extension_keywords_changed(m_callbacks.context, keywords.data(), keywords.size());
}

void Engine::answer_extensions_about_location_bar()
{
    WebView::ExtensionOmnibox::set_ui({
        .set_default_suggestion = [this](u64, String const&) { send_extension_keywords(); },
        .show_suggestions = [this](u64 view_id, u64 extension_load, u64 query_id, Vector<WebView::ExtensionOmnibox::Suggestion> suggestions) {
            auto tab = tab_of_view(view_id);
            if (!tab.has_value())
                return;
            Vector<LbExtensionSuggestion> shell_suggestions;
            for (auto const& suggestion : suggestions) {
                shell_suggestions.append({
                    .id = suggestion.id,
                    .content = lb_string(suggestion.content),
                    .description = lb_string(suggestion.description),
                    .is_deletable = suggestion.deletable,
                });
            }
            m_callbacks.extension_suggestions(m_callbacks.context, *tab, extension_load, query_id, shell_suggestions.data(), shell_suggestions.size()); },
    });
}

void Engine::send_extension_actions()
{
    if (m_windows.is_empty()) {
        send_extension_actions_of(0);
        return;
    }
    for (auto window : m_windows.keys())
        send_extension_actions_of(window);
}

void Engine::send_extension_actions_of(LbWindowId window_id)
{
    if (!m_toolbar_icons)
        m_toolbar_icons = make<WebView::ExtensionToolbarIcons>([this] { send_extension_actions(); });

    // Without an active tab, the buttons show the state that the extensions set for every tab.
    Optional<u64> tab_view_id;
    View const* active_view = nullptr;
    if (auto window = m_windows.get(window_id); window.has_value() && window->active_tab.has_value()) {
        if (auto* view = find_tab(*window->active_tab)) {
            tab_view_id = view->view_id();
            active_view = view;
        }
    }

    struct Button {
        ByteString id;
        bool has_button { true };
        WebView::ExtensionButton kind { WebView::ExtensionButton::Action };
        ByteString name;
        ByteString title;
        ByteString badge_text;
        u32 badge_background_color { 0 };
        u32 badge_text_color { 0 };
        bool enabled { true };
        bool pinned { false };
        bool has_options_page { false };
        u32 icon_width { 0 };
        u32 icon_height { 0 };
        Vector<u8> icon;
    };
    Vector<Button> buttons;
    Vector<u64> load_serials;
    bool has_extensions = false;
    auto is_private = window_is_private(window_id);
    for (auto const& extension : extension_registry().extensions()) {
        if (!extension->is_loaded() || !extension->may_run_in(is_private))
            continue;
        has_extensions = true;
        load_serials.append(extension->load_serial());
        for (auto kind : { WebView::ExtensionButton::Action, WebView::ExtensionButton::PageAction }) {
            if (kind == WebView::ExtensionButton::Action ? !extension->has_browser_action() : !extension->has_page_action())
                continue;
            auto state = extension->action_state(tab_view_id, kind);
            if (!state.has_value())
                continue;

            Button button {
                .id = extension->id().to_byte_string(),
                .has_button = true,
                .kind = kind,
                .name = extension->name().to_byte_string(),
                .title = state->title.to_byte_string(),
                .badge_text = state->badge_text.to_byte_string(),
                .badge_background_color = rgba_of(state->badge_background_color),
                .badge_text_color = rgba_of(state->badge_text_color),
                .enabled = state->enabled,
                .pinned = extension_registry().is_pinned_to_toolbar(extension->id()),
                .has_options_page = extension->options_url().has_value(),
                .icon_width = 0,
                .icon_height = 0,
                .icon = {},
            };
            // An icon that the extension set is RGBA, so swap red and blue for the shell. ExtensionToolbarIcons decodes the
            // icon of the manifest once, in a separate process.
            if (state->icon_serial != 0 && state->icon_rgba.size() == static_cast<size_t>(state->icon_width) * state->icon_height * 4) {
                button.icon_width = state->icon_width;
                button.icon_height = state->icon_height;
                button.icon.resize(state->icon_rgba.size());
                for (size_t index = 0; index < state->icon_rgba.size(); index += 4) {
                    button.icon[index + 0] = state->icon_rgba[index + 2];
                    button.icon[index + 1] = state->icon_rgba[index + 1];
                    button.icon[index + 2] = state->icon_rgba[index + 0];
                    button.icon[index + 3] = state->icon_rgba[index + 3];
                }
            } else if (auto icon = m_toolbar_icons->icon_of(*extension, interface_color_scheme(), kind); icon.has_value() && icon->is_valid() && icon->bitmap()) {
                auto const& bitmap = *icon->bitmap();
                button.icon_width = bitmap.width();
                button.icon_height = bitmap.height();
                button.icon = bgra_pixels_of(bitmap);
            }
            buttons.append(move(button));
        }
    }
    // These come last, so that the rows of the panel stay in place when one joins them.
    for (auto const& extension : extension_registry().extensions()) {
        if (!active_view || !extension->is_loaded() || !extension->may_run_in(is_private) || extension->has_browser_action() || extension->has_page_action() || !active_view->has_tools_items(*extension))
            continue;
        Button row;
        row.id = extension->id().to_byte_string();
        row.has_button = false;
        row.name = extension->name().to_byte_string();
        row.has_options_page = extension->options_url().has_value();
        if (auto icon = m_toolbar_icons->icon_of(*extension, interface_color_scheme()); icon.has_value() && icon->is_valid() && icon->bitmap()) {
            row.icon_width = icon->bitmap()->width();
            row.icon_height = icon->bitmap()->height();
            row.icon = bgra_pixels_of(*icon->bitmap());
        }
        buttons.append(move(row));
    }
    m_toolbar_icons->keep_only(load_serials);

    auto lb = [](ByteString const& string) { return LbString { string.characters(), string.length() }; };
    Vector<LbExtensionAction> actions;
    for (auto const& button : buttons) {
        actions.append({
            .id = lb(button.id),
            .has_button = button.has_button,
            .button = to_underlying(button.kind),
            .name = lb(button.name),
            .title = lb(button.title),
            .badge_text = lb(button.badge_text),
            .badge_background_color = button.badge_background_color,
            .badge_text_color = button.badge_text_color,
            .enabled = button.enabled,
            .pinned = button.pinned,
            .has_options_page = button.has_options_page,
            .icon_width = button.icon_width,
            .icon_height = button.icon_height,
            .icon_stride = static_cast<size_t>(button.icon_width) * 4,
            .icon_bgra = button.icon.is_empty() ? nullptr : button.icon.data(),
        });
    }
    m_callbacks.extension_actions_changed(m_callbacks.context, window_id, actions.data(), actions.size(), has_extensions);

    struct Sidebar {
        ByteString id;
        ByteString name;
    };
    Vector<Sidebar> sidebars;
    for (auto const& extension : extension_registry().extensions()) {
        if (!extension->is_loaded() || !extension->may_run_in(is_private) || !extension->has_sidebar())
            continue;
        if (tab_view_id.has_value() && !extension->sidebar_state(tab_view_id).has_value())
            continue;
        sidebars.append({ extension->id().to_byte_string(), extension->name().to_byte_string() });
    }
    Vector<LbExtensionSidebarChoice> choices;
    for (auto const& sidebar : sidebars)
        choices.append({ .id = lb(sidebar.id), .name = lb(sidebar.name) });
    m_callbacks.extension_sidebars_changed(m_callbacks.context, window_id, choices.data(), choices.size());
}

void Engine::click_extension_action(LbTabId tab_id, StringView extension_id, WebView::ExtensionButton button, bool is_middle_click, u32 modifiers)
{
    auto* view = find_tab(tab_id);
    if (!view)
        return;
    // The shell does not know of a popup that is not ready to show yet. Another click on its button cancels it, as it
    // would close the popup once shown.
    if (auto* popup = m_popup; !is_middle_click && popup && !popup->is_ready_to_show() && popup->owner_view_id() == view->view_id() && popup->extension_id() == extension_id && popup->button() == button) {
        close_extension_popup(view->view_id());
        return;
    }
    if (auto result = WebView::ExtensionActions::click(*view, extension_id, is_middle_click ? 1 : 0, modifiers, button); result.is_error()) {
        auto message = result.error().to_byte_string();
        m_callbacks.error(m_callbacks.context, message.characters(), message.length());
    }
}

void Engine::open_extension_options(LbTabId tab_id, StringView extension_id)
{
    auto* view = find_tab(tab_id);
    if (!view)
        return;
    if (auto result = WebView::ExtensionActions::open_options_page(*view, extension_id); result.is_error()) {
        auto message = result.error().to_byte_string();
        m_callbacks.error(m_callbacks.context, message.characters(), message.length());
    }
}

void Engine::set_extension_pinned(StringView extension_id, bool pinned)
{
    if (auto result = extension_registry().set_pinned_to_toolbar(extension_id, pinned); result.is_error())
        warnln("Lazybird: Unable to move the toolbar button of the extension {}: {}", extension_id, result.error());
    send_extension_actions();
}

OwnPtr<WebView::ExtensionPopup> Engine::create_extension_popup(WebView::ViewImplementation& owner_view, String extension_id, WebView::ExtensionButton button)
{
    Optional<LbTabId> owner_tab;
    for (auto& [tab_id, view] : m_tabs) {
        if (view.ptr() == &owner_view)
            owner_tab = tab_id;
    }
    if (!owner_tab.has_value())
        return WebView::Application::create_extension_popup(owner_view, move(extension_id), button);

    auto view = View::create_extension_popup(*this, lb_allocate_tab_id(), owner_view);
    if (view.is_error()) {
        warnln("Lazybird: Unable to open the popup of the extension {}: {}", extension_id, view.error());
        return {};
    }
    auto window = window_of(*owner_tab).value_or(m_focused_window);
    return make<ExtensionPopupInShell>(*this, view.release_value(), owner_view.view_id(), *owner_tab, window, move(extension_id), button);
}

void Engine::show_extension_popup_view(ExtensionPopupInShell& popup, LbWindowId window_id)
{
    m_popup = &popup;
    auto& view = popup.popup_view();
    if (auto window = m_windows.get(window_id); window.has_value())
        apply_window_display(view, *window);
    auto host_id = page_host_id(window_id, LB_PANE_EXTENSION_POPUP);
    if (!WebView::PageHost::find(host_id)) {
        create_page_host(host_id,
            [this, window_id](auto host_handle) { m_callbacks.remote_layer_changed(m_callbacks.context, window_id, LB_PANE_EXTENSION_POPUP, context_id_of(host_handle)); });
    }
    if (auto* page_host = WebView::PageHost::find(host_id)) {
        page_host->add_view(view);
        page_host->show_view(&view);
    }
}

void Engine::extension_popup_view_will_close(ExtensionPopupInShell& popup, LbWindowId window_id)
{
    if (auto* page_host = WebView::PageHost::find(page_host_id(window_id, LB_PANE_EXTENSION_POPUP))) {
        page_host->show_view(nullptr);
        page_host->remove_view(popup.popup_view());
    }
    if (m_popup == &popup)
        m_popup = nullptr;
}

void Engine::extension_popup_shown(LbTabId popup_tab)
{
    if (m_popup && m_popup->popup_view().tab_id() == popup_tab)
        m_popup->popup_view().set_accepts_input(true);
}

void Engine::close_extension_popup_of(LbTabId owner_tab)
{
    if (auto* view = find_tab(owner_tab))
        close_extension_popup(view->view_id());
}

void Engine::toggle_extension_sidebar(LbTabId tab_id, StringView extension_id)
{
    auto* view = find_tab(tab_id);
    if (!view)
        return;
    if (auto result = WebView::ExtensionActions::toggle_sidebar(*view, extension_id); result.is_error()) {
        auto message = result.error().to_byte_string();
        m_callbacks.error(m_callbacks.context, message.characters(), message.length());
    }
}

OwnPtr<WebView::ExtensionSidebar> Engine::create_extension_sidebar(WebView::ViewImplementation& tab, u64 window_id, String extension_id)
{
    auto window = WebView::ExtensionTabs::window_key_of(window_id);
    if (!window.has_value() || !m_windows.contains(*window))
        return {};
    auto view = View::create_extension_sidebar(*this, lb_allocate_tab_id(), tab, window_id);
    if (view.is_error()) {
        warnln("Lazybird: Unable to open the sidebar of the extension {}: {}", extension_id, view.error());
        return {};
    }
    return make<ExtensionSidebarInShell>(*this, view.release_value(), *window, move(extension_id));
}

void Engine::extension_sidebar_did_open(ExtensionSidebarInShell& sidebar)
{
    auto& view = sidebar.sidebar_view();
    auto window_id = sidebar.window();
    m_sidebars.set(view.tab_id(), &sidebar);
    if (auto window = m_windows.get(window_id); window.has_value())
        apply_window_display(view, *window);

    auto id = sidebar.extension_id().to_byte_string();
    ByteString name = id;
    if (auto extension = extension_registry().find_by_id(sidebar.extension_id()))
        name = extension->name().to_byte_string();
    m_callbacks.extension_sidebar_opened(m_callbacks.context, window_id, view.tab_id(), lb_string(id), lb_string(name));
    view.report_page_background();

    // A view in a page host presents into its remote layer. Where the shell paints copies of the frames, the view must
    // present from CPU memory, as the tabs do outside a page host.
    if (shows_remote_layer()) {
        auto host_id = page_host_id(window_id, LB_PANE_EXTENSION_SIDEBAR);
        if (!WebView::PageHost::find(host_id)) {
            create_page_host(host_id,
                [this, window_id](auto host_handle) { m_callbacks.remote_layer_changed(m_callbacks.context, window_id, LB_PANE_EXTENSION_SIDEBAR, context_id_of(host_handle)); });
        }
        if (auto* page_host = WebView::PageHost::find(host_id))
            page_host->add_view(view);
    }
    show_visible_extension_sidebar(window_id);
}

void Engine::extension_sidebar_will_close(ExtensionSidebarInShell& sidebar)
{
    auto& view = sidebar.sidebar_view();
    auto window_id = sidebar.window();
    m_sidebars.remove(view.tab_id());
    if (auto* page_host = WebView::PageHost::find(page_host_id(window_id, LB_PANE_EXTENSION_SIDEBAR))) {
        page_host->show_view(nullptr);
        page_host->remove_view(view);
    }
    show_visible_extension_sidebar(window_id);
    m_callbacks.extension_sidebar_closed(m_callbacks.context, view.tab_id());
}

void Engine::show_visible_extension_sidebar(LbWindowId window_id)
{
    auto* page_host = WebView::PageHost::find(page_host_id(window_id, LB_PANE_EXTENSION_SIDEBAR));
    if (!page_host)
        return;
    View* shown = nullptr;
    for (auto& [_, sidebar] : m_sidebars) {
        if (sidebar->window() == window_id && sidebar->visible())
            shown = &sidebar->sidebar_view();
    }
    page_host->show_view(shown);
}

void Engine::extension_sidebar_placed(LbTabId sidebar_tab)
{
    if (auto sidebar = m_sidebars.get(sidebar_tab); sidebar.has_value())
        extension_sidebar_opened((*sidebar)->view().view_id());
}

void Engine::close_extension_sidebar_by_user(LbTabId sidebar_tab)
{
    if (auto sidebar = m_sidebars.get(sidebar_tab); sidebar.has_value())
        close_extension_sidebar_view((*sidebar)->view().view_id());
}

bool Engine::remove_tab_for_extension(View& view)
{
    // The pages of the tab agreed to close before Ladybird asked. This checks that they are still the pages of the tab.
    if (view.has_pending_close() || !WebView::ExtensionTabs::confirm_tab_close(view))
        return false;
    view.on_close();
    return true;
}

void Engine::window_requested(WebView::WindowRequest const& request, WebView::ExtensionTabs::WindowRequestCallback on_done)
{
    if (request.kind == WebView::WindowRequest::Kind::RemoveTab) {
        auto tab = tab_of_view(request.view_id.value_or(0));
        auto* view = tab.has_value() ? find_tab(*tab) : nullptr;
        on_done(view && remove_tab_for_extension(*view) ? Optional<String> {} : "The tab was not closed"_string, {});
        return;
    }

    // Extensions name only the tabs that the engine showed them, which are the tabs with a page.
    auto tab_gone = [&] { on_done("The tab is gone"_string, {}); };
    Vector<LbTabMove> moves;
    moves.ensure_capacity(request.moves.size());
    for (auto const& tab_move : request.moves) {
        auto tab = tab_of_view(tab_move.view_id);
        if (!tab.has_value()) {
            tab_gone();
            return;
        }
        moves.unchecked_append({ .tab = *tab, .window = tab_move.window_key, .index = tab_move.index });
    }
    LbTabId tab = 0;
    if (request.view_id.has_value()) {
        auto found = tab_of_view(*request.view_id);
        if (!found.has_value()) {
            tab_gone();
            return;
        }
        tab = *found;
    }
    auto request_id = m_next_window_request_id++;
    m_window_request_callbacks.set(request_id, move(on_done));
    if (request.kind == WebView::WindowRequest::Kind::RemoveWindow)
        m_window_removals.set(request_id, request.window_key);
    Vector<ByteString> urls;
    Vector<LbString> lb_urls;
    for (auto const& url : request.urls)
        urls.append(url.serialize().to_byte_string());
    for (auto const& url : urls)
        lb_urls.append({ url.characters(), url.length() });

    auto title_preface = request.title_preface.value_or({}).to_byte_string();
    LbWindowRequest lb_request {
        .id = request_id,
        .kind = to_underlying(request.kind),
        .moves = moves.data(),
        .move_count = moves.size(),
        .tab = tab,
        .window = request.window_key,
        .pinned = request.pinned,
        .urls = lb_urls.data(),
        .url_count = lb_urls.size(),
        .has_focused = request.focused.has_value(),
        .focused = request.focused.value_or(false),
        .has_state = request.state.has_value(),
        .state = to_underlying(request.state.value_or(WebView::WindowState::Normal)),
        .has_left = request.left.has_value(),
        .left = request.left.value_or(0),
        .has_top = request.top.has_value(),
        .top = request.top.value_or(0),
        .has_width = request.width.has_value(),
        .width = request.width.value_or(0),
        .has_height = request.height.has_value(),
        .height = request.height.value_or(0),
        .draw_attention = request.draw_attention,
        .is_private = request.is_private,
        .has_title_preface = request.title_preface.has_value(),
        .title_preface = { title_preface.characters(), title_preface.length() },
        .allow_scripts_to_close = request.allow_scripts_to_close,
    };
    m_callbacks.window_request(m_callbacks.context, &lb_request);
}

void Engine::window_request_done(u64 request_id, Optional<ByteString> error, Optional<LbWindowId> new_window)
{
    if (auto window = m_window_removals.take(request_id); window.has_value() && !error.has_value() && window_has_tabs(*window)) {
        m_closing_windows.set(request_id, *window);
        return;
    }
    Optional<String> error_string;
    if (error.has_value())
        error_string = String::from_utf8_with_replacement_character(*error);
    answer_window_request(request_id, move(error_string), new_window);
}

void Engine::answer_window_request(u64 request_id, Optional<String> error, Optional<LbWindowId> new_window)
{
    if (auto on_done = m_window_request_callbacks.take(request_id); on_done.has_value())
        (*on_done)(move(error), new_window);
}

bool Engine::window_has_tabs(LbWindowId window) const
{
    for (auto const& [_, tab_window] : m_tab_windows) {
        if (tab_window == window)
            return true;
    }
    for (auto const& [_, tab_window] : m_closing_tab_windows) {
        if (tab_window == window)
            return true;
    }
    return false;
}

void Engine::answer_window_removals()
{
    Vector<u64> answered;
    for (auto const& [request_id, window] : m_closing_windows) {
        if (!window_has_tabs(window))
            answered.append(request_id);
    }
    for (auto request_id : answered) {
        m_closing_windows.remove(request_id);
        answer_window_request(request_id, {}, {});
    }
}

}
