/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/HashMap.h>
#include <AK/HashTable.h>
#include <AK/JsonObject.h>
#include <AK/OwnPtr.h>
#include <LibRequests/Request.h>
#include <LibWebView/Autocomplete.h>
#include <LibWebView/AutocompleteService.h>
#include <LibWebView/ExtensionPlaces.h>
#include <LibWebView/FaviconStore.h>
#include <LibWebView/HistoryStore.h>

#include "Bookmarks.h"
#include "DownloadHistory.h"
#include "DownloadsPage.h"
#include "lazybird_bridge.h"

namespace Lazybird {

struct PageFavicon {
    // None when the page has no favicon.
    Optional<String> hash;
    // Whether it is the favicon of the whole site.
    bool is_root { false };
};

// Ladybird leaves the history, the bookmarks and the favicons to its UI. So the bridge keeps them here.
class Places final : public WebView::AutocompleteHost {
    AK_ALLOC_WITH_KMALLOC;

public:
    Places(LbCallbacks const&, DownloadHistory*);
    virtual ~Places() override;

    WebView::HistoryStore& history() { return *m_history_store; }
    WebView::BookmarkStore& bookmarks() { return *m_bookmark_store; }

    void record_visit(URL::URL const&, Optional<String> const& title, WebView::HistoryVisitTransition);
    void record_title(URL::URL const&, String const& title);
    PageFavicon record_favicon(URL::URL const& page_url, Gfx::Bitmap const&, Optional<URL::URL const&> icon_url, ReadonlySpan<URL::URL> redirect_sources);
    // Returns whether the history is cleared.
    bool clear_history_since(UnixDateTime);

    // For the sync with other machines. The times are in milliseconds since 1970, both ends included.
    void send_history_pages(u64 request_id, i64 visited_since, i64 visited_until);
    void apply_synced_history(JsonObject const& changes);
    Bookmarks& synced_bookmarks() { return *m_bookmarks; }

    void query_suggestions(u64 query_id, String text, WebView::IsPrivate);
    void cancel_suggestions();
    void record_location_bar_use(WebView::OmniboxEngagement);
    // What extensions ask of the history and the bookmarks. The closed tabs are not here, as the shell keeps them.
    WebView::ExtensionPlaces::UI ui_for_extensions();
    void send_top_sites(u64 request_id, size_t limit);
    void send_details_for_address(ByteString const& address);

private:
    // ^WebView::AutocompleteHost
    virtual WebView::AutocompleteService& autocomplete_service() override { return *m_autocomplete_service; }
    virtual WebView::Settings& autocomplete_settings() override;
    virtual void resolve_external_url_handler(URL::URL const&, WebView::ExternalURLHandlerCallback) const override;
    virtual Function<void()> fetch_remote_suggestions(WebView::SearchEngine const&, String const& query, WebView::IsPrivate, Function<void(RemoteResponse)> on_response) override;

    void send_site_details(StringView address, URL::URL const&, Optional<String> const& title, Optional<ByteBuffer> const& favicon_png);
    void search_history_for_extension(WebView::ExtensionHistorySearch const&, Function<void(IPC::ReplyOr<Optional<Vector<WebView::ExtensionHistoryPage>>>)>);
    // Returns whether the history has the visit now.
    bool record_visit_at(WebView::ExtensionHistoryVisit const&);
    // Returns whether the history has no such page now.
    bool remove_history_entry(URL::URL const&);
    void send_removed_history(ReadonlySpan<String> urls, Optional<UnixDateTime> cleared_since = {});
    void history_page_received_message(u64 web_ui_id, String const& name, JsonValue const& data);
    void send_suggestions(u64 query_id, Vector<WebView::AutocompleteSuggestion> const&, WebView::AutocompleteResultKind);

    LbCallbacks const& m_callbacks;
    DownloadHistory* m_download_history { nullptr };
    OwnPtr<WebView::FaviconStore> m_favicon_store;
    OwnPtr<WebView::HistoryStore> m_history_store;
    OwnPtr<WebView::AutocompleteService> m_autocomplete_service;
    OwnPtr<WebView::Autocomplete> m_autocomplete;
    // Asks the search engine with the cookies of the private session, not the profile's.
    OwnPtr<WebView::Autocomplete> m_private_autocomplete;
    HashMap<u64, NonnullRefPtr<Requests::Request>> m_suggestion_requests;
    // The open about:downloads pages, by the ID of their WebUI.
    HashMap<u64, NonnullOwnPtr<DownloadsPage>> m_downloads_pages;
    // The open about:history pages of private windows, by the ID of their WebUI. They show and change no history.
    HashTable<u64> m_private_history_pages;
    OwnPtr<WebView::BookmarkStore> m_bookmark_store;
    OwnPtr<Bookmarks> m_bookmarks;
    u64 m_next_suggestion_request_id { 1 };
};

}
