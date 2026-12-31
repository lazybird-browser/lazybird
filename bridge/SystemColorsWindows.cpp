/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "SystemColors.h"

#include <AK/Windows.h>

namespace Lazybird {

static Gfx::Color from_color_ref(COLORREF color)
{
    return { GetRValue(color), GetGValue(color), GetBValue(color) };
}

SystemColors read_system_colors()
{
    SystemColors colors;

    // Windows has one selection color for both appearances. LibWeb makes it translucent itself.
    auto selection = from_color_ref(GetSysColor(COLOR_HIGHLIGHT));
    colors.light_selection = selection;
    colors.dark_selection = selection;

    // The accent color that the user chose, which has the byte order of a COLORREF, with the alpha in the top byte.
    DWORD accent = 0;
    DWORD size = sizeof(accent);
    if (RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\DWM", L"AccentColor", RRF_RT_REG_DWORD, nullptr, &accent, &size) == ERROR_SUCCESS)
        colors.accent = from_color_ref(accent & 0xffffff);
    return colors;
}

}
