/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "Location.h"

#import <CoreFoundation/CoreFoundation.h>

namespace Lazybird {

bool system_provides_location()
{
    return true;
}

void deliver_location_updates()
{
    CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0, false);
}

}
