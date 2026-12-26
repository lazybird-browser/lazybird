/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/String.h>
#include <LibWebCommon/WebView/DictionaryLookup.h>

#include "lazybird_bridge.h"

#import <UI/Qt/DictionaryLookup.h>

static String string_from(LbString string)
{
    return String::from_utf8_with_replacement_character({ string.characters, string.length });
}

void lb_show_definition(void* ns_view, LbDictionaryLookup const* lookup, double x, double y)
{
    Optional<WebView::DictionaryLookupTextStyle> style;
    if (lookup->has_style) {
        style = WebView::DictionaryLookupTextStyle {
            .font_family = string_from(lookup->font_family),
            .ui_point_size = lookup->point_size,
            .optical_size = lookup->optical_size > 0 ? Optional<float> { lookup->optical_size } : Optional<float> {},
            .weight = lookup->weight,
            .slope = static_cast<u8>(lookup->italic ? 1 : 0),
        };
    }
    WebView::DictionaryLookup dictionary_lookup {
        .text = string_from(lookup->text),
        .style = move(style),
        .baseline_origin = {},
    };
    Ladybird::show_dictionary_lookup((__bridge NSView*)ns_view, dictionary_lookup, NSMakePoint(x, y));
}
