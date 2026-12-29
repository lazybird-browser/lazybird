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
#include "Suggestions.h"

namespace Lazybird {

static constexpr size_t DEFAULT_HISTORY_PAGE_SIZE = 50;
static constexpr size_t MAX_HISTORY_PAGE_SIZE = 100;
static constexpr size_t ALL_HISTORY_ENTRIES = NumericLimits<i32>::max();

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

    auto create_autocomplete = [this](WebView::IsPrivate is_private) {
        auto autocomplete = make<WebView::Autocomplete>(*this, is_private);
        autocomplete->on_autocomplete_query_complete = [this](auto query_id, auto suggestions, auto kind) {
            send_suggestions(query_id, suggestions, kind);
        };
        return autocomplete;
    };
    m_autocomplete = create_autocomplete(WebView::IsPrivate::No);
    m_private_autocomplete = create_autocomplete(WebView::IsPrivate::Yes);

    auto bookmarks_path = LexicalPath::join(WebView::Application::profile().paths().config, "Bookmarks.json"sv).string();
    m_bookmark_store = make<WebView::BookmarkStore>(WebView::BookmarkStore::create(move(bookmarks_path), *m_favicon_store));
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
    answer_extensions();
    if (m_download_history) {
        m_download_history->on_earlier_download_removed = [this](u64 shown_id) {
            for (auto& [_, page] : m_downloads_pages)
                page->earlier_download_removed(shown_id);
        };
    }
}

Places::~Places()
{
    WebView::ExtensionPlaces::set_ui({});
    WebView::ApplicationWebUI::set_callbacks({});
    if (m_download_history)
        m_download_history->on_earlier_download_removed = {};
    for (auto& [_, request] : m_suggestion_requests)
        request->stop();
}

static WebView::HistoryListRange history_range(i64 visited_since, i64 visited_until)
{
    return {
        .visited_since = UnixDateTime::from_milliseconds_since_epoch(visited_since),
        .visited_until = UnixDateTime::from_milliseconds_since_epoch(visited_until),
        .with_favicons = false,
    };
}

void Places::answer_extensions()
{
    // The shell keeps the closed tabs, so extensions get an error for them.
    WebView::ExtensionPlaces::set_ui({
        .search_history = [this](auto const& search, auto on_done) { search_history_for_extension(search, move(on_done)); },
        .add_history_visit = [this](auto const& visit, auto on_done) { on_done(record_visit_at(visit)); },
        .remove_history_entry = [this](auto const& url, auto on_done) { on_done(remove_history_entry(url)); },
        .read_bookmarks = [this](auto on_done) { on_done(m_bookmark_store->serialize_items().serialized()); },
        .edit_bookmarks = [this](auto const& edit_json, auto on_done) { on_done(WebView::ExtensionPlaces::edit_bookmarks(*m_bookmark_store, edit_json)); },
        .read_closed_tabs = {},
        .restore_closed_tab = {},
    });
}

void Places::search_history_for_extension(WebView::ExtensionHistorySearch const& search, Function<void(IPC::ReplyOr<Vector<WebView::ExtensionHistoryPage>>)> on_done)
{
    m_autocomplete_service->search_history(search, [this, search, on_done = move(on_done)](auto entries) mutable {
        // Without a database, the thread of the location bar does not see the history.
        if (!entries.has_value()) {
            auto range = history_range(search.visited_since_in_milliseconds, search.visited_until_in_milliseconds);
            range.match_each_word = true;
            entries = m_history_store->list_entries(search.text, 0, search.max_results, range);
        }
        Vector<WebView::ExtensionHistoryPage> pages;
        pages.ensure_capacity(entries->size());
        for (auto const& entry : *entries)
            pages.unchecked_append(WebView::ExtensionPlaces::history_page(entry));
        on_done(move(pages));
    });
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
        request = session.start_request("GET"sv, *url, *headers, {}, HTTP::CacheMode::Default, HTTP::Cookie::IncludeCredentials::Yes);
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
    record_visit_at({ url, title, UnixDateTime::now().milliseconds_since_epoch(), transition });
}

bool Places::record_visit_at(WebView::ExtensionHistoryVisit const& visit)
{
    auto recorded = m_history_store->record_visit(visit.url, visit.title, UnixDateTime::from_milliseconds_since_epoch(visit.time_in_milliseconds), visit.transition);
    if (!recorded.entry.has_value())
        return false;
    WebView::ExtensionPlaces::history_page_visited(WebView::ExtensionPlaces::history_page(*recorded.entry), recorded.title_changed);
    return true;
}

void Places::record_title(URL::URL const& url, String const& title)
{
    if (auto changed_url = m_history_store->update_title(url, title); changed_url.has_value())
        WebView::ExtensionPlaces::history_title_changed(*changed_url, title);
}

PageFavicon Places::record_favicon(URL::URL const& page_url, Gfx::Bitmap const& favicon, Optional<URL::URL const&> icon_url, ReadonlySpan<URL::URL> redirect_sources)
{
    auto encoded_favicon = Gfx::PNGWriter::encode(favicon);
    if (encoded_favicon.is_error())
        return {};
    Optional<ByteBuffer> favicon_png = encoded_favicon.release_value();
    auto hash = m_favicon_store->add_favicon(*favicon_png);
    if (!hash.has_value())
        return {};
    auto is_root = icon_url.has_value() && WebView::is_root_favicon(page_url, *icon_url);
    m_history_store->update_favicon(page_url, *hash, is_root);
    m_bookmark_store->update_favicon(page_url, *hash, icon_url, redirect_sources);
    auto send = [&](URL::URL const& url) { send_site_details(url.serialize(), url, {}, favicon_png); };
    send(page_url);
    for (auto const& source : redirect_sources)
        send(source);
    return { move(hash), is_root };
}

void Places::clear_history_since(UnixDateTime since)
{
    auto entries = m_history_store->list_entries({}, 0, ALL_HISTORY_ENTRIES, { .visited_since = since, .with_favicons = false });
    m_history_store->remove_entries_accessed_since(since);
    Vector<String> urls;
    urls.ensure_capacity(entries.size());
    for (auto& entry : entries)
        urls.unchecked_append(move(entry.url));
    send_removed_history(urls, since);
}

static void tell_extensions_of_removed_history(ReadonlySpan<String> urls)
{
    if (urls.size() > WebView::ExtensionPlaces::max_removed_history_urls)
        WebView::ExtensionPlaces::history_pages_removed(true, {});
    else if (!urls.is_empty())
        WebView::ExtensionPlaces::history_pages_removed(false, Vector<String> { urls });
}

bool Places::remove_history_entry(URL::URL const& url)
{
    // What the user typed to reach a bookmarked page stays. So the location bar keeps offering the page.
    auto remove_engagements = m_bookmark_store->is_bookmarked(url, URL::ExcludeFragment::Yes) ? WebView::RemoveHistoryEntryEngagements::No : WebView::RemoveHistoryEntryEngagements::Yes;
    auto removal = m_history_store->remove_entry_for_url(url, remove_engagements);
    if (removal == WebView::HistoryStore::Removal::Removed) {
        // The history keeps the page without the fragment.
        auto removed_url = url.serialize(URL::ExcludeFragment::Yes);
        send_removed_history({ &removed_url, 1 });
    }
    return removal != WebView::HistoryStore::Removal::Failed;
}

// The shell hears only of what the user or an extension removes here, and not of what apply_synced_history() removes.
void Places::send_removed_history(ReadonlySpan<String> urls, Optional<UnixDateTime> cleared_since)
{
    tell_extensions_of_removed_history(urls);
    JsonArray removed_urls;
    for (auto const& url : urls)
        removed_urls.must_append(url);
    auto json = removed_urls.serialized();
    auto since = cleared_since.has_value() ? max(static_cast<i64>(0), cleared_since->milliseconds_since_epoch()) : 0;
    m_callbacks.history_removed(m_callbacks.context, lb_string(json), cleared_since.has_value(), since);
}

void Places::send_history_pages(u64 request_id, i64 visited_since, i64 visited_until)
{
    JsonArray pages;
    for (auto const& entry : m_history_store->list_entries({}, 0, ALL_HISTORY_ENTRIES, history_range(visited_since, visited_until))) {
        JsonObject page;
        page.set("url"sv, entry.url);
        page.set("title"sv, entry.title.value_or(String {}));
        page.set("visited"sv, entry.last_visited_time.milliseconds_since_epoch());
        pages.must_append(move(page));
    }
    auto json = pages.serialized();
    m_callbacks.history_pages(m_callbacks.context, request_id, lb_string(json));
}

void Places::apply_synced_history(JsonObject const& changes)
{
    Vector<String> removed_urls;
    auto remove = [&](String const& url_string) {
        auto url = URL::Parser::basic_parse(url_string);
        if (url.has_value() && m_history_store->remove_entry_for_url(*url) == WebView::HistoryStore::Removal::Removed)
            removed_urls.append(url->serialize(URL::ExcludeFragment::Yes));
    };
    if (auto cleared = changes.get_array("cleared"sv); cleared.has_value()) {
        cleared->for_each([&](JsonValue const& range) {
            if (!range.is_object())
                return;
            auto since = range.as_object().get_integer<i64>("since"sv);
            auto until = range.as_object().get_integer<i64>("until"sv);
            if (!since.has_value() || !until.has_value())
                return;
            for (auto const& entry : m_history_store->list_entries({}, 0, ALL_HISTORY_ENTRIES, history_range(*since, *until)))
                remove(entry.url);
        });
    }
    if (auto removed = changes.get_array("removed"sv); removed.has_value()) {
        removed->for_each([&](JsonValue const& url) {
            if (url.is_string())
                remove(url.as_string());
        });
    }
    tell_extensions_of_removed_history(removed_urls);
    if (auto visited = changes.get_array("visited"sv); visited.has_value()) {
        visited->for_each([&](JsonValue const& page) {
            if (!page.is_object())
                return;
            auto url_string = page.as_object().get_string("url"sv);
            auto visited_at = page.as_object().get_integer<i64>("visited"sv);
            if (!url_string.has_value() || !visited_at.has_value())
                return;
            auto url = URL::Parser::basic_parse(*url_string);
            if (!url.has_value())
                return;
            // A sync that did not finish applies its changes again, which must not count as another visit.
            auto time = UnixDateTime::from_milliseconds_since_epoch(*visited_at);
            if (auto entry = m_history_store->entry_for_url(*url); entry.has_value() && entry->last_visited_time >= time)
                return;
            m_history_store->record_visit(*url, page.as_object().get_string("title"sv).copy(), time);
        });
    }
}

void Places::query_suggestions(u64 query_id, String text, WebView::IsPrivate is_private)
{
    auto& autocomplete = is_private == WebView::IsPrivate::Yes ? *m_private_autocomplete : *m_autocomplete;
    auto& other = is_private == WebView::IsPrivate::Yes ? *m_autocomplete : *m_private_autocomplete;
    other.cancel_pending_query();
    auto max_suggestions = WebView::default_autocomplete_suggestion_limit;
    auto bookmarks = m_bookmarks->suggestions_for(text, max_suggestions);
    autocomplete.query_autocomplete_engine(query_id, move(text), max_suggestions, move(bookmarks));
}

void Places::cancel_suggestions()
{
    m_autocomplete->cancel_pending_query();
    m_private_autocomplete->cancel_pending_query();
}

void Places::record_location_bar_use(WebView::OmniboxEngagement engagement)
{
    m_autocomplete->record_engagement(move(engagement));
}

void Places::send_suggestions(u64 query_id, Vector<WebView::AutocompleteSuggestion> const& suggestions, WebView::AutocompleteResultKind kind)
{
    ShellSuggestions rows { suggestions };
    m_callbacks.suggestions(m_callbacks.context, query_id, rows.data(), rows.size(), kind == WebView::AutocompleteResultKind::Final);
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

void Places::send_details_for_address(ByteString const& address)
{
    auto url = WebView::sanitize_url(address);
    if (!url.has_value()) {
        m_callbacks.site_details(m_callbacks.context, lb_string(address), nullptr);
        return;
    }
    Optional<String> title;
    Optional<ByteBuffer> favicon_png;
    if (auto entry = m_history_store->entry_for_url(*url); entry.has_value()) {
        title = move(entry->title);
        favicon_png = move(entry->favicon_png);
    }
    if (!favicon_png.has_value())
        favicon_png = m_history_store->root_favicon_for_url(*url);
    if (!favicon_png.has_value())
        favicon_png = m_history_store->favicon_for_origin(*url);
    send_site_details(address, *url, title, favicon_png);
}

void Places::send_site_details(StringView address, URL::URL const& url, Optional<String> const& title, Optional<ByteBuffer> const& favicon_png)
{
    auto serialized_url = url.serialize();
    auto site_key = WebView::favicon_site_key(url).value_or(String {});
    auto page_title = title.value_or(String {});
    LbPage page {
        .url = lb_string(serialized_url),
        .site_key = lb_string(site_key),
        .title = lb_string(page_title),
        .favicon_png = favicon_png.has_value() ? favicon_png->data() : nullptr,
        .favicon_png_length = favicon_png.has_value() ? favicon_png->size() : 0,
    };
    m_callbacks.site_details(m_callbacks.context, lb_string(address), &page);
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
        remove_history_entry(*parsed_url);
    } else if (name == "forgetHistorySite"sv) {
        send_removed_history(m_history_store->remove_entries_for_same_site(*parsed_url));
    }
}

}
