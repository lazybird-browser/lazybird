/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <LibWebView/ExtensionOmnibox.h>
#include <LibWebView/Omnibox.h>

#include "LbString.h"
#include "Suggestions.h"
#include "lazybird_bridge.h"

namespace {

String string_from(char const* text, size_t length)
{
    return String::from_utf8_with_replacement_character({ text, length });
}

String string_from(LbString string)
{
    return string_from(string.characters, string.length);
}

struct ExtensionKeyword {
    u64 extension_load { 0 };
    String keyword;
    String description;
};

// The shell passes the queries to the engine, and the engine's rows back. So nothing here touches the engine's thread.
// The handling of extension keywords follows Ladybird's Qt SuggestionProvider.
class ShellSuggestionProvider final : public WebView::OmniboxSuggestionProvider {
public:
    AK_ALLOC_WITH_KMALLOC;

    explicit ShellSuggestionProvider(LbOmniboxCallbacks const& callbacks)
        : m_callbacks(callbacks)
    {
    }

    virtual ~ShellSuggestionProvider() override
    {
        if (s_with_extension_input == this)
            s_with_extension_input = nullptr;
    }

    virtual void query(WebView::AutocompleteQueryID query_id, String text, size_t) override
    {
        if (auto const* keyword = keyword_of(text)) {
            m_callbacks.cancel_query(m_callbacks.context);
            if (s_with_extension_input && (s_with_extension_input != this || m_extension_input->extension_load != keyword->extension_load))
                s_with_extension_input->end_extension_input();
            s_with_extension_input = this;
            m_extension_input = ExtensionInput { keyword->extension_load, query_id, {} };
            m_callbacks.extension_input_changed(m_callbacks.context, keyword->extension_load, query_id, Lazybird::lb_string(text));
            WebView::AutocompleteSuggestion typed_text;
            typed_text.source = WebView::AutocompleteSuggestionSource::Extension;
            typed_text.text = move(text);
            typed_text.title = keyword->description;
            typed_text.is_verbatim = true;
            typed_text.extension_load_serial = keyword->extension_load;
            m_extension_input->rows.append(move(typed_text));
            show_extension_rows();
            return;
        }
        end_extension_input();
        m_callbacks.query(m_callbacks.context, query_id, Lazybird::lb_string(text));
    }

    virtual void cancel() override
    {
        end_extension_input();
        m_callbacks.cancel_query(m_callbacks.context);
    }

    virtual void record_engagement(WebView::OmniboxEngagement engagement) override
    {
        m_callbacks.used(m_callbacks.context, Lazybird::lb_string(engagement.input), Lazybird::lb_string(engagement.destination),
            Lazybird::shell_destination_kind(engagement.destination_kind), engagement.was_explicit);
    }

    virtual bool accept_extension_input(String const& text, Optional<u64> expected_load, u64 suggestion_id) override
    {
        auto const* keyword = keyword_of(text);
        if (!keyword)
            return expected_load.has_value();
        // The extension reloaded, or another one took its keyword, since the row showed.
        if (expected_load.has_value() && *expected_load != keyword->extension_load)
            return true;
        if (m_extension_input.has_value() && m_extension_input->extension_load != keyword->extension_load)
            return true;
        m_callbacks.extension_input_entered(m_callbacks.context, keyword->extension_load, suggestion_id, Lazybird::lb_string(text));
        forget_extension_input();
        return true;
    }

    virtual void delete_extension_suggestion(u64 suggestion_id) override
    {
        if (m_extension_input.has_value())
            m_callbacks.delete_extension_suggestion(m_callbacks.context, m_extension_input->extension_load, suggestion_id);
    }

    virtual bool extension_input_needs_refresh() const override { return !m_extension_input.has_value(); }

    void set_extension_keywords(Vector<ExtensionKeyword> keywords)
    {
        m_extension_keywords = move(keywords);
        if (!m_extension_input.has_value())
            return;
        for (auto const& keyword : m_extension_keywords) {
            auto& typed_text = m_extension_input->rows.first();
            if (keyword.extension_load == m_extension_input->extension_load && typed_text.title != keyword.description) {
                typed_text.title = keyword.description;
                show_extension_rows();
                return;
            }
        }
    }

    void extension_suggestions_arrived(u64 extension_load, u64 query_id, ReadonlySpan<LbExtensionSuggestion> suggestions)
    {
        if (!m_extension_input.has_value() || m_extension_input->extension_load != extension_load || m_extension_input->query_id != query_id)
            return;
        auto& rows = m_extension_input->rows;
        rows.shrink(1);
        auto keyword = WebView::ExtensionOmnibox::keyword_of(rows.first().text);
        for (auto const& suggestion : suggestions) {
            WebView::AutocompleteSuggestion row;
            row.source = WebView::AutocompleteSuggestionSource::Extension;
            row.text = MUST(String::formatted("{} {}", keyword, string_from(suggestion.content)));
            row.title = string_from(suggestion.description);
            row.extension_load_serial = extension_load;
            row.extension_suggestion_id = suggestion.id;
            row.is_deletable = suggestion.is_deletable;
            rows.append(move(row));
        }
        show_extension_rows();
    }

private:
    struct ExtensionInput {
        u64 extension_load { 0 };
        WebView::AutocompleteQueryID query_id { 0 };
        // The first row is for the text as typed.
        Vector<WebView::AutocompleteSuggestion> rows;
    };

    ExtensionKeyword const* keyword_of(StringView text) const
    {
        auto typed_keyword = WebView::ExtensionOmnibox::keyword_of(text);
        if (typed_keyword.is_empty())
            return nullptr;
        for (auto const& keyword : m_extension_keywords) {
            if (keyword.keyword == typed_keyword)
                return &keyword;
        }
        return nullptr;
    }

    void show_extension_rows()
    {
        on_suggestions(m_extension_input->query_id, m_extension_input->rows, WebView::AutocompleteResultKind::Final);
    }

    void end_extension_input()
    {
        if (m_extension_input.has_value())
            m_callbacks.extension_input_changed(m_callbacks.context, m_extension_input->extension_load, 0, {});
        forget_extension_input();
    }

    void forget_extension_input()
    {
        m_extension_input = {};
        if (s_with_extension_input == this)
            s_with_extension_input = nullptr;
    }

    // Ladybird gives extensions the input of one location bar at a time. The UI tests run on many threads.
    static thread_local ShellSuggestionProvider* s_with_extension_input;

    LbOmniboxCallbacks m_callbacks;
    Vector<ExtensionKeyword> m_extension_keywords;
    Optional<ExtensionInput> m_extension_input;
};

thread_local ShellSuggestionProvider* ShellSuggestionProvider::s_with_extension_input = nullptr;

}

struct LbOmnibox {
    AK_ALLOC_WITH_KMALLOC;

    explicit LbOmnibox(LbOmniboxCallbacks const& shell_callbacks)
        : callbacks(shell_callbacks)
        , provider(new ShellSuggestionProvider(shell_callbacks))
        , omnibox(adopt_own(*provider))
    {
        omnibox.on_display_change = [this](WebView::Omnibox::Display const& display) {
            auto length = display.text.bytes().size();
            callbacks.display_changed(callbacks.context, Lazybird::lb_string(display.text), display.selection_start.value_or(length));
        };
        omnibox.on_popup_change = [this] { send_popup(); };
        omnibox.on_selection_change = [this] { send_popup(); };
        omnibox.on_commit = [this](String const& text) {
            callbacks.committed(callbacks.context, Lazybird::lb_string(text), Lazybird::shell_destination_kind(omnibox.destination_kind_for_last_commit()));
        };
        omnibox.on_extension_input_accepted = [this] { callbacks.extension_input_accepted(callbacks.context); };
    }

    void send_popup()
    {
        auto const& popup = omnibox.popup();
        if (!popup.is_visible) {
            callbacks.popup_changed(callbacks.context, nullptr, 0, -1);
            return;
        }
        Lazybird::ShellSuggestions rows { popup.suggestions };
        auto selected = popup.selected_suggestion.map([](auto index) { return static_cast<i64>(index); }).value_or(-1);
        callbacks.popup_changed(callbacks.context, rows.data(), rows.size(), selected);
    }

    LbOmniboxCallbacks callbacks;
    // The omnibox owns the provider.
    ShellSuggestionProvider* provider;
    WebView::Omnibox omnibox;
};

LbOmnibox* lb_omnibox_create(LbOmniboxCallbacks const* callbacks)
{
    return new LbOmnibox(*callbacks);
}

void lb_omnibox_destroy(LbOmnibox* omnibox)
{
    delete omnibox;
}

void lb_omnibox_begin_editing(LbOmnibox* omnibox, char const* text, size_t text_length)
{
    omnibox->omnibox.begin_editing(string_from(text, text_length));
}

void lb_omnibox_end_editing(LbOmnibox* omnibox)
{
    omnibox->omnibox.end_editing();
}

void lb_omnibox_set_suspended(LbOmnibox* omnibox, bool suspended)
{
    omnibox->omnibox.set_suspended(suspended);
}

void lb_omnibox_text_edited(LbOmnibox* omnibox, char const* text, size_t text_length, bool deleted, bool caret_at_end)
{
    if (deleted)
        omnibox->omnibox.will_delete_text();
    omnibox->omnibox.text_edited(string_from(text, text_length), caret_at_end);
}

void lb_omnibox_caret_moved(LbOmnibox* omnibox, bool at_end)
{
    omnibox->omnibox.cursor_moved(at_end);
}

void lb_omnibox_accept_completion(LbOmnibox* omnibox)
{
    omnibox->omnibox.accept_completion();
}

void lb_omnibox_return_pressed(LbOmnibox* omnibox)
{
    omnibox->omnibox.return_pressed();
}

bool lb_omnibox_escape_pressed(LbOmnibox* omnibox)
{
    return omnibox->omnibox.escape_pressed() == WebView::Omnibox::EscapeAction::ClosedPopup;
}

void lb_omnibox_select_next(LbOmnibox* omnibox)
{
    omnibox->omnibox.select_next_suggestion();
}

void lb_omnibox_select_previous(LbOmnibox* omnibox)
{
    omnibox->omnibox.select_previous_suggestion();
}

void lb_omnibox_suggestion_clicked(LbOmnibox* omnibox, size_t index)
{
    omnibox->omnibox.suggestion_clicked(index);
}

void lb_omnibox_suggestions_arrived(LbOmnibox* omnibox, uint64_t query_id, LbSuggestion const* suggestions, size_t suggestion_count, bool final)
{
    omnibox->provider->on_suggestions(query_id, Lazybird::suggestions_from_shell({ suggestions, suggestion_count }),
        final ? WebView::AutocompleteResultKind::Final : WebView::AutocompleteResultKind::Intermediate);
}

void lb_omnibox_set_extension_keywords(LbOmnibox* omnibox, LbExtensionKeyword const* keywords, size_t keyword_count)
{
    Vector<ExtensionKeyword> extension_keywords;
    for (auto const& keyword : ReadonlySpan<LbExtensionKeyword> { keywords, keyword_count }) {
        extension_keywords.append({
            .extension_load = keyword.extension_load,
            .keyword = string_from(keyword.keyword),
            .description = string_from(keyword.description),
        });
    }
    omnibox->provider->set_extension_keywords(move(extension_keywords));
}

void lb_omnibox_extension_suggestions_arrived(LbOmnibox* omnibox, uint64_t extension_load, uint64_t query_id, LbExtensionSuggestion const* suggestions, size_t suggestion_count)
{
    omnibox->provider->extension_suggestions_arrived(extension_load, query_id, { suggestions, suggestion_count });
}

bool lb_omnibox_delete_selected_suggestion(LbOmnibox* omnibox)
{
    return omnibox->omnibox.delete_selected_suggestion();
}
