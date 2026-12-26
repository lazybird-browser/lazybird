/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <LibWebView/WebUI/ApplicationWebUI.h>

#include "Bookmarks.h"
#include "LbString.h"

namespace Lazybird {

Bookmarks::Bookmarks(LbCallbacks const& callbacks, Ladybird::BookmarkStore& store)
    : BookmarkStoreObserver(store)
    , m_callbacks(callbacks)
    , m_store(store)
{
    update_autocomplete_bookmarks();
    send_to_shell();
}

void Bookmarks::bookmarks_changed()
{
    update_autocomplete_bookmarks();
    send_to_shell();
    for (auto page_id : m_pages)
        send_to_page(page_id);
}

static void append_autocomplete_bookmarks(Ladybird::BookmarkStore const& store, Vector<WebView::AutocompleteBookmark>& autocomplete_bookmarks, ReadonlySpan<Ladybird::BookmarkItem> items, Optional<String> const& parent_folder)
{
    for (auto const& item : items) {
        if (item.is_bookmark()) {
            auto const& bookmark = item.bookmark();
            autocomplete_bookmarks.append({
                .url = bookmark.url.serialize(URL::ExcludeFragment::Yes),
                .title = bookmark.title,
                .folder = parent_folder,
                .favicon_png = bookmark.favicon_hash.has_value() ? store.favicon_png(*bookmark.favicon_hash) : OptionalNone {},
            });
            continue;
        }
        auto const& title = item.folder().title;
        auto folder = parent_folder;
        if (title.has_value() && !title->is_empty())
            folder = parent_folder.has_value() ? MUST(String::formatted("{} / {}", *parent_folder, *title)) : *title;
        append_autocomplete_bookmarks(store, autocomplete_bookmarks, item.folder().children, folder);
    }
}

void Bookmarks::update_autocomplete_bookmarks()
{
    m_autocomplete_bookmarks.clear();
    append_autocomplete_bookmarks(m_store, m_autocomplete_bookmarks, m_store.root_items(), {});
}

Vector<WebView::AutocompleteSuggestion> Bookmarks::suggestions_for(StringView query, size_t max_suggestions) const
{
    return WebView::rank_bookmark_suggestions(query.trim_whitespace(), m_autocomplete_bookmarks, WebView::autocomplete_preliminary_limit(max_suggestions));
}

void Bookmarks::send_to_shell()
{
    for (auto const& hash : m_store.favicon_hashes()) {
        if (m_icons_of_shell.contains(hash))
            continue;
        auto png = m_store.favicon_png(hash);
        if (!png.has_value())
            continue;
        m_icons_of_shell.set(hash);
        m_callbacks.bookmark_icon(m_callbacks.context, lb_string(hash), png->data(), png->size());
    }
    auto items = m_store.serialize_items().serialized();
    m_callbacks.bookmarks_changed(m_callbacks.context, lb_string(items));
}

void Bookmarks::send_to_page(u64 page_id) const
{
    if (auto* page = WebView::ApplicationWebUI::find(page_id))
        page->send_to_page("loadBookmarks"_string, m_store.serialize_items([this](String const& hash) { return m_store.favicon_png(hash); }));
}

static Vector<String> item_ids(JsonObject const& object)
{
    Vector<String> ids;
    if (auto array = object.get_array("ids"sv); array.has_value()) {
        array->for_each([&](JsonValue const& id) {
            if (id.is_string())
                ids.append(id.as_string());
        });
    }
    return ids;
}

void Bookmarks::page_received_message(u64 page_id, String const& name, JsonValue const& data)
{
    if (name == "loadBookmarks"sv) {
        send_to_page(page_id);
    } else if (name == "moveItems"sv && data.is_object()) {
        auto const& object = data.as_object();
        if (auto index = object.get_integer<size_t>("index"sv); index.has_value())
            m_store.move_items(item_ids(object), object.get_string("targetFolderId"sv), *index);
    } else if (name == "deleteItems"sv && data.is_object()) {
        m_store.remove_items(item_ids(data.as_object()));
    } else if (name == "importBookmarks"sv && data.is_array()) {
        m_store.import_items(data.as_array());
    } else {
        auto json = data.serialized();
        m_callbacks.bookmarks_page_message(m_callbacks.context, page_id, lb_string(name), lb_string(json));
    }
}

}
