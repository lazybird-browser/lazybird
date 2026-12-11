/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Function.h>
#include <AK/Span.h>
#include <AK/StringView.h>

#include "zanybird_bridge.h"

namespace Zanybird {

// The engine's thread calls these functions. On macOS, they use the system clipboard directly. Elsewhere, the clipboard
// belongs to the shell's connection to the display, so the shell reads and writes it. A read calls back on the engine's
// thread, after the function returns or before.
void read_text_from_system_clipboard(ZbCallbacks const&, Function<void(ByteString)>);
void write_text_to_system_clipboard(ZbCallbacks const&, StringView);
void write_png_to_system_clipboard(ZbCallbacks const&, ReadonlyBytes);

// The shell's answer to a read. Call it on the engine's thread.
void system_clipboard_was_read(u64 request_id, ByteString text);

}
