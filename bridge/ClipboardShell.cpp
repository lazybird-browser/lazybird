/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/HashMap.h>

#include "Clipboard.h"

namespace Zanybird {

// Only the engine's thread uses these.
static HashMap<u64, Function<void(ByteString)>>& pending_reads()
{
    static auto& reads = *new HashMap<u64, Function<void(ByteString)>>;
    return reads;
}
static u64 s_next_read_id = 1;

void read_text_from_system_clipboard(ZbCallbacks const& callbacks, Function<void(ByteString)> on_read)
{
    auto request_id = s_next_read_id++;
    pending_reads().set(request_id, move(on_read));
    callbacks.read_clipboard(callbacks.context, request_id);
}

void system_clipboard_was_read(u64 request_id, ByteString text)
{
    if (auto on_read = pending_reads().take(request_id); on_read.has_value())
        (*on_read)(move(text));
}

void write_text_to_system_clipboard(ZbCallbacks const& callbacks, StringView text)
{
    callbacks.write_clipboard(callbacks.context, reinterpret_cast<uint8_t const*>(text.characters_without_null_termination()), text.length(), false);
}

void write_png_to_system_clipboard(ZbCallbacks const& callbacks, ReadonlyBytes png)
{
    callbacks.write_clipboard(callbacks.context, png.data(), png.size(), true);
}

}
