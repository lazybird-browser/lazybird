/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/Function.h>
#include <AK/Types.h>

namespace Lazybird {

// Calls `on_answer` on the engine's thread with the seconds since the user's last input to any app, or with 0 where the
// system does not say.
void query_system_idle_seconds(Function<void(u64)> on_answer);

}
