/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Base64.h>
#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/LexicalPath.h>
#include <AK/QuickSort.h>
#include <LibCore/EventLoop.h>
#include <LibDatabase/Database.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/ImageFormats/PNGWriter.h>
#include <LibHTTP/HeaderList.h>
#include <LibRequests/RequestClient.h>
#include <LibURL/Parser.h>
#include <LibWebCommon/Loader/UserAgent.h>
#include <LibWebView/Application.h>
#include <LibWebView/UIRequestSession.h>
#include <LibWebView/URL.h>
#include <LibWebView/WebUI.h>
#include <LibWebView/WebUI/ApplicationWebUI.h>

#include "LbString.h"
#include "Places.h"

namespace Lazybird {

static constexpr size_t DEFAULT_HISTORY_PAGE_SIZE = 50;
static constexpr size_t MAX_HISTORY_PAGE_SIZE = 100;

Places::Places(LbCallbacks const& callbacks, DownloadHistory* download_history)
    : m_callbacks(callbacks)
    , m_download_history(download_history)
{
    auto const& data_directory = WebView::Application::profile().paths().data;
    auto uses_sql_database = WebView::Application::browser_options().disable_sql_database == WebView::DisableSQLDatabase::No;

    // This follows the Qt frontend. The History database holds the favicons and the history. The omnibox reads the
    // database on its own thread, with its own connection.
    auto created = [&]() -> ErrorOr<bool> {
        if (!uses_sql_database)
            return false;
        auto database = TRY(Database::Database::create(data_directory, "History"sv, {}));
        auto favicons_outcome = TRY(WebView::FaviconStore::migrate_schema(database, Database::MigrationMode::CheckOnly));
        auto history_outcome = TRY(WebView::HistoryStore::migrate_schema(database, Database::MigrationMode::CheckOnly));
        if (favicons_outcome != Database::MigrationOutcome::Success || history_outcome != Database::MigrationOutcome::Success)
            return false;
        if (TRY(WebView::FaviconStore::migrate_schema(database)) != Database::MigrationOutcome::Success)
            return false;
        if (TRY(WebView::HistoryStore::migrate_schema(database)) != Database::MigrationOutcome::Success)
            return false;
        m_favicon_store = TRY(WebView::FaviconStore::create(database));
        m_history_store = TRY(WebView::HistoryStore::create(database));
        return true;
    }();

    if (!created.is_error() && created.value()) {
        m_autocomplete_service = make<WebView::AutocompleteService>(Core::EventLoop::current(), data_directory);
    } else {
        if (created.is_error())
            warnln("Lazybird: Unable to open the History database: {}", created.error());
        else if (uses_sql_database)
            warnln("Lazybird: The History database is from a newer Ladybird, so the history is not kept this time");
        m_favicon_store = WebView::FaviconStore::create();
        m_history_store = WebView::HistoryStore::create(*m_favicon_store);
        m_autocomplete_service = make<WebView::AutocompleteService>(Core::EventLoop::current(), Optional<ByteString> {});
    }

    m_autocomplete = make<WebView::Autocomplete>(*this, WebView::IsPrivate::No);
    m_autocomplete->on_autocomplete_query_complete = [this](auto query_id, auto suggestions, auto kind) {
        send_suggestions(query_id, suggestions, kind);
    };

    auto bookmarks_path = LexicalPath::join(WebView::Application::profile().paths().config, "Bookmarks.json"sv).string();
    m_bookmark_store = make<Ladybird::BookmarkStore>(Ladybird::BookmarkStore::create(move(bookmarks_path), *m_favicon_store));
    m_bookmarks = make<Bookmarks>(m_callbacks, *m_bookmark_store);

    // The history and the bookmarks share the favicons. So only now is it known which ones nothing uses any more.
    if (!created.is_error() && created.value()) {
        auto used_favicons = m_bookmark_store->favicon_hashes();
        for (auto& hash : m_history_store->referenced_favicon_hashes())
            used_favicons.set(move(hash));
        m_favicon_store->remove_unreferenced_favicons(used_favicons);
    }

    WebView::WebUI::add_application_page("history"_string, "History"_string);
    WebView::WebUI::add_application_page("bookmarks"_string, "Bookmarks"_string);
    WebView::WebUI::add_application_page("downloads"_string, "Downloads"_string);
    WebView::ApplicationWebUI::set_callbacks({
        .on_open = [this](u64 id, String const& host, WebView::IsPrivate is_private) {
            if (host == "downloads"sv)
                m_downloads_pages.set(id, make<DownloadsPage>(id, is_private, m_callbacks, m_download_history));
            else if (host == "bookmarks"sv)
                m_bookmarks->page_opened(id);
            else if (host == "history"sv && is_private == WebView::IsPrivate::Yes)
                m_private_history_pages.set(id); },
        .on_message = [this](u64 id, String name, JsonValue data) {
            if (auto page = m_downloads_pages.get(id); page.has_value())
                (*page)->received_message(name, data);
            else if (m_bookmarks->has_page(id))
                m_bookmarks->page_received_message(id, name, data);
            else
                history_page_received_message(id, name, data); },
        .on_close = [this](u64 id) {
            m_downloads_pages.remove(id);
            m_private_history_pages.remove(id);
            m_bookmarks->page_closed(id); },
    });
    if (m_download_history) {
        m_download_history->on_earlier_download_removed = [this](u64 shown_id) {
            for (auto& [_, page] : m_downloads_pages)
                page->earlier_download_removed(shown_id);
        };
    }
}

Places::~Places()
{
    WebView::ApplicationWebUI::set_callbacks({});
    if (m_download_history)
        m_download_history->on_earlier_download_removed = {};
    for (auto& [_, request] : m_suggestion_requests)
        request->stop();
}

WebView::Settings& Places::autocomplete_settings()
{
    return WebView::Application::settings();
}

void Places::resolve_external_url_handler(URL::URL const& url, WebView::ExternalURLHandlerCallback callback) const
{
    WebView::Application::the().resolve_external_url_handler(url, move(callback));
}

// This follows the Hub of the Qt frontend. The request goes to the suggestions URL of the search engine, with the
// browser's user agent.
Function<void()> Places::fetch_remote_suggestions(WebView::SearchEngine const& engine, String const& query, WebView::IsPrivate is_private, Function<void(RemoteResponse)> on_response)
{
    auto url = engine.suggestions_url_for_query(query);
    WebView::UIRequestSession session(is_private);
    RefPtr<Requests::Request> request;
    if (url.has_value()) {
        auto headers = HTTP::HeaderList::create();
        headers->set({ "User-Agent"sv, Web::default_user_agent });
        if (auto client = session.client(); !client.is_error())
            request = client.value()->start_request("GET"sv, *url, HTTP::Cookie::SameSiteContext::same_site(), *headers, {}, HTTP::CacheMode::Default, HTTP::Cookie::IncludeCredentials::Yes);
    }
    if (!request) {
        Core::deferred_invoke([on_response = move(on_response)] {
            on_response({ .had_network_error = true, .response_code = {}, .content_type = {}, .body = {} });
        });
        return [] { };
    }

    auto request_id = m_next_suggestion_request_id++;
    request->set_buffered_request_finished_callback(
        [this, session = move(session), request_id, on_response = move(on_response)](u64, Requests::RequestTimingInfo const&, Optional<Requests::NetworkError> const& network_error,
            NonnullRefPtr<HTTP::HeaderList> response_headers, Optional<u32> response_code, Optional<String>, Requests::CacheState, Core::ImmutableBytes payload) mutable {
            auto content_type = response_headers->get("Content-Type"sv);
            auto body = ByteBuffer::copy(payload.bytes());
            on_response({
                .had_network_error = network_error.has_value(),
                .response_code = response_code,
                .content_type = move(content_type),
                .body = body.is_error() ? ByteBuffer {} : body.release_value(),
            });
            // Do not destroy a request from inside its own callback. So remove it later.
            Core::deferred_invoke([this, request_id] { m_suggestion_requests.remove(request_id); });
        });
    m_suggestion_requests.set(request_id, request.release_nonnull());
    return [this, request_id] {
        if (auto request = m_suggestion_requests.take(request_id); request.has_value())
            (*request)->stop();
    };
}

void Places::record_visit(URL::URL const& url, Optional<String> const& title, WebView::HistoryVisitTransition transition)
{
    m_history_store->record_visit(url, title, UnixDateTime::now(), transition);
}

void Places::record_title(URL::URL const& url, String const& title)
{
    m_history_store->update_title(url, title);
}

PageFavicon Places::record_favicon(URL::URL const& page_url, Gfx::Bitmap const& favicon, Optional<URL::URL const&> icon_url, ReadonlySpan<URL::URL> redirect_sources)
{
    auto favicon_png = Gfx::PNGWriter::encode(favicon);
    if (favicon_png.is_error())
        return {};
    auto hash = m_favicon_store->add_favicon(favicon_png.release_value());
    if (!hash.has_value())
        return {};
    auto is_root = icon_url.has_value() && WebView::is_root_favicon(page_url, *icon_url);
    m_history_store->update_favicon(page_url, *hash, is_root);
    m_bookmark_store->update_favicon(page_url, *hash, icon_url, redirect_sources);
    return { move(hash), is_root };
}

void Places::clear_history_since(UnixDateTime since)
{
    m_history_store->remove_entries_accessed_since(since);
}

void Places::query_suggestions(u64 query_id, String text)
{
    auto max_suggestions = WebView::default_autocomplete_suggestion_limit;
    auto bookmarks = m_bookmarks->suggestions_for(text, max_suggestions);
    m_autocomplete->query_autocomplete_engine(query_id, move(text), max_suggestions, move(bookmarks));
}

void Places::cancel_suggestions()
{
    m_autocomplete->cancel_pending_query();
}

void Places::record_location_bar_use(WebView::OmniboxEngagement engagement)
{
    m_autocomplete->record_engagement(move(engagement));
}

static u32 suggestion_kind(WebView::AutocompleteSuggestionSource source)
{
    switch (source) {
    case WebView::AutocompleteSuggestionSource::LiteralURL:
    case WebView::AutocompleteSuggestionSource::RemoteURL:
        return LB_SUGGESTION_URL;
    case WebView::AutocompleteSuggestionSource::WebUI:
        return LB_SUGGESTION_BROWSER_PAGE;
    case WebView::AutocompleteSuggestionSource::History:
    case WebView::AutocompleteSuggestionSource::Adaptive:
        return LB_SUGGESTION_HISTORY;
    case WebView::AutocompleteSuggestionSource::Bookmark:
        return LB_SUGGESTION_BOOKMARK;
    case WebView::AutocompleteSuggestionSource::Search:
        return LB_SUGGESTION_SEARCH;
    case WebView::AutocompleteSuggestionSource::ChooseSearchEngine:
        return LB_SUGGESTION_CHOOSE_SEARCH_ENGINE;
    }
    VERIFY_NOT_REACHED();
}

void Places::send_suggestions(u64 query_id, Vector<WebView::AutocompleteSuggestion> const& suggestions, WebView::AutocompleteResultKind kind)
{
    // The shell reads the strings in this vector until the call returns. So the vector must not grow meanwhile.
    Vector<ByteString> strings;
    strings.ensure_capacity(suggestions.size() * 4);
    auto keep = [&](String const& string) {
        strings.unchecked_append(string.to_byte_string());
        return lb_string(strings.last());
    };
    Vector<LbSuggestion> shell_suggestions;
    for (auto const& suggestion : suggestions) {
        shell_suggestions.append({
            .kind = suggestion_kind(suggestion.source),
            .text = keep(suggestion.text),
            .display_text = keep(WebView::autocomplete_suggestion_display_text(suggestion)),
            .title = keep(suggestion.title.value_or(String {})),
            .subtitle = keep(suggestion.subtitle.value_or(String {})),
            .can_be_inline_completed = suggestion.can_be_inline_completed,
            .favicon_png = suggestion.favicon_png.has_value() ? suggestion.favicon_png->data() : nullptr,
            .favicon_png_length = suggestion.favicon_png.has_value() ? suggestion.favicon_png->size() : 0,
        });
    }
    m_callbacks.suggestions(m_callbacks.context, query_id, shell_suggestions.data(), shell_suggestions.size(), kind == WebView::AutocompleteResultKind::Final);
}

static Optional<String> site_key_for_entry(WebView::HistoryEntry const& entry);

void Places::send_top_sites(u64 request_id, size_t limit)
{
    // The history lists pages by their last visit. This code assumes that the latest 500 pages hold the sites that the
    // user visits most.
    auto entries = m_history_store->list_entries({}, 0, 500);
    quick_sort(entries, [](auto const& a, auto const& b) {
        if (a.visit_count != b.visit_count)
            return a.visit_count > b.visit_count;
        return a.last_visited_time > b.last_visited_time;
    });

    HashTable<String> seen_sites;
    Vector<WebView::HistoryEntry const*> top_sites;
    for (auto const& entry : entries) {
        if (top_sites.size() >= limit)
            break;
        if (!entry.url.starts_with_bytes("http"sv))
            continue;
        auto site = site_key_for_entry(entry);
        if (!site.has_value() || seen_sites.set(*site) != HashSetResult::InsertedNewEntry)
            continue;
        top_sites.append(&entry);
    }

    Vector<ByteString> strings;
    strings.ensure_capacity(top_sites.size() * 3);
    auto keep = [&](String const& string) {
        strings.unchecked_append(string.to_byte_string());
        return lb_string(strings.last());
    };
    Vector<LbPage> pages;
    for (auto const* entry : top_sites) {
        auto url = URL::Parser::basic_parse(entry->url);
        pages.append({
            .url = keep(entry->url),
            .site_key = keep(url.has_value() ? WebView::favicon_site_key(*url).value_or(String {}) : String {}),
            .title = keep(entry->title.value_or(String {})),
            .favicon_png = entry->favicon_png.has_value() ? entry->favicon_png->data() : nullptr,
            .favicon_png_length = entry->favicon_png.has_value() ? entry->favicon_png->size() : 0,
        });
    }
    m_callbacks.top_sites(m_callbacks.context, request_id, pages.data(), pages.size());
}

static Optional<String> site_key_for_entry(WebView::HistoryEntry const& entry)
{
    auto parsed_url = URL::Parser::basic_parse(entry.url);
    if (!parsed_url.has_value() || !parsed_url->host().has_value() || parsed_url->host()->is_empty_host())
        return {};
    if (auto registrable_domain = parsed_url->host()->registrable_domain(); registrable_domain.has_value())
        return registrable_domain.release_value();
    return MUST(String::from_utf8(parsed_url->serialized_host()));
}

static JsonObject serialize_history_entry(WebView::HistoryEntry const& entry)
{
    String favicon_base64_png;
    if (entry.favicon_png.has_value()) {
        if (auto encoded = encode_base64(entry.favicon_png->bytes()); !encoded.is_error())
            favicon_base64_png = encoded.release_value();
    }

    JsonObject serialized;
    serialized.set("url"sv, entry.url);
    serialized.set("title"sv, entry.title.value_or(String {}));
    serialized.set("faviconBase64Png"sv, move(favicon_base64_png));
    serialized.set("visitCount"sv, entry.visit_count);
    serialized.set("lastVisitedTime"sv, entry.last_visited_time.milliseconds_since_epoch());
    serialized.set("siteKey"sv, site_key_for_entry(entry).value_or(String {}));
    return serialized;
}

// about:history sends these messages. The history page of the Qt frontend answers the same messages.
void Places::history_page_received_message(u64 web_ui_id, String const& name, JsonValue const& data)
{
    if (!data.is_object())
        return;
    auto const& object = data.as_object();
    auto is_private = m_private_history_pages.contains(web_ui_id);

    if (name == "loadHistoryEntries"sv) {
        auto offset = object.get_integer<size_t>("offset"sv).value_or(0);
        auto limit = min(object.get_integer<size_t>("limit"sv).value_or(DEFAULT_HISTORY_PAGE_SIZE), MAX_HISTORY_PAGE_SIZE);
        auto request_id = object.get_integer<i64>("requestId"sv).value_or(0);
        auto query = object.get_string("query"sv).value_or(String {});

        Vector<WebView::HistoryEntry> entries;
        if (!is_private)
            entries = m_history_store->list_entries(query, offset, limit + 1);
        auto has_more = entries.size() > limit;
        if (has_more)
            entries.resize(limit);

        JsonArray serialized_entries;
        serialized_entries.ensure_capacity(entries.size());
        for (auto const& entry : entries)
            serialized_entries.must_append(serialize_history_entry(entry));

        JsonObject result;
        result.set("requestId"sv, request_id);
        result.set("query"sv, query);
        result.set("offset"sv, offset);
        result.set("hasMore"sv, has_more);
        result.set("entries"sv, move(serialized_entries));
        if (auto* web_ui = WebView::ApplicationWebUI::find(web_ui_id))
            web_ui->send_to_page("loadHistoryEntries"_string, move(result));
        return;
    }

    if (is_private)
        return;
    auto url = object.get_string("url"sv);
    if (!url.has_value())
        return;
    auto parsed_url = URL::Parser::basic_parse(*url);
    if (!parsed_url.has_value())
        return;

    if (name == "removeHistoryEntry"sv) {
        // What the user typed to reach a bookmarked page stays. So the location bar keeps offering the page.
        auto remove_engagements = m_bookmark_store->is_bookmarked(*parsed_url) ? WebView::RemoveHistoryEntryEngagements::No : WebView::RemoveHistoryEntryEngagements::Yes;
        m_history_store->remove_entry_for_url(*parsed_url, remove_engagements);
    } else if (name == "forgetHistorySite"sv) {
        (void)m_history_store->remove_entries_for_same_site(*parsed_url);
    }
}

}
