/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "Suggestions.h"
#include "LbString.h"

namespace Lazybird {

static u32 suggestion_kind(WebView::AutocompleteSuggestionSource source)
{
    switch (source) {
    case WebView::AutocompleteSuggestionSource::LiteralURL:
        return LB_SUGGESTION_URL;
    case WebView::AutocompleteSuggestionSource::RemoteURL:
        return LB_SUGGESTION_REMOTE_URL;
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
    case WebView::AutocompleteSuggestionSource::Extension:
        // Only a UI that offers the keywords of extensions makes these rows.
        break;
    }
    VERIFY_NOT_REACHED();
}

static WebView::AutocompleteSuggestionSource suggestion_source(u32 kind)
{
    switch (kind) {
    case LB_SUGGESTION_URL:
        return WebView::AutocompleteSuggestionSource::LiteralURL;
    case LB_SUGGESTION_REMOTE_URL:
        return WebView::AutocompleteSuggestionSource::RemoteURL;
    case LB_SUGGESTION_BROWSER_PAGE:
        return WebView::AutocompleteSuggestionSource::WebUI;
    case LB_SUGGESTION_HISTORY:
        return WebView::AutocompleteSuggestionSource::History;
    case LB_SUGGESTION_BOOKMARK:
        return WebView::AutocompleteSuggestionSource::Bookmark;
    case LB_SUGGESTION_SEARCH:
        return WebView::AutocompleteSuggestionSource::Search;
    case LB_SUGGESTION_CHOOSE_SEARCH_ENGINE:
        return WebView::AutocompleteSuggestionSource::ChooseSearchEngine;
    }
    VERIFY_NOT_REACHED();
}

ShellSuggestions::ShellSuggestions(ReadonlySpan<WebView::AutocompleteSuggestion> suggestions)
{
    // The rows point into the strings. So the vector must not grow while it is filled.
    m_strings.ensure_capacity(suggestions.size() * 4);
    auto keep = [&](String const& string) {
        m_strings.unchecked_append(string.to_byte_string());
        return lb_string(m_strings.last());
    };
    for (auto const& suggestion : suggestions) {
        m_rows.append({
            .kind = suggestion_kind(suggestion.source),
            .text = keep(suggestion.text),
            .display_text = keep(WebView::autocomplete_suggestion_display_text(suggestion)),
            .title = keep(suggestion.title.value_or(String {})),
            .subtitle = keep(suggestion.subtitle.value_or(String {})),
            .relevance = suggestion.relevance,
            .can_be_inline_completed = suggestion.can_be_inline_completed,
            .can_be_automatically_selected = suggestion.can_be_automatically_selected,
            .is_verbatim = suggestion.is_verbatim,
            .is_visited_host = suggestion.is_visited_host,
            .favicon_png = suggestion.favicon_png.has_value() ? suggestion.favicon_png->data() : nullptr,
            .favicon_png_length = suggestion.favicon_png.has_value() ? suggestion.favicon_png->size() : 0,
        });
    }
}

Vector<WebView::AutocompleteSuggestion> suggestions_from_shell(ReadonlySpan<LbSuggestion> rows)
{
    auto string = [](LbString string) { return String::from_utf8_with_replacement_character({ string.characters, string.length }); };
    auto optional_string = [&](LbString shell_string) -> Optional<String> {
        if (shell_string.length == 0)
            return {};
        return string(shell_string);
    };
    Vector<WebView::AutocompleteSuggestion> suggestions;
    suggestions.ensure_capacity(rows.size());
    for (auto const& row : rows) {
        WebView::AutocompleteSuggestion suggestion;
        suggestion.source = suggestion_source(row.kind);
        suggestion.text = string(row.text);
        suggestion.title = optional_string(row.title);
        suggestion.subtitle = optional_string(row.subtitle);
        if (row.favicon_png_length > 0)
            suggestion.favicon_png = MUST(ByteBuffer::copy(row.favicon_png, row.favicon_png_length));
        // Ladybird displays this text for a row that offers to choose a search engine.
        suggestion.highlight_input = string(row.display_text);
        suggestion.relevance = row.relevance;
        suggestion.is_verbatim = row.is_verbatim;
        suggestion.is_visited_host = row.is_visited_host;
        suggestion.can_be_automatically_selected = row.can_be_automatically_selected;
        suggestion.can_be_inline_completed = row.can_be_inline_completed;
        suggestions.unchecked_append(move(suggestion));
    }
    return suggestions;
}

}
