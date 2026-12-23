/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/Function.h>
#include <AK/String.h>
#include <AK/Vector.h>

namespace Lazybird {

// What the system's settings ask of pages, where Ladybird has no setting of its own or its setting is Auto.
struct SystemPreferences {
    bool prefers_reduced_motion { false };
    bool prefers_more_contrast { false };
    bool scrollbars_always_shown { false };
    // A press on a scrollbar track beside the thumb jumps to that spot, rather than paging toward it.
    bool scrollbar_track_press_jumps { false };

    bool operator==(SystemPreferences const&) const = default;
};

// Calls `on_change` on the engine's thread with the preferences once they are read, and again each time they may have
// changed. Until then, the preferences are the defaults.
void watch_system_preferences(Function<void(SystemPreferences)> on_change);

// The languages of the system, most preferred first, as BCP 47 tags. The engine reads them as it starts, before the
// main thread could answer, so any thread can call this.
Vector<String> system_preferred_languages();

// Whether the page view says when the fingers lift from the touchpad, which a scroller that stretches past its edges
// needs to spring back.
bool system_scrolls_elastically();

}
