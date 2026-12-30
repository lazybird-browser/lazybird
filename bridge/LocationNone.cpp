/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "Location.h"

namespace Lazybird {

// Ladybird has no provider of the location for Linux or Windows yet.
bool system_provides_location()
{
    return false;
}

void deliver_location_updates()
{
}

}
