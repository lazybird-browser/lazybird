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
    send_to_shell();
}

void Bookmarks::bookmarks_changed()
{
    send_to_shell();
    for (auto page_id : m_pages)
        send_to_page(page_id);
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
