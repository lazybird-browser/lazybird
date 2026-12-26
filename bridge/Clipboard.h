/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Function.h>
#include <LibWebCommon/Clipboard/SystemClipboard.h>

#include "lazybird_bridge.h"

namespace Lazybird {

// The engine's thread calls these functions. On macOS, they use the system clipboard directly, with each of the item's
// representations that the pasteboard has a type for. Elsewhere, the clipboard belongs to the shell's connection to the
// display, so the shell reads and writes it, and it holds the item's text and the data of the page's own types, or
// else its PNG image. A read calls back on the engine's thread, after the function returns or before.
void read_item_from_system_clipboard(LbCallbacks const&, Function<void(Web::Clipboard::SystemClipboardItem)>);
void write_item_to_system_clipboard(LbCallbacks const&, Web::Clipboard::SystemClipboardItem const&);

// The shell's answer to a read. Call it on the engine's thread.
void system_clipboard_was_read(u64 request_id, ByteString text, ByteString web_custom_data);

}
