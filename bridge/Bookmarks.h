/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/HashTable.h>
#include <AK/JsonValue.h>
#include <LibWebView/Autocomplete.h>
#include <LibWebView/AutocompleteRanker.h>
#include <UI/Qt/BookmarkStore.h>

#include "lazybird_bridge.h"

namespace Lazybird {

// Tells the shell and the open about:bookmarks pages of each change to the bookmarks. It answers the messages of the
// pages as Ladybird's Qt UI does. Those that need a window go to the shell.
class Bookmarks final : public Ladybird::BookmarkStoreObserver {
    AK_MAKE_NONCOPYABLE(Bookmarks);
    AK_MAKE_NONMOVABLE(Bookmarks);

public:
    AK_ALLOC_WITH_KMALLOC;

    Bookmarks(LbCallbacks const&, Ladybird::BookmarkStore&);
    virtual ~Bookmarks() override = default;

    void page_opened(u64 page_id) { m_pages.set(page_id); }
    void page_closed(u64 page_id) { m_pages.remove(page_id); }
    bool has_page(u64 page_id) const { return m_pages.contains(page_id); }
    void page_received_message(u64 page_id, String const& name, JsonValue const& data);

    // The bookmarks that match what the user typed in the location bar.
    Vector<WebView::AutocompleteSuggestion> suggestions_for(StringView query, size_t max_suggestions) const;

private:
    // ^Ladybird::BookmarkStoreObserver
    virtual void bookmarks_changed() override;

    void update_autocomplete_bookmarks();
    void send_to_shell();
    void send_to_page(u64 page_id) const;

    LbCallbacks const& m_callbacks;
    Ladybird::BookmarkStore& m_store;
    Vector<WebView::AutocompleteBookmark> m_autocomplete_bookmarks;
    HashTable<u64> m_pages;
    // The shell keeps each icon that it gets, so it gets each one only once.
    HashTable<String> m_icons_of_shell;
};

}
