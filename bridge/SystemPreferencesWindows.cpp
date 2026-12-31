/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/NeverDestroyed.h>
#include <AK/Utf16View.h>
#include <LibCore/EventLoop.h>
#include <LibThreading/Thread.h>

#include "SystemPreferences.h"

#include <AK/Windows.h>

namespace Lazybird {

static SystemPreferences read_system_preferences()
{
    SystemPreferences preferences;

    // "Animation effects" in the Settings app.
    BOOL shows_animations = TRUE;
    if (SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &shows_animations, 0))
        preferences.prefers_reduced_motion = !shows_animations;

    HIGHCONTRASTW high_contrast {};
    high_contrast.cbSize = sizeof(high_contrast);
    if (SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(high_contrast), &high_contrast, 0))
        preferences.prefers_more_contrast = (high_contrast.dwFlags & HCF_HIGHCONTRASTON) != 0;

    // "Always show scrollbars" in the Settings app. It has no value until the user changes it.
    DWORD hides_scrollbars = 1;
    DWORD size = sizeof(hides_scrollbars);
    if (RegGetValueW(HKEY_CURRENT_USER, L"Control Panel\\Accessibility", L"DynamicScrollbars", RRF_RT_REG_DWORD, nullptr, &hides_scrollbars, &size) == ERROR_SUCCESS)
        preferences.scrollbars_always_shown = hides_scrollbars == 0;

    return preferences;
}

static Function<void()>& send_preferences()
{
    static NeverDestroyed<Function<void()>> send;
    return *send;
}

static LRESULT CALLBACK handle_message(HWND window, UINT message, WPARAM w_param, LPARAM l_param)
{
    if (message == WM_SETTINGCHANGE)
        send_preferences()();
    return DefWindowProcW(window, message, w_param, l_param);
}

void watch_system_preferences(Function<void(SystemPreferences)> on_change)
{
    // The engine watches once, for as long as the app runs.
    send_preferences() = [engine_event_loop = Core::EventLoop::current_weak(), on_change = move(on_change)] {
        engine_event_loop->deferred_invoke([&on_change, preferences = read_system_preferences()] { on_change(preferences); });
    };

    // The engine's event loop handles no window messages, so the window that hears of changes has a thread of its own.
    auto thread = Threading::Thread::construct("SystemSettings"sv, []() -> intptr_t {
        send_preferences()();

        auto* module = GetModuleHandleW(nullptr);
        WNDCLASSEXW window_class {};
        window_class.cbSize = sizeof(window_class);
        window_class.lpfnWndProc = handle_message;
        window_class.hInstance = module;
        window_class.lpszClassName = L"LazybirdSystemSettings";
        // Windows doesn't tell message-only windows of changes. So this is a hidden top-level window.
        if (!RegisterClassExW(&window_class)
            || !CreateWindowExW(WS_EX_TOOLWINDOW, window_class.lpszClassName, L"", 0, 0, 0, 0, 0, nullptr, nullptr, module, nullptr)) {
            warnln("Lazybird: Unable to watch the system's settings: {}", Error::from_windows_error());
            return 1;
        }

        MSG message;
        while (GetMessageW(&message, nullptr, 0, 0) > 0)
            DispatchMessageW(&message);
        return 0;
    });
    thread->start();
    thread->detach();
}

Vector<String> system_preferred_languages()
{
    ULONG count = 0;
    ULONG length = 0;
    if (!GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &count, nullptr, &length) || length == 0)
        return {};
    Vector<wchar_t> names;
    names.resize(length);
    if (!GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &count, names.data(), &length))
        return {};

    // Each name ends with a NUL, and one more NUL ends the list.
    Vector<String> languages;
    for (auto const* name = names.data(); *name != L'\0'; name += wcslen(name) + 1) {
        if (auto tag = Utf16View { reinterpret_cast<char16_t const*>(name), wcslen(name) }.to_utf8(); !tag.is_error())
            languages.append(tag.release_value());
    }
    return languages;
}

bool system_scrolls_elastically()
{
    return false;
}

}
