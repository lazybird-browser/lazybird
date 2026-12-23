/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "SystemPreferences.h"

namespace Lazybird {

void watch_system_preferences(Function<void(SystemPreferences)>)
{
}

Vector<String> system_preferred_languages()
{
    return {};
}

bool system_scrolls_elastically()
{
    return false;
}

}
