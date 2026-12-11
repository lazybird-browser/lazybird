/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Math.h>
#include <AK/Optional.h>

#include "SystemColors.h"

#import <AppKit/AppKit.h>

namespace Lazybird {

static Optional<Gfx::Color> color_in_appearance(NSColor* color, NSAppearanceName appearance_name)
{
    __block Optional<Gfx::Color> result;
    auto* appearance = [NSAppearance appearanceNamed:appearance_name];
    [appearance performAsCurrentDrawingAppearance:^{
        auto* srgb_color = [color colorUsingColorSpace:[NSColorSpace sRGBColorSpace]];
        if (!srgb_color)
            return;
        auto channel = [](CGFloat value) { return static_cast<u8>(clamp(AK::round(value * 255), 0, 255)); };
        result = Gfx::Color(channel(srgb_color.redComponent), channel(srgb_color.greenComponent), channel(srgb_color.blueComponent),
            channel(srgb_color.alphaComponent));
    }];
    return result;
}

SystemColors read_system_colors()
{
    SystemColors colors;
    // LibWeb makes the selection color translucent itself.
    if (auto color = color_in_appearance([NSColor selectedTextBackgroundColor], NSAppearanceNameAqua); color.has_value())
        colors.light_selection = *color;
    if (auto color = color_in_appearance([NSColor selectedTextBackgroundColor], NSAppearanceNameDarkAqua); color.has_value())
        colors.dark_selection = *color;
    if (auto color = color_in_appearance([NSColor controlAccentColor], NSAppearanceNameAqua); color.has_value())
        colors.accent = *color;
    return colors;
}

}
