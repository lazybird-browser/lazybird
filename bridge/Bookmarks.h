/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/HashTable.h>
#include <AK/JsonArray.h>
#include <AK/JsonValue.h>
#include <LibWebView/Autocomplete.h>
#include <LibWebView/AutocompleteRanker.h>
#include <LibWebView/BookmarkStore.h>

#include "lazybird_bridge.h"

namespace Lazybird {

// Tells the shell and the open about:bookmarks pages of each change to the bookmarks. It answers the messages of the
// pages as Ladybird's Qt UI does. Those that need a window go to the shell.
class Bookmarks final : public WebView::BookmarkStoreObserver {
    AK_MAKE_NONCOPYABLE(Bookmarks);
    AK_MAKE_NONMOVABLE(Bookmarks);

public:
    AK_ALLOC_WITH_KMALLOC;

    Bookmarks(LbCallbacks const&, WebView::BookmarkStore&);
    virtual ~Bookmarks() override = default;

    void page_opened(u64 page_id) { m_pages.set(page_id); }
    void page_closed(u64 page_id) { m_pages.remove(page_id); }
    bool has_page(u64 page_id) const { return m_pages.contains(page_id); }
    void page_received_message(u64 page_id, String const& name, JsonValue const& data);

    // Ladybird changes nothing when it can't write the file, or when it couldn't read it at startup.
    void tell_user_unless_saved(bool saved, StringView failure) const;

    // Makes the bookmarks equal to `items`, which has the format of BookmarkStore::serialize_items(). Items that stay keep
    // their icons. Does nothing when the bookmarks are no longer `expected`, because the user changed them.
    void apply_synced(StringView expected, JsonArray const& items);

    // The bookmarks that match what the user typed in the location bar.
    Vector<WebView::AutocompleteSuggestion> suggestions_for(StringView query, size_t max_suggestions) const;

private:
    // ^WebView::BookmarkStoreObserver
    virtual void bookmarks_changed() override;
    virtual void bookmark_changed(WebView::BookmarkChange const&) override;

    void update_autocomplete_bookmarks();
    void send_to_shell();
    void send_to_page(u64 page_id) const;
    void arrange(JsonArray const& items, Optional<String> const& folder_id);

    LbCallbacks const& m_callbacks;
    WebView::BookmarkStore& m_store;
    Vector<WebView::AutocompleteBookmark> m_autocomplete_bookmarks;
    HashTable<u64> m_pages;
    bool m_is_applying_sync { false };
    // The shell keeps each icon that it gets, so it gets each one only once.
    HashTable<String> m_icons_of_shell;
};

}
