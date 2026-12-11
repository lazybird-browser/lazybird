/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "Clipboard.h"

#import <AppKit/AppKit.h>

namespace Zanybird {

static ByteString read_text()
{
    @autoreleasepool {
        NSString* text = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
        if (!text)
            return {};
        char const* utf8 = [text UTF8String];
        return utf8 ? ByteString { utf8 } : ByteString {};
    }
}

void read_text_from_system_clipboard(ZbCallbacks const&, Function<void(ByteString)> on_read)
{
    on_read(read_text());
}

void system_clipboard_was_read(u64, ByteString)
{
}

void write_text_to_system_clipboard(ZbCallbacks const&, StringView text)
{
    @autoreleasepool {
        NSString* string = [[NSString alloc] initWithBytes:text.characters_without_null_termination()
                                                    length:text.length()
                                                  encoding:NSUTF8StringEncoding];
        if (!string)
            return;
        auto* pasteboard = [NSPasteboard generalPasteboard];
        [pasteboard clearContents];
        [pasteboard setString:string forType:NSPasteboardTypeString];
    }
}

void write_png_to_system_clipboard(ZbCallbacks const&, ReadonlyBytes png)
{
    @autoreleasepool {
        auto* data = [NSData dataWithBytes:png.data() length:png.size()];
        auto* pasteboard = [NSPasteboard generalPasteboard];
        [pasteboard clearContents];
        [pasteboard setData:data forType:NSPasteboardTypePNG];
    }
}

}
