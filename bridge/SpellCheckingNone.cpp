/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "SpellChecking.h"

namespace Lazybird {

// Ladybird has no spell checker for Linux yet.
OwnPtr<WebView::SpellChecker> create_spell_checker()
{
    return nullptr;
}

}
