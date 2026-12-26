/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Noncopyable.h>
#include <AK/Span.h>
#include <AK/Vector.h>
#include <LibWebView/Autocomplete.h>

#include "lazybird_bridge.h"

namespace Lazybird {

// The rows as the shell reads them. They point into this object and into the suggestions, so both must outlive them.
class ShellSuggestions {
    AK_MAKE_NONCOPYABLE(ShellSuggestions);
    AK_MAKE_NONMOVABLE(ShellSuggestions);

public:
    explicit ShellSuggestions(ReadonlySpan<WebView::AutocompleteSuggestion>);

    LbSuggestion const* data() const { return m_rows.data(); }
    size_t size() const { return m_rows.size(); }

private:
    Vector<ByteString> m_strings;
    Vector<LbSuggestion> m_rows;
};

inline u32 shell_destination_kind(WebView::OmniboxDestinationKind kind)
{
    return kind == WebView::OmniboxDestinationKind::Search ? LB_LOCATION_BAR_DESTINATION_SEARCH : LB_LOCATION_BAR_DESTINATION_URL;
}

Vector<WebView::AutocompleteSuggestion> suggestions_from_shell(ReadonlySpan<LbSuggestion>);

}
