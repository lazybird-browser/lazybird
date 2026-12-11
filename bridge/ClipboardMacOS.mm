/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/String.h>

#include "Clipboard.h"

#import <AppKit/AppKit.h>

namespace Zanybird {

struct PasteboardType {
    StringView mime_type;
    NSPasteboardType type;
};

// The types that a page can write. Ladybird drops any other type that a page writes.
static Array<PasteboardType, 3> pasteboard_types()
{
    return { {
        { "text/plain"sv, NSPasteboardTypeString },
        { "text/html"sv, NSPasteboardTypeHTML },
        { "image/png"sv, NSPasteboardTypePNG },
    } };
}

static ByteString byte_string_of(NSData* data)
{
    if (!data)
        return {};
    return ByteString { ReadonlyBytes { data.bytes, data.length } };
}

static void append(Web::Clipboard::SystemClipboardItem& item, StringView mime_type, ByteString data)
{
    if (data.is_empty())
        return;
    item.system_clipboard_representations.append({ .name = MUST(String::from_utf8(mime_type)), .data = move(data) });
}

// Other applications often put rich text only as RTF, and images only as TIFF, which a page can't read. So these become
// HTML and PNG, as in Safari.
static ByteString utf8_of(NSString* text)
{
    char const* utf8 = [text UTF8String];
    return utf8 ? ByteString { utf8 } : ByteString {};
}

static ByteString html_of(NSAttributedString* text)
{
    NSError* error = nil;
    auto* html = [text dataFromRange:NSMakeRange(0, text.length)
                  documentAttributes:@ { NSDocumentTypeDocumentAttribute : NSHTMLTextDocumentType }
                               error:&error];
    return byte_string_of(html);
}

static ByteString png_of_tiff(NSData* tiff)
{
    auto* image = [NSBitmapImageRep imageRepWithData:tiff];
    return byte_string_of([image representationUsingType:NSBitmapImageFileTypePNG properties:@ {}]);
}

void read_item_from_system_clipboard(ZbCallbacks const&, Function<void(Web::Clipboard::SystemClipboardItem)> on_read)
{
    Web::Clipboard::SystemClipboardItem item;
    @autoreleasepool {
        auto* pasteboard = [NSPasteboard generalPasteboard];
        NSData* rtf = [pasteboard dataForType:NSPasteboardTypeRTF];
        NSAttributedString* rich_text = rtf ? [[NSAttributedString alloc] initWithRTF:rtf documentAttributes:nil] : nil;
        if (NSString* text = [pasteboard stringForType:NSPasteboardTypeString])
            append(item, "text/plain"sv, utf8_of(text));
        else if (rich_text)
            append(item, "text/plain"sv, utf8_of(rich_text.string));
        if (NSData* html = [pasteboard dataForType:NSPasteboardTypeHTML])
            append(item, "text/html"sv, byte_string_of(html));
        else if (rich_text)
            append(item, "text/html"sv, html_of(rich_text));
        if (NSData* png = [pasteboard dataForType:NSPasteboardTypePNG])
            append(item, "image/png"sv, byte_string_of(png));
        else if (NSData* tiff = [pasteboard dataForType:NSPasteboardTypeTIFF])
            append(item, "image/png"sv, png_of_tiff(tiff));
    }
    on_read(move(item));
}

void write_item_to_system_clipboard(ZbCallbacks const&, Web::Clipboard::SystemClipboardItem const& item)
{
    @autoreleasepool {
        auto* pasteboard = [NSPasteboard generalPasteboard];
        [pasteboard clearContents];
        for (auto const& representation : item.system_clipboard_representations) {
            auto const* data = representation.data.get_pointer<ByteString>();
            if (!data)
                continue;
            for (auto const& type : pasteboard_types()) {
                if (representation.name != type.mime_type)
                    continue;
                if (type.type == NSPasteboardTypeString) {
                    NSString* string = [[NSString alloc] initWithBytes:data->characters()
                                                                length:data->length()
                                                              encoding:NSUTF8StringEncoding];
                    if (string)
                        [pasteboard setString:string forType:type.type];
                } else {
                    [pasteboard setData:[NSData dataWithBytes:data->characters() length:data->length()] forType:type.type];
                }
            }
        }
    }
}

void system_clipboard_was_read(u64, ByteString)
{
}

}
