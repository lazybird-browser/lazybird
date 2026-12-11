/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "SystemColors.h"

namespace Lazybird {

// Outside macOS, no system setting that every desktop shares gives these colors. So the defaults stay.
SystemColors read_system_colors()
{
    return {};
}

}
