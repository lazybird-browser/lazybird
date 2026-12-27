/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "SystemIdleTime.h"

#import <CoreGraphics/CoreGraphics.h>

namespace Lazybird {

void query_system_idle_seconds(Function<void(u64)> on_answer)
{
    auto seconds = CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType);
    on_answer(seconds > 0 ? static_cast<u64>(seconds) : 0);
}

}
