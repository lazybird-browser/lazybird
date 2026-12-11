/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <LibGfx/Color.h>

namespace Lazybird {

struct SystemColors {
    // The system makes the selection color from the user's highlight color. The color is different in the light and the
    // dark appearance.
    Gfx::Color light_selection { 128, 188, 254, 153 };
    Gfx::Color dark_selection { 63, 99, 139, 153 };
    Gfx::Color accent { 10, 132, 255 };
};

// Call this function only on the main thread, because it asks AppKit.
SystemColors read_system_colors();

}
