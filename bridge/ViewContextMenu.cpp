/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/TemporaryChange.h>
#include <LibURL/Parser.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebView/Application.h>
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

// The strings of the items point into the menu.
static void append_extension_items(Vector<LbExtensionMenuItem>& extension_items, WebView::ExtensionMenu const& extension_menu)
{
    for (auto const& item : extension_menu.items) {
        auto type = LB_EXTENSION_MENU_ITEM_NORMAL;
        if (item.type == "checkbox"sv)
            type = LB_EXTENSION_MENU_ITEM_CHECKBOX;
        else if (item.type == "radio"sv)
            type = LB_EXTENSION_MENU_ITEM_RADIO;
        else if (item.type == "separator"sv)
            type = LB_EXTENSION_MENU_ITEM_SEPARATOR;
        extension_items.append({
            .extension_id = lb_string(extension_menu.extension_id),
            .extension_name = lb_string(extension_menu.extension_name),
            .id = item.id,
            .has_parent = item.parent_id.has_value(),
            .parent_id = item.parent_id.value_or(0),
            .type = static_cast<uint32_t>(type),
            .title = lb_string(item.title),
            .enabled = item.enabled,
            .checked = item.checked,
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

    Vector<LbExtensionMenuItem> extension_items;
    for (auto const& extension_menu : request.extension_menus)
        append_extension_items(extension_items, extension_menu);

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
        .extension_items = extension_items.data(),
        .extension_item_count = extension_items.size(),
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

void View::click_extension_menu_item(u64 item_id, u32 modifiers)
{
    WebView::ExtensionMenus::click(*this, item_id, modifiers & static_cast<u32>(KeyModifier::Mod_Mask));
}

void View::open_extension_menu(u64 menu_id, LbExtensionMenuOwner owner, StringView owner_id)
{
    auto menus = [&] {
        switch (owner) {
        case LB_EXTENSION_MENU_OF_TAB:
            return WebView::ExtensionMenus::tab_menu_for(*this, menu_id);
        case LB_EXTENSION_MENU_OF_BUTTON: {
            auto extension = WebView::Application::extension_registry().find_by_id(owner_id);
            return extension ? WebView::ExtensionMenus::button_menu_for(*this, menu_id, owner_id, extension->primary_button()) : Vector<WebView::ExtensionMenu> {};
        }
        case LB_EXTENSION_MENU_OF_BOOKMARK:
            return WebView::ExtensionMenus::bookmark_menu_for(*this, menu_id, owner_id);
        }
        VERIFY_NOT_REACHED();
    }();
    for (auto const& menu : menus)
        send_extension_menu(menu_id, menu);
}

void View::hide_extension_menu(u64 menu_id)
{
    WebView::ExtensionMenus::hide(*this, menu_id);
}

void View::send_extension_menu(u64 menu_id, WebView::ExtensionMenu const& menu)
{
    Vector<LbExtensionMenuItem> items;
    append_extension_items(items, menu);
    auto const& callbacks = m_engine.callbacks();
    callbacks.extension_menu_changed(callbacks.context, m_tab_id, menu_id, lb_string(menu.extension_id), items.data(), items.size());
}

}
