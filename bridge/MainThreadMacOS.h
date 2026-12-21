/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/Function.h>

#include <dispatch/dispatch.h>

namespace Lazybird {

// Ladybird runs on the engine's thread, and AppKit belongs to the main thread, which GPUI runs. Calls into AppKit go
// to the main thread with this function. The function never waits for the main thread, because the main thread can
// wait for the engine.
inline void on_main_thread(Function<void()> function)
{
    __block auto held = move(function);
    dispatch_async(dispatch_get_main_queue(), ^{
        held();
    });
}

}
