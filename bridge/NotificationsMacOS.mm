/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/Atomic.h>
#include <AK/AtomicRefCounted.h>
#include <AK/Function.h>
#include <AK/OwnPtr.h>
#include <LibCore/EventLoop.h>
#include <LibWebView/NotificationBackendMacOS.h>

#include "Notifications.h"

#import <Foundation/Foundation.h>

namespace Lazybird {

static void on_main_thread(Function<void()> function)
{
    __block auto held = move(function);
    dispatch_async(dispatch_get_main_queue(), ^{
        held();
    });
}

// What both threads hold of the backend. Only the engine's thread touches `backend`, and only the main thread touches
// `center`.
struct SharedNotificationState final : public AtomicRefCounted<SharedNotificationState> {
    explicit SharedNotificationState(NonnullRefPtr<Core::WeakEventLoopReference> engine_event_loop)
        : engine_event_loop(move(engine_event_loop))
    {
    }

    NonnullRefPtr<Core::WeakEventLoopReference> engine_event_loop;
    WebView::NotificationBackend* backend { nullptr };
    OwnPtr<WebView::NotificationBackendMacOS> center;
    // Without a bundle, there is no notification center to ask the user, and Ladybird's backend fails each notification.
    bool bundled { [[NSBundle mainBundle] bundleIdentifier] != nil };
    Atomic<bool> authorization_undetermined { false };

    // Runs on the main thread.
    void update_authorization()
    {
        authorization_undetermined = bundled && center && center->os_authorization_is_undetermined();
    }
};

// Ladybird's backend for the notification center keeps its state on the main thread, where the center's answers
// arrive. But Ladybird runs on the engine's thread, apart from the main thread, which belongs to GPUI. So this backend
// keeps Ladybird's on the main thread, and passes its reports to the engine's thread.
class MainThreadNotificationBackend final : public WebView::NotificationBackend {
public:
    MainThreadNotificationBackend()
        : m_state(adopt_ref(*new SharedNotificationState(Core::EventLoop::current_weak())))
    {
        m_state->backend = this;
        m_state->authorization_undetermined = m_state->bundled;
        on_main_thread([state = m_state] {
            state->center = make<WebView::NotificationBackendMacOS>();
            state->update_authorization();
            auto& center = *state->center;
            center.on_shown = [state](u64 id) {
                report(state, [id](auto& backend) {
                    if (backend.on_shown)
                        backend.on_shown(id);
                });
            };
            center.on_failed = [state](u64 id) {
                report(state, [id](auto& backend) {
                    if (backend.on_failed)
                        backend.on_failed(id);
                });
            };
            center.on_clicked = [state](u64 id) {
                report(state, [id](auto& backend) {
                    if (backend.on_clicked)
                        backend.on_clicked(id);
                });
            };
            center.on_closed = [state](u64 id, ByUser by_user) {
                report(state, [id, by_user](auto& backend) {
                    if (backend.on_closed)
                        backend.on_closed(id, by_user);
                });
            };
        });
    }

    virtual ~MainThreadNotificationBackend() override
    {
        m_state->backend = nullptr;
        on_main_thread([state = m_state] { state->center = nullptr; });
    }

    virtual void show(WebView::PlatformNotification const& notification) override
    {
        on_main_thread([state = m_state, notification] {
            state->center->show(notification);
            state->update_authorization();
        });
    }

    virtual void close(u64 id) override
    {
        on_main_thread([state = m_state, id] { state->center->close(id); });
    }

    virtual bool os_authorization_is_undetermined() const override { return m_state->authorization_undetermined; }

private:
    // Runs on the main thread, as Ladybird's backend reports there.
    static void report(NonnullRefPtr<SharedNotificationState> const& state, Function<void(WebView::NotificationBackend&)> deliver)
    {
        state->update_authorization();
        state->engine_event_loop->deferred_invoke([state, deliver = move(deliver)] {
            if (state->backend)
                deliver(*state->backend);
        });
    }

    NonnullRefPtr<SharedNotificationState> m_state;
};

NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend()
{
    return make<MainThreadNotificationBackend>();
}

}
