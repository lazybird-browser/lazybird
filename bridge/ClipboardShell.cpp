/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/HashMap.h>

#include "Clipboard.h"

namespace Lazybird {

// Only the engine's thread uses these.
static HashMap<u64, Function<void(Web::Clipboard::SystemClipboardItem)>>& pending_reads()
{
    static auto& reads = *new HashMap<u64, Function<void(Web::Clipboard::SystemClipboardItem)>>;
    return reads;
}
static u64 s_next_read_id = 1;

void read_item_from_system_clipboard(LbCallbacks const& callbacks, Function<void(Web::Clipboard::SystemClipboardItem)> on_read)
{
    auto request_id = s_next_read_id++;
    pending_reads().set(request_id, move(on_read));
    callbacks.read_clipboard(callbacks.context, request_id);
}

void system_clipboard_was_read(u64 request_id, ByteString text, ByteString web_custom_data)
{
    auto on_read = pending_reads().take(request_id);
    if (!on_read.has_value())
        return;
    Web::Clipboard::SystemClipboardItem item;
    if (!text.is_empty())
        item.system_clipboard_representations.append({ .name = "text/plain"_string, .data = move(text) });
    if (!web_custom_data.is_empty())
        item.system_clipboard_representations.append({ .name = MUST(String::from_utf8(Web::Clipboard::web_custom_data_format)), .data = move(web_custom_data) });
    (*on_read)(move(item));
}

void write_item_to_system_clipboard(LbCallbacks const& callbacks, Web::Clipboard::SystemClipboardItem const& item)
{
    auto data_of = [&](StringView name) -> ByteString const* {
        for (auto const& representation : item.system_clipboard_representations) {
            if (representation.name == name)
                return representation.data.get_pointer<ByteString>();
        }
        return nullptr;
    };
    auto const* text = data_of("text/plain"sv);
    auto const* web_custom_data = data_of(Web::Clipboard::web_custom_data_format);
    if (text || web_custom_data) {
        auto text_bytes = text ? text->bytes() : ReadonlyBytes {};
        auto web_custom_bytes = web_custom_data ? web_custom_data->bytes() : ReadonlyBytes {};
        callbacks.write_clipboard(callbacks.context, text_bytes.data(), text_bytes.size(), false, web_custom_bytes.data(), web_custom_bytes.size());
        return;
    }
    if (auto const* png = data_of("image/png"sv))
        callbacks.write_clipboard(callbacks.context, reinterpret_cast<uint8_t const*>(png->characters()), png->length(), true, nullptr, 0);
}

}
