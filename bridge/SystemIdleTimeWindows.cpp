/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/Platform.h>

#include "SystemIdleTime.h"

#include <AK/Windows.h>

namespace Lazybird {

void query_system_idle_seconds(Function<void(u64)> on_answer)
{
    LASTINPUTINFO last_input { .cbSize = sizeof(LASTINPUTINFO), .dwTime = 0 };
    if (!GetLastInputInfo(&last_input)) {
        on_answer(0);
        return;
    }
    // Both counts are 32 bits of milliseconds, so the difference stays right when the count starts over.
    DWORD idle_milliseconds = GetTickCount() - last_input.dwTime;
    on_answer(idle_milliseconds / 1000);
}

}
