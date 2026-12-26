/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <LibWebView/Omnibox.h>

#include "LbString.h"
#include "Suggestions.h"
#include "lazybird_bridge.h"

namespace {

// The shell passes the queries to the engine, and the engine's rows back. So nothing here touches the engine's thread.
class ShellSuggestionProvider final : public WebView::OmniboxSuggestionProvider {
public:
    AK_ALLOC_WITH_KMALLOC;

    explicit ShellSuggestionProvider(LbOmniboxCallbacks const& callbacks)
        : m_callbacks(callbacks)
    {
    }

    virtual void query(WebView::AutocompleteQueryID query_id, String text, size_t) override
    {
        m_callbacks.query(m_callbacks.context, query_id, Lazybird::lb_string(text));
    }

    virtual void cancel() override
    {
        m_callbacks.cancel_query(m_callbacks.context);
    }

    virtual void record_engagement(WebView::OmniboxEngagement engagement) override
    {
        m_callbacks.used(m_callbacks.context, Lazybird::lb_string(engagement.input), Lazybird::lb_string(engagement.destination),
            Lazybird::shell_destination_kind(engagement.destination_kind), engagement.was_explicit);
    }

private:
    LbOmniboxCallbacks m_callbacks;
};

String string_from(char const* text, size_t length)
{
    return String::from_utf8_with_replacement_character({ text, length });
}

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
