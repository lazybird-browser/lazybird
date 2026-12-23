/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

namespace Lazybird {

// Whether Ladybird has a provider of the system's location on this platform.
bool system_provides_location();

// The system's location service answers on the run loop of the engine's thread. But the engine's thread runs Ladybird's
// event loop, which waits on its own and never runs that run loop. So while a page uses the location, the engine calls
// this function now and then, which handles what the run loop holds and returns.
void deliver_location_updates();

}
