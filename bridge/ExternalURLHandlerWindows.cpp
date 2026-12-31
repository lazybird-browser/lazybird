/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/CharacterTypes.h>
#include <AK/LexicalPath.h>
#include <AK/ScopeGuard.h>
#include <AK/StringBuilder.h>
#include <AK/Utf16View.h>
#include <LibCore/EventLoop.h>
#include <LibCore/System.h>
#include <LibThreading/Thread.h>

#include "ExternalURLHandler.h"

#include <AK/Windows.h>
#include <objbase.h>
#include <shellapi.h>
#include <shlwapi.h>

namespace Lazybird {

// The command that Windows starts for a scheme has the URL in it, often as "%1". So a quote, or a space where the
// command has no quotes, would let a page give the application arguments of its own. This leaves only the characters
// that a URL may have, and the escapes that are in it already.
static ByteString escaped_for_command(StringView url)
{
    StringBuilder builder;
    for (size_t i = 0; i < url.length(); ++i) {
        auto character = url[i];
        auto starts_escape = character == '%' && i + 2 < url.length() && is_ascii_hex_digit(url[i + 1]) && is_ascii_hex_digit(url[i + 2]);
        if (is_ascii_alphanumeric(character) || "-._~!*'();:@&=+$,/?#[]"sv.contains(character) || starts_escape)
            builder.append(character);
        else
            builder.appendff("%{:02X}", static_cast<u8>(character));
    }
    return builder.to_byte_string();
}

static Optional<ByteString> query_association(ASSOCSTR what, wchar_t const* scheme)
{
    static constexpr ASSOCF flags = ASSOCF_IS_PROTOCOL | ASSOCF_NOTRUNCATE;
    DWORD length = 0;
    if (AssocQueryStringW(flags, what, scheme, nullptr, nullptr, &length) != S_FALSE || length == 0)
        return {};
    Vector<wchar_t> text;
    text.resize(length);
    if (AssocQueryStringW(flags, what, scheme, nullptr, text.data(), &length) != S_OK || length <= 1)
        return {};
    auto utf8 = Utf16View { reinterpret_cast<char16_t const*>(text.data()), length - 1 }.to_utf8();
    if (utf8.is_error())
        return {};
    return utf8.value().to_byte_string();
}

static bool open_with_shell(Vector<wchar_t> const& url)
{
    // Extensions of the shell can need a single-threaded apartment.
    auto com = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    ScopeGuard uninitialize_com = [&] {
        if (SUCCEEDED(com))
            CoUninitialize();
    };

    SHELLEXECUTEINFOW execute_info {};
    execute_info.cbSize = sizeof(execute_info);
    // The thread ends after this and has no message loop, so the shell must finish before it returns.
    execute_info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    execute_info.lpFile = url.data();
    execute_info.nShow = SW_SHOWNORMAL;
    return ShellExecuteExW(&execute_info);
}

class ShellExternalURLHandler final : public WebView::ExternalURLHandler {
public:
    ShellExternalURLHandler(String application_name, bool is_this_browser)
        : WebView::ExternalURLHandler(move(application_name), is_this_browser)
    {
    }

    virtual void launch(URL::URL const& url, LaunchCallback callback) const override
    {
        // The shell takes no longer URL (INTERNET_MAX_URL_LENGTH).
        static constexpr size_t maximum_url_length = 2083;
        auto escaped_url = escaped_for_command(url.serialize());
        auto wide_url = to_wide_string(escaped_url);
        if (escaped_url.length() > maximum_url_length || wide_url.is_error()) {
            callback(false);
            return;
        }

        // The shell can take seconds to start an application, and the engine's thread must not wait for that.
        auto thread = Threading::Thread::construct("OpenExternalURL"sv, [engine_event_loop = Core::EventLoop::current_weak(), wide_url = wide_url.release_value(), callback = move(callback)]() mutable -> intptr_t {
            auto success = open_with_shell(wide_url);
            engine_event_loop->deferred_invoke([callback = move(callback), success]() mutable { callback(success); });
            return 0;
        });
        thread->start();
        thread->detach();
    }
};

void resolve_external_url_handler(URL::URL const& url, WebView::ExternalURLHandlerCallback callback)
{
    auto scheme = to_wide_string(url.scheme());
    if (scheme.is_error()) {
        callback(nullptr);
        return;
    }

    auto executable = query_association(ASSOCSTR_EXECUTABLE, scheme.value().data());
    // An application from the Microsoft Store has a name but no executable here.
    auto name = query_association(ASSOCSTR_FRIENDLYAPPNAME, scheme.value().data());
    if (!name.has_value() && executable.has_value())
        name = LexicalPath { *executable }.title();
    if (!name.has_value()) {
        callback(nullptr);
        return;
    }

    // LibWebView keeps a link in the browser when the browser itself opens it.
    auto this_executable = Core::System::current_executable_path();
    auto is_this_browser = executable.has_value() && !this_executable.is_error()
        && executable->equals_ignoring_ascii_case(this_executable.value());
    callback(adopt_ref(*new ShellExternalURLHandler(String::from_utf8_with_replacement_character(*name), is_this_browser)));
}

}
