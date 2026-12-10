/*
 * Copyright (c) 2026, the Zadybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include "Clipboard.h"

#import <AppKit/AppKit.h>

namespace Zadybird {

ByteString read_text_from_system_clipboard()
{
    @autoreleasepool {
        NSString* text = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
        if (!text)
            return {};
        char const* utf8 = [text UTF8String];
        return utf8 ? ByteString { utf8 } : ByteString {};
    }
}

void write_text_to_system_clipboard(StringView text)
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

void write_png_to_system_clipboard(ReadonlyBytes png)
{
    @autoreleasepool {
        auto* data = [NSData dataWithBytes:png.data() length:png.size()];
        auto* pasteboard = [NSPasteboard generalPasteboard];
        [pasteboard clearContents];
        [pasteboard setData:data forType:NSPasteboardTypePNG];
    }
}

}
