/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/JsonValue.h>
#include <AK/TemporaryChange.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/ImageFormats/PNGWriter.h>
#include <LibURL/Parser.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebView/Application.h>
#include <LibWebView/Extension.h>
#include <LibWebView/ExtensionMenus.h>
#include <LibWebView/ExtensionRegistry.h>
#include <LibWebView/SearchEngine.h>
#include <LibWebView/URL.h>

#include "Engine.h"
#include "LbString.h"
#include "View.h"

namespace Lazybird {

using Web::UIEvents::KeyModifier;

template<typename Callback>
void View::open_in_background_tab(Callback&& callback)
{
    TemporaryChange change { m_activates_new_tab, false };
    callback();
}

// Ladybird opens a navigation in a new window through create_view_for_new_tab_or_window(), as it opens one in a new
// tab, so the view remembers which of the two it asked for.
template<typename Callback>
void View::open_in_new_window(Callback&& callback)
{
    TemporaryChange change { m_opens_new_window, true };
    callback();
}

static Optional<ByteBuffer> icon_png_of(WebView::ExtensionMenuItem const& item)
{
    if (item.icon_rgba.is_empty())
        return {};
    auto alpha_type = item.icon_is_premultiplied ? Gfx::AlphaType::Premultiplied : Gfx::AlphaType::Unpremultiplied;
    auto pixels = const_cast<u8*>(item.icon_rgba.data());
    auto bitmap = Gfx::Bitmap::create_wrapper(Gfx::BitmapFormat::RGBA8888, alpha_type, item.icon_size, item.icon_size.width() * sizeof(u32), pixels);
    if (bitmap.is_error())
        return {};
    auto png = Gfx::PNGWriter::encode(bitmap.value());
    if (png.is_error())
        return {};
    return png.release_value();
}

// The items of menus as the shell reads them. Their strings point into the menus, which must outlive them.
struct ShellMenuItems {
    void append(WebView::ExtensionMenu const&);

    Vector<LbExtensionMenuItem> items;
    Vector<NonnullOwnPtr<ByteBuffer>> icon_pngs;
};

void ShellMenuItems::append(WebView::ExtensionMenu const& extension_menu)
{
    for (auto const& item : extension_menu.items) {
        auto type = LB_EXTENSION_MENU_ITEM_NORMAL;
        if (item.type == "checkbox"sv)
            type = LB_EXTENSION_MENU_ITEM_CHECKBOX;
        else if (item.type == "radio"sv)
            type = LB_EXTENSION_MENU_ITEM_RADIO;
        else if (item.type == "separator"sv)
            type = LB_EXTENSION_MENU_ITEM_SEPARATOR;
        ByteBuffer const* icon_png = nullptr;
        if (auto png = icon_png_of(item); png.has_value()) {
            icon_pngs.append(make<ByteBuffer>(png.release_value()));
            icon_png = icon_pngs.last().ptr();
        }
        items.append({
            .extension_id = lb_string(extension_menu.extension_id),
            .extension_name = lb_string(extension_menu.extension_name),
            .id = item.id,
            .has_parent = item.parent_id.has_value(),
            .parent_id = item.parent_id.value_or(0),
            .type = static_cast<uint32_t>(type),
            .title = lb_string(item.title),
            .enabled = item.enabled,
            .checked = item.checked,
            .icon_png = icon_png ? icon_png->data() : nullptr,
            .icon_png_length = icon_png ? icon_png->size() : 0,
        });
    }
}

void View::did_request_context_menu(WebView::ContextMenuRequest new_request)
{
    // A short string keeps its characters inside itself. So the request moves before the shell's strings point into it.
    m_context_menu = move(new_request);
    auto const& request = *m_context_menu;

    // These variables keep the strings that the shell reads alive during the call.
    Optional<ByteString> selected_text;
    Optional<ByteString> selected_url;
    Optional<ByteString> search_label;
    Optional<ByteString> misspelled_word;
    Vector<ByteString> spelling_guesses;
    Vector<LbString> spelling_guess_strings;
    Optional<ByteString> link_url;
    Optional<ByteString> source_url;
    Optional<ByteString> overriding_extension;
    StringView link_noun = "Link"sv;

    m_context_menu_search_url.clear();
    if (request.selected_text.has_value()) {
        selected_text = request.selected_text->to_byte_string();
        if (auto url = WebView::url_from_text(*request.selected_text); url.has_value())
            selected_url = url->serialize().to_byte_string();
        if (auto const& search_engine = WebView::Application::settings().search_engine_settings().engine; search_engine.has_value()) {
            m_context_menu_search_url = URL::Parser::basic_parse(search_engine->format_search_query_for_navigation(*request.selected_text));
            if (m_context_menu_search_url.has_value())
                search_label = search_engine->format_search_query_for_display(*request.selected_text).to_byte_string();
        }
    }
    if (request.misspelled_word.has_value()) {
        misspelled_word = request.misspelled_word->to_byte_string();
        for (auto const& guess : request.spelling_guesses)
            spelling_guesses.append(guess.to_byte_string());
        for (auto const& guess : spelling_guesses)
            spelling_guess_strings.append(lb_string(guess.view()));
    }
    if (request.link_url.has_value()) {
        link_url = request.link_url->serialize().to_byte_string();
        switch (WebView::url_type(*request.link_url)) {
        case WebView::URLType::Email:
            link_noun = "Email Address"sv;
            break;
        case WebView::URLType::Telephone:
            link_noun = "Phone Number"sv;
            break;
        case WebView::URLType::Other:
            break;
        }
    }
    if (request.kind == WebView::ContextMenuKind::Image && request.resource_url.has_value())
        source_url = request.resource_url->serialize().to_byte_string();
    if (request.kind == WebView::ContextMenuKind::Media && request.media.has_value() && request.media->media_url.has_value())
        source_url = request.media->media_url->serialize().to_byte_string();

    auto kind = [&] {
        switch (request.kind) {
        case WebView::ContextMenuKind::Page:
            return LB_CONTEXT_MENU_PAGE;
        case WebView::ContextMenuKind::Link:
            return link_url.has_value() ? LB_CONTEXT_MENU_LINK : LB_CONTEXT_MENU_PAGE;
        case WebView::ContextMenuKind::Image:
            return source_url.has_value() ? LB_CONTEXT_MENU_IMAGE : LB_CONTEXT_MENU_PAGE;
        case WebView::ContextMenuKind::Media:
            return request.media.has_value() ? LB_CONTEXT_MENU_MEDIA : LB_CONTEXT_MENU_PAGE;
        }
        VERIFY_NOT_REACHED();
    }();

    Web::MediaContextMenu media;
    if (request.media.has_value())
        media = *request.media;

    if (request.overriding_extension.has_value())
        overriding_extension = request.overriding_extension->to_byte_string();

    ShellMenuItems extension_items;
    for (auto const& extension_menu : request.extension_menus)
        extension_items.append(extension_menu);

    LbContextMenu menu {
        .kind = static_cast<uint32_t>(kind),
        .x = static_cast<float>(request.widget_position.x()),
        .y = static_cast<float>(request.widget_position.y()),
        .is_editable = request.is_editable,
        .has_selection = request.has_selection,
        .selected_text = lb_string(selected_text),
        .selected_url = lb_string(selected_url),
        .search_label = lb_string(search_label),
        .misspelled_word = lb_string(misspelled_word),
        .spelling_guesses = spelling_guess_strings.data(),
        .spelling_guess_count = spelling_guess_strings.size(),
        .link_url = lb_string(link_url),
        .link_noun = lb_string(link_noun),
        .source_url = lb_string(source_url),
        .image_can_be_copied = request.image_can_be_copied,
        .media_is_video = media.is_video,
        .media_is_playing = media.is_playing,
        .media_is_muted = media.is_muted,
        .media_has_controls = media.has_user_agent_controls,
        .media_is_looping = media.is_looping,
        .media_is_fullscreen = media.is_fullscreen,
        .media_can_enter_picture_in_picture = media.can_enter_picture_in_picture,
        .media_is_picture_in_picture = media.is_picture_in_picture,
        .can_inspect_element = request.can_inspect_element,
        .makes_link_to_highlight = request.makes_link_to_highlight,
        .media_playback_rate = media.playback_rate.value_or(0),
        .extension_menu_id = request.id,
        .extension_items = extension_items.items.data(),
        .extension_item_count = extension_items.items.size(),
        .overriding_extension = lb_string(overriding_extension),
        .hides_browser_items = request.hide_default_items,
        .look_up_text = request.dictionary_lookup.has_value() ? lb_string(request.dictionary_lookup->text) : LbString {},
    };

    m_copies_link_to_highlight_when_made = false;
    auto const& callbacks = m_engine.callbacks();
    callbacks.context_menu(callbacks.context, m_tab_id, &menu);
}

void View::do_context_menu_action(LbContextMenuAction action, u32 argument)
{
    if (!m_context_menu.has_value())
        return;
    auto const& request = *m_context_menu;

    Optional<URL::URL> source_url;
    if (request.kind == WebView::ContextMenuKind::Media && request.media.has_value())
        source_url = request.media->media_url;
    else
        source_url = request.resource_url;

    auto copy_url = [&](URL::URL const& url) {
        auto text = WebView::url_text_to_copy(url);
        if (!text.is_empty())
            WebView::Application::the().set_clipboard_text(MUST(String::from_byte_string(text)), WebView::Application::ClipboardType::Text);
    };
    // The engine keeps the menu's navigations from the page, and gives them up after one action.
    auto navigation_action = [&](WebView::ContextMenuNavigationTarget target, WebView::ContextMenuNavigationAction navigation_action) {
        do_context_menu_navigation_action(request.id, target, navigation_action);
    };
    auto media_action = [&](Web::MediaContextMenuAction media_action) {
        if (request.media.has_value())
            do_context_menu_media_action(media_action);
    };

    switch (action) {
    case LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_TAB:
        open_in_background_tab([&] { navigation_action(WebView::ContextMenuNavigationTarget::Link, WebView::ContextMenuNavigationAction::OpenInNewTab); });
        break;
    case LB_CONTEXT_MENU_OPEN_LINK_IN_NEW_WINDOW:
        open_in_new_window([&] { navigation_action(WebView::ContextMenuNavigationTarget::Link, WebView::ContextMenuNavigationAction::OpenInNewWindow); });
        break;
    case LB_CONTEXT_MENU_OPEN_LINK_IN_PRIVATE_WINDOW:
        open_in_new_window([&] { navigation_action(WebView::ContextMenuNavigationTarget::Link, WebView::ContextMenuNavigationAction::OpenInPrivateWindow); });
        break;
    case LB_CONTEXT_MENU_COPY_LINK:
        if (request.link_url.has_value())
            copy_url(*request.link_url);
        break;
    case LB_CONTEXT_MENU_DOWNLOAD_LINK:
        navigation_action(WebView::ContextMenuNavigationTarget::Link, WebView::ContextMenuNavigationAction::Download);
        break;
    case LB_CONTEXT_MENU_SAVE_LINK_AS:
        navigation_action(WebView::ContextMenuNavigationTarget::Link, WebView::ContextMenuNavigationAction::SaveAs);
        break;
    case LB_CONTEXT_MENU_OPEN_SOURCE_IN_NEW_TAB:
        open_in_background_tab([&] { navigation_action(WebView::ContextMenuNavigationTarget::Resource, WebView::ContextMenuNavigationAction::OpenInNewTab); });
        break;
    case LB_CONTEXT_MENU_OPEN_SOURCE:
        navigation_action(WebView::ContextMenuNavigationTarget::Resource, WebView::ContextMenuNavigationAction::Open);
        break;
    case LB_CONTEXT_MENU_COPY_SOURCE_URL:
        if (source_url.has_value())
            copy_url(*source_url);
        break;
    case LB_CONTEXT_MENU_SAVE_SOURCE_AS:
        navigation_action(WebView::ContextMenuNavigationTarget::Resource, WebView::ContextMenuNavigationAction::SaveAs);
        break;
    case LB_CONTEXT_MENU_COPY_IMAGE:
        if (request.image_can_be_copied)
            copy_context_menu_image();
        break;
    case LB_CONTEXT_MENU_OPEN_SELECTED_URL_IN_NEW_TAB:
        if (request.selected_text.has_value()) {
            if (auto url = WebView::url_from_text(*request.selected_text); url.has_value())
                open_in_background_tab([&] { open_url_in_new_tab(*url, Web::HTML::ActivateTab::No); });
        }
        break;
    case LB_CONTEXT_MENU_SEARCH_SELECTION:
        if (m_context_menu_search_url.has_value())
            open_url_in_new_tab(*m_context_menu_search_url, Web::HTML::ActivateTab::Yes);
        break;
    case LB_CONTEXT_MENU_REPLACE_MISSPELLING:
        if (argument < request.spelling_guesses.size())
            replace_context_menu_misspelling(request.spelling_guesses[argument]);
        break;
    case LB_CONTEXT_MENU_IGNORE_SPELLING:
        if (request.misspelled_word.has_value())
            ignore_misspelling(*request.misspelled_word);
        break;
    case LB_CONTEXT_MENU_LEARN_SPELLING:
        if (request.misspelled_word.has_value())
            learn_misspelling(*request.misspelled_word);
        break;
    case LB_CONTEXT_MENU_MEDIA_TOGGLE_PLAY:
        media_action(Web::MediaContextMenuAction::TogglePlay);
        break;
    case LB_CONTEXT_MENU_MEDIA_TOGGLE_MUTE:
        media_action(Web::MediaContextMenuAction::ToggleMute);
        break;
    case LB_CONTEXT_MENU_MEDIA_TOGGLE_CONTROLS:
        media_action(Web::MediaContextMenuAction::ToggleControls);
        break;
    case LB_CONTEXT_MENU_MEDIA_TOGGLE_LOOP:
        media_action(Web::MediaContextMenuAction::ToggleLoop);
        break;
    case LB_CONTEXT_MENU_MEDIA_TOGGLE_PICTURE_IN_PICTURE:
        media_action(Web::MediaContextMenuAction::TogglePictureInPicture);
        break;
    case LB_CONTEXT_MENU_MEDIA_TOGGLE_FULLSCREEN:
        media_action(Web::MediaContextMenuAction::ToggleFullscreen);
        break;
    case LB_CONTEXT_MENU_INSPECT_ELEMENT:
        if (request.can_inspect_element)
            inspect_context_menu_element();
        break;
    case LB_CONTEXT_MENU_COPY_LINK_TO_HIGHLIGHT:
        if (!request.makes_link_to_highlight)
            break;
        if (m_link_to_highlight.has_value())
            copy_url(*m_link_to_highlight);
        else
            m_copies_link_to_highlight_when_made = true;
        break;
    case LB_CONTEXT_MENU_LOOK_UP:
        if (request.dictionary_lookup.has_value())
            send_dictionary_lookup(*request.dictionary_lookup, request.dictionary_lookup_position);
        break;
    case LB_CONTEXT_MENU_MEDIA_SET_PLAYBACK_RATE:
        if (request.media.has_value() && request.media->playback_rate.has_value() && argument > 0)
            set_context_menu_media_playback_rate(argument / 100.0);
        break;
    }
}

void View::did_make_link_to_highlight(Optional<URL::URL> url)
{
    m_link_to_highlight = move(url);
    if (m_link_to_highlight.has_value() && exchange(m_copies_link_to_highlight_when_made, false)) {
        auto text = WebView::url_text_to_copy(*m_link_to_highlight);
        WebView::Application::the().set_clipboard_text(MUST(String::from_byte_string(text)), WebView::Application::ClipboardType::Text);
    }
}

// Ladybird keeps the items of only the last menu that it made for a view, so the menu of a button cannot also have the
// items that its extension adds to the Tools menu. The bridge adds those itself, with IDs that Ladybird does not use, and
// asks Ladybird for the Tools menu only once the user clicks one of them.
static constexpr u64 tools_item_flag = 1ull << 63;
static constexpr u64 tools_divider_id = NumericLimits<u64>::max();

struct ItemOfExtension {
    String id_json;
    Optional<String> parent_id_json;
    Optional<String> icon_path;
    WebView::ExtensionMenuItem item;
};

// Ladybird's ExtensionMenus.cpp makes the same context for these menus, and the same items of it in the same order.
static Vector<ItemOfExtension> items_of_extension(View const& view, WebView::Extension const& extension, StringView location)
{
    JsonObject context;
    context.set("location"sv, location);
    context.set("pageUrl"sv, view.url().serialize());
    context.set("documentUrls"sv, JsonArray {});
    context.set("tabId"sv, view.view_id());

    Vector<ItemOfExtension> items;
    auto json = JsonValue::from_string(extension.menu_items(context.serialized()).items_json);
    if (json.is_error() || !json.value().is_array())
        return items;
    for (auto const& value : json.value().as_array().values()) {
        if (!value.is_object())
            continue;
        auto const& object = value.as_object();
        Optional<String> parent_id_json;
        if (auto parent = object.get("parentId"sv); parent.has_value() && !parent->is_null()) {
            parent_id_json = parent->serialized();
            if (!items.contains([&](auto const& other) { return other.id_json == *parent_id_json; }))
                continue;
        }
        WebView::ExtensionMenuItem item;
        item.type = object.get_string("type"sv).value_or("normal"_string);
        item.title = object.get_string("title"sv).value_or({});
        item.enabled = object.get_bool("enabled"sv).value_or(true);
        item.checked = object.get_bool("checked"sv).value_or(false);
        items.append({
            .id_json = object.get("id"sv).value_or(JsonValue {}).serialized(),
            .parent_id_json = move(parent_id_json),
            .icon_path = object.get_string("iconPath"sv).copy(),
            .item = move(item),
        });
    }
    return items;
}

bool View::has_tools_items(WebView::Extension const& extension) const
{
    return !items_of_extension(*this, extension, "tools"sv).is_empty();
}

void View::append_tools_items(WebView::ExtensionMenu& menu)
{
    auto extension = WebView::Application::extension_registry().find_by_id(m_button_menu->extension_id);
    if (!extension || !extension->is_loaded() || !extension->may_run_in(is_private()))
        return;
    auto location = m_button_menu->button == WebView::ExtensionButton::PageAction ? "page_action"sv : "button"sv;
    auto button_items = items_of_extension(*this, *extension, location);

    auto& tools_items = m_button_menu->tools_items;
    HashMap<String, u64> shown;
    for (auto& [id_json, parent_id_json, icon_path, item] : items_of_extension(*this, *extension, "tools"sv)) {
        // An item for both menus shows once.
        if (button_items.contains([&](auto const& other) { return other.id_json == id_json; }))
            continue;
        if (parent_id_json.has_value()) {
            item.parent_id = shown.get(*parent_id_json).copy();
            if (!item.parent_id.has_value())
                continue;
        }
        if (shown.is_empty() && !menu.items.is_empty()) {
            WebView::ExtensionMenuItem divider;
            divider.id = tools_divider_id;
            divider.type = "separator"_string;
            menu.items.append(move(divider));
        }
        // An item keeps its ID when the extension changes the open menu.
        auto index = tools_items.find_first_index_if([&](auto const& other) { return other.id_json == id_json; }).value_or_lazy_evaluated([&] {
            tools_items.append({ .id_json = id_json, .awaited_icon_path = {} });
            return tools_items.size() - 1;
        });
        item.id = tools_item_flag | index;
        tools_items[index].awaited_icon_path = {};
        if (icon_path.has_value() && !m_engine.fill_tools_item_icon(item, *extension, *icon_path))
            tools_items[index].awaited_icon_path = move(icon_path);
        shown.set(id_json, item.id);
        menu.items.append(move(item));
    }
}

void View::tools_item_icons_did_change()
{
    if (!m_button_menu.has_value())
        return;
    auto extension = WebView::Application::extension_registry().find_by_id(m_button_menu->extension_id);
    if (!extension || !extension->is_loaded())
        return;
    WebView::ExtensionMenu icons { .extension_id = extension->id(), .extension_name = extension->name(), .items = {}, .icons_only = true };
    for (size_t index = 0; index < m_button_menu->tools_items.size(); ++index) {
        auto& path = m_button_menu->tools_items[index].awaited_icon_path;
        WebView::ExtensionMenuItem item;
        item.id = tools_item_flag | index;
        if (path.has_value() && m_engine.fill_tools_item_icon(item, *extension, *path)) {
            path = {};
            icons.items.append(move(item));
        }
    }
    if (!icons.items.is_empty())
        send_extension_menu_icons(m_button_menu->menu_id, icons);
}

void View::click_tools_item(u64 item_id, u32 modifiers)
{
    auto index = item_id & ~tools_item_flag;
    if (!m_button_menu.has_value() || index >= m_button_menu->tools_items.size())
        return;
    auto const& [menu_id, extension_id, button, tools_items] = *m_button_menu;
    auto extension = WebView::Application::extension_registry().find_by_id(extension_id);
    if (!extension || !extension->is_loaded())
        return;
    auto items = items_of_extension(*this, *extension, "tools"sv);
    auto position = items.find_first_index_if([&](auto const& other) { return other.id_json == tools_items[index].id_json; });
    if (!position.has_value())
        return;
    for (auto const& menu : WebView::ExtensionMenus::tools_menu_for(*this, menu_id)) {
        if (menu.extension_id == extension_id && menu.items.size() == items.size())
            WebView::ExtensionMenus::click(*this, menu.items[*position].id, modifiers);
    }
    // The shell may have said already that the menu closed.
    WebView::ExtensionMenus::hide(*this, menu_id);
}

void View::click_extension_menu_item(u64 item_id, u32 modifiers)
{
    modifiers &= static_cast<u32>(KeyModifier::Mod_Mask);
    if (item_id & tools_item_flag)
        click_tools_item(item_id, modifiers);
    else
        WebView::ExtensionMenus::click(*this, item_id, modifiers);
}

void View::open_extension_menu(u64 menu_id, LbExtensionMenuOwner owner, StringView owner_id)
{
    m_button_menu.clear();
    m_tools_menu.clear();
    auto open_button_menu = [&](WebView::ExtensionButton button) {
        m_engine.prepare_tools_item_icons();
        auto extension_id = MUST(String::from_utf8(owner_id));
        auto menus = WebView::ExtensionMenus::button_menu_for(*this, menu_id, owner_id, button);
        m_button_menu = ButtonMenu { .menu_id = menu_id, .extension_id = extension_id, .button = button, .tools_items = {} };
        if (menus.is_empty()) {
            auto extension = WebView::Application::extension_registry().find_by_id(extension_id);
            menus.append({ .extension_id = extension_id, .extension_name = extension ? extension->name() : String {}, .items = {}, .icons_only = false });
        }
        return menus;
    };
    auto menus = [&] {
        switch (owner) {
        case LB_EXTENSION_MENU_OF_TAB:
            return WebView::ExtensionMenus::tab_menu_for(*this, menu_id);
        case LB_EXTENSION_MENU_OF_BUTTON:
            return open_button_menu(WebView::ExtensionButton::Action);
        case LB_EXTENSION_MENU_OF_PAGE_ACTION:
            return open_button_menu(WebView::ExtensionButton::PageAction);
        case LB_EXTENSION_MENU_OF_TOOLS:
            m_tools_menu = ToolsMenu { .menu_id = menu_id, .extension_id = MUST(String::from_utf8(owner_id)) };
            return WebView::ExtensionMenus::tools_menu_for(*this, menu_id);
        case LB_EXTENSION_MENU_OF_BOOKMARK:
            return WebView::ExtensionMenus::bookmark_menu_for(*this, menu_id, owner_id);
        }
        VERIFY_NOT_REACHED();
    }();
    for (auto& menu : menus)
        send_extension_menu(menu_id, move(menu));
}

void View::hide_extension_menu(u64 menu_id)
{
    WebView::ExtensionMenus::hide(*this, menu_id);
    if (m_button_menu.has_value() && m_button_menu->menu_id == menu_id) {
        for (auto& item : m_button_menu->tools_items)
            item.awaited_icon_path = {};
    }
}

void View::send_extension_menu(u64 menu_id, WebView::ExtensionMenu menu)
{
    // Ladybird's Tools menu has the items of every extension.
    if (m_tools_menu.has_value() && m_tools_menu->menu_id == menu_id && m_tools_menu->extension_id != menu.extension_id)
        return;
    if (m_button_menu.has_value() && m_button_menu->menu_id == menu_id)
        append_tools_items(menu);
    ShellMenuItems items;
    items.append(menu);
    auto const& callbacks = m_engine.callbacks();
    callbacks.extension_menu_changed(callbacks.context, m_tab_id, menu_id, lb_string(menu.extension_id), items.items.data(), items.items.size());
}

void View::send_extension_menu_icons(u64 menu_id, WebView::ExtensionMenu const& menu)
{
    ShellMenuItems items;
    items.append(menu);
    auto const& callbacks = m_engine.callbacks();
    callbacks.extension_menu_icons_changed(callbacks.context, m_tab_id, menu_id, items.items.data(), items.items.size());
}

}
