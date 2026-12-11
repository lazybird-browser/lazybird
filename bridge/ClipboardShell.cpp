/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/HashMap.h>

#include "Clipboard.h"

namespace Zanybird {

// Only the engine's thread uses these.
static HashMap<u64, Function<void(Web::Clipboard::SystemClipboardItem)>>& pending_reads()
{
    static auto& reads = *new HashMap<u64, Function<void(Web::Clipboard::SystemClipboardItem)>>;
    return reads;
}
static u64 s_next_read_id = 1;

void read_item_from_system_clipboard(ZbCallbacks const& callbacks, Function<void(Web::Clipboard::SystemClipboardItem)> on_read)
{
    auto request_id = s_next_read_id++;
    pending_reads().set(request_id, move(on_read));
    callbacks.read_clipboard(callbacks.context, request_id);
}

void system_clipboard_was_read(u64 request_id, ByteString text)
{
    auto on_read = pending_reads().take(request_id);
    if (!on_read.has_value())
        return;
    Web::Clipboard::SystemClipboardItem item;
    if (!text.is_empty())
        item.system_clipboard_representations.append({ .name = "text/plain"_string, .data = move(text) });
    (*on_read)(move(item));
}

void write_item_to_system_clipboard(ZbCallbacks const& callbacks, Web::Clipboard::SystemClipboardItem const& item)
{
    auto data_of = [&](StringView name) -> ByteString const* {
        for (auto const& representation : item.system_clipboard_representations) {
            if (representation.name == name)
                return representation.data.get_pointer<ByteString>();
        }
        return nullptr;
    };
    if (auto const* text = data_of("text/plain"sv)) {
        callbacks.write_clipboard(callbacks.context, reinterpret_cast<uint8_t const*>(text->characters()), text->length(), false);
        return;
    }
    if (auto const* png = data_of("image/png"sv))
        callbacks.write_clipboard(callbacks.context, reinterpret_cast<uint8_t const*>(png->characters()), png->length(), true);
}

}
