/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/OwnPtr.h>
#include <LibWebView/SpellChecker.h>

namespace Lazybird {

// Call this function on the engine's thread. The spell checker answers on the same thread. Without a spell checker of
// the system, the function returns null, and the pages show no misspellings.
OwnPtr<WebView::SpellChecker> create_spell_checker();

}
