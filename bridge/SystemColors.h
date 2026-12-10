/*
 * Copyright (c) 2026, the Zadybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibGfx/Color.h>

namespace Zadybird {

// The colors of the system's appearance that pages take on. AppKit is only asked on the main thread.
struct SystemColors {
    // The text selection color, which follows the user's highlight color, as it looks in each appearance.
    Gfx::Color light_selection { 128, 188, 254, 153 };
    Gfx::Color dark_selection { 63, 99, 139, 153 };
    // The user's accent color.
    Gfx::Color accent { 10, 132, 255 };
};

SystemColors read_system_colors();

}
