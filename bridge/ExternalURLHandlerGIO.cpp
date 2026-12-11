/*
 * Copyright (c) 2018-present, the Ladybird developers.
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Array.h>
#include <AK/ByteString.h>
#include <AK/LexicalPath.h>
#include <AK/String.h>
#include <LibCore/EventLoop.h>
#include <LibThreading/ThreadPool.h>

#include "ExternalURLHandler.h"

#include <gio/gio.h>

namespace Zanybird {

// These open a URL with the desktop's choice of application. Naming one of them would tell the user nothing, and it
// could be this browser.
static bool is_dispatcher(GAppInfo* app_info)
{
    static constexpr Array dispatchers {
        "exo-open"sv,
        "gio"sv,
        "gnome-open"sv,
        "gvfs-open"sv,
        "kde-open"sv,
        "kde-open5"sv,
        "kde-open6"sv,
        "kioclient"sv,
        "kioclient5"sv,
        "kioclient6"sv,
        "xdg-open"sv,
    };

    auto* executable = g_app_info_get_executable(app_info);
    if (!executable)
        return false;
    return dispatchers.contains_slow(LexicalPath::basename(executable));
}

// This handler finds the application in the same way as Ladybird's own Linux UI, without its desktop portal and
// activation tokens.
class GIOExternalURLHandler final : public WebView::ExternalURLHandler {
public:
    GIOExternalURLHandler(GAppInfo* app_info, String application_name, bool is_ladybird)
        : WebView::ExternalURLHandler(move(application_name), is_ladybird)
        , m_app_info(app_info)
    {
    }

    virtual ~GIOExternalURLHandler() override
    {
        g_object_unref(m_app_info);
    }

    virtual void launch(URL::URL const& url, LaunchCallback callback) const override
    {
        auto serialized_url = url.serialize().to_byte_string();
        GList uris {
            .data = const_cast<char*>(serialized_url.characters()),
            .next = nullptr,
            .prev = nullptr,
        };
        GError* error = nullptr;
        bool launched = g_app_info_launch_uris(m_app_info, &uris, nullptr, &error);
        if (error) {
            warnln("Zanybird: Unable to open the URL with {}: {}", application_name(), error->message);
            g_error_free(error);
        }
        callback(launched);
    }

private:
    GAppInfo* m_app_info { nullptr };
};

void resolve_external_url_handler(URL::URL const& url, WebView::ExternalURLHandlerCallback callback)
{
    auto scheme = url.scheme().to_byte_string();
    // GIO reads the desktop files of every application to find the handler. So look on another thread.
    Threading::ThreadPool::the().submit([scheme = move(scheme), event_loop = Core::EventLoop::current_weak(), callback = move(callback)]() mutable {
        RefPtr<WebView::ExternalURLHandler> handler;
        if (auto* app_info = g_app_info_get_default_for_uri_scheme(scheme.characters())) {
            if (is_dispatcher(app_info)) {
                g_object_unref(app_info);
            } else {
                auto* id = g_app_info_get_id(app_info);
                bool is_ladybird = id && StringView { id, strlen(id) } == "org.ladybird.Ladybird.desktop"sv;
                auto* name = g_app_info_get_display_name(app_info);
                auto application_name = name
                    ? String::from_utf8_with_replacement_character({ name, strlen(name) })
                    : "another application"_string;
                handler = adopt_ref(*new GIOExternalURLHandler(app_info, move(application_name), is_ladybird));
            }
        }
        event_loop->deferred_invoke([callback = move(callback), handler = move(handler)]() mutable {
            callback(move(handler));
        });
    });
}

}
