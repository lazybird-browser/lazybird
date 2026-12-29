/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/TemporaryChange.h>
#include <LibURL/Parser.h>
#include <LibWebView/ExtensionPlaces.h>
#include <LibWebView/WebUI/ApplicationWebUI.h>

#include "Bookmarks.h"
#include "LbString.h"

namespace Lazybird {

Bookmarks::Bookmarks(LbCallbacks const& callbacks, WebView::BookmarkStore& store)
    : BookmarkStoreObserver(store)
    , m_callbacks(callbacks)
    , m_store(store)
{
    update_autocomplete_bookmarks();
    send_to_shell();
}

void Bookmarks::bookmarks_changed()
{
    // The steps in between are not to be shown, and not to be synced.
    if (m_is_applying_sync)
        return;
    update_autocomplete_bookmarks();
    send_to_shell();
    for (auto page_id : m_pages)
        send_to_page(page_id);
}

// Extensions also hear of the steps of a sync, which lead them to the synced bookmarks one by one.
void Bookmarks::bookmark_changed(WebView::BookmarkChange const& change)
{
    WebView::ExtensionPlaces::bookmark_changed(WebView::ExtensionPlaces::bookmark_change_json(change));

    // The store tells of an imported folder, but not of what is in it.
    using Kind = WebView::BookmarkChange::Kind;
    if (change.kind == Kind::Created && change.item.is_folder()) {
        auto const& children = change.item.folder().children;
        for (size_t i = 0; i < children.size(); ++i)
            bookmark_changed({ Kind::Created, children[i], { change.item.id, i } });
    }
}

static void append_autocomplete_bookmarks(WebView::BookmarkStore const& store, Vector<WebView::AutocompleteBookmark>& autocomplete_bookmarks, ReadonlySpan<WebView::BookmarkItem> items, Optional<String> const& parent_folder)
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

template<typename Callback>
static void for_each_synced_item(JsonArray const& items, Callback const& callback)
{
    items.for_each([&](JsonValue const& value) {
        if (!value.is_object())
            return;
        auto const& item = value.as_object();
        auto id = item.get_string("id"sv);
        if (!id.has_value())
            return;
        callback(*id, item);
        if (auto children = item.get_array("children"sv); children.has_value())
            for_each_synced_item(*children, callback);
    });
}

static void collect_ids(ReadonlySpan<WebView::BookmarkItem> items, Vector<String>& ids)
{
    for (auto const& item : items) {
        ids.append(item.id);
        if (item.is_folder())
            collect_ids(item.folder().children, ids);
    }
}

// The order of the steps keeps every bookmark in the file at all times. So a crash between them loses none, and the next
// sync does not take a missing one for one that the user removed.
void Bookmarks::apply_synced(StringView expected, JsonArray const& items)
{
    if (m_store.serialize_items().serialized() != expected)
        return;
    {
        TemporaryChange applying { m_is_applying_sync, true };

        // Only an import keeps the IDs of new items. It puts them in a folder of its own, from where arrange() takes them.
        HashTable<String> synced_ids;
        JsonArray new_items;
        for_each_synced_item(items, [&](String const& id, JsonObject const& item) {
            synced_ids.set(id);
            if (m_store.find_item_by_id(id).has_value())
                return;
            auto new_item = item;
            new_item.remove("children"sv);
            new_items.must_append(move(new_item));
        });
        m_store.import_items(new_items);
        arrange(items, {});

        Vector<String> removed_ids;
        collect_ids(m_store.root_items(), removed_ids);
        removed_ids.remove_all_matching([&](auto const& id) { return synced_ids.contains(id); });
        m_store.remove_items(removed_ids);
    }
    bookmarks_changed();
}

// The folder is in its place already, so it is never inside of an item that moves into it.
void Bookmarks::arrange(JsonArray const& items, Optional<String> const& folder_id)
{
    Vector<String> ids;
    items.for_each([&](JsonValue const& value) {
        if (!value.is_object())
            return;
        if (auto id = value.as_object().get_string("id"sv); id.has_value())
            ids.append(*id);
    });

    auto is_arranged = [&] {
        auto const* children = &m_store.root_items();
        if (folder_id.has_value()) {
            auto folder = m_store.find_item_by_id(*folder_id);
            if (!folder.has_value() || !folder->is_folder())
                return true;
            children = &folder->folder().children;
        }
        if (children->size() < ids.size())
            return false;
        for (size_t i = 0; i < ids.size(); ++i) {
            if (children->at(i).id != ids[i])
                return false;
        }
        return true;
    }();
    if (!is_arranged)
        m_store.move_items(ids, folder_id, 0);

    items.for_each([&](JsonValue const& value) {
        if (!value.is_object())
            return;
        auto const& synced = value.as_object();
        auto id = synced.get_string("id"sv);
        if (!id.has_value())
            return;
        auto item = m_store.find_item_by_id(*id);
        if (!item.has_value())
            return;
        auto title = synced.get_string("title"sv).copy();
        if (item->is_folder()) {
            if (item->folder().title != title)
                m_store.edit_folder(*id, title);
            if (auto children = synced.get_array("children"sv); children.has_value())
                arrange(*children, id.copy());
            return;
        }
        auto url_string = synced.get_string("url"sv);
        if (!url_string.has_value())
            return;
        auto url = URL::Parser::basic_parse(*url_string);
        if (url.has_value() && (item->bookmark().url != *url || item->bookmark().title != title))
            m_store.edit_bookmark(*id, url.release_value(), title, {});
    });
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
