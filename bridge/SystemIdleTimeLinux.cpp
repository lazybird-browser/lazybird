/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <LibCore/EventLoop.h>
#include <LibThreading/Thread.h>

#include "SystemIdleTime.h"

#include <gio/gio.h>

namespace Lazybird {

// Only GNOME's compositor answers this. Wayland itself says when the user becomes idle, but not for how long they are.
static u64 read_idle_seconds()
{
    auto* bus = g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, nullptr);
    if (!bus)
        return 0;
    static constexpr int timeout_in_milliseconds = 1000;
    auto* reply = g_dbus_connection_call_sync(bus, "org.gnome.Mutter.IdleMonitor", "/org/gnome/Mutter/IdleMonitor/Core",
        "org.gnome.Mutter.IdleMonitor", "GetIdletime", nullptr, G_VARIANT_TYPE("(t)"), G_DBUS_CALL_FLAGS_NO_AUTO_START,
        timeout_in_milliseconds, nullptr, nullptr);
    g_object_unref(bus);
    if (!reply)
        return 0;
    guint64 milliseconds = 0;
    g_variant_get(reply, "(t)", &milliseconds);
    g_variant_unref(reply);
    return milliseconds / 1000;
}

void query_system_idle_seconds(Function<void(u64)> on_answer)
{
    // The engine's thread runs no GLib main loop, which GIO's asynchronous calls need, and it must not wait for the bus.
    auto thread = Threading::Thread::construct("Idle time"sv, [on_answer = move(on_answer), engine_event_loop = Core::EventLoop::current_weak()]() mutable -> intptr_t {
        engine_event_loop->deferred_invoke([on_answer = move(on_answer), seconds = read_idle_seconds()] { on_answer(seconds); });
        return 0;
    });
    thread->start();
    thread->detach();
}

}
