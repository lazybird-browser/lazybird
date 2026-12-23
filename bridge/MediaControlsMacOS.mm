/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/AtomicRefCounted.h>
#include <LibCore/EventLoop.h>
#include <LibWebView/MediaSessionPlatformBackendMacOS.h>

#include "MainThreadMacOS.h"
#include "MediaControls.h"

namespace Lazybird {

// What both threads hold of the backend. Only the engine's thread touches `backend`, and only the main thread touches
// `controls`.
struct SharedMediaControls final : public AtomicRefCounted<SharedMediaControls> {
    explicit SharedMediaControls(NonnullRefPtr<Core::WeakEventLoopReference> engine_event_loop)
        : engine_event_loop(move(engine_event_loop))
    {
    }

    NonnullRefPtr<Core::WeakEventLoopReference> engine_event_loop;
    WebView::MediaSessionPlatformBackend* backend { nullptr };
    OwnPtr<WebView::MediaSessionPlatformBackendMacOS> controls;
};

// Ladybird's backend for Now Playing and the media keys works on the main thread, where MediaPlayer calls it. But
// Ladybird runs on the engine's thread, apart from the main thread, which belongs to GPUI. So this backend keeps
// Ladybird's on the main thread, and passes the user's commands to the engine's thread.
class MainThreadMediaControls final : public WebView::MediaSessionPlatformBackend {
public:
    MainThreadMediaControls()
        : m_shared(adopt_ref(*new SharedMediaControls(Core::EventLoop::current_weak())))
    {
        m_shared->backend = this;
        on_main_thread([shared = m_shared] {
            shared->controls = make<WebView::MediaSessionPlatformBackendMacOS>();
            shared->controls->on_action = [shared](auto action, auto seek_offset, auto seek_time, auto fast_seek) {
                shared->engine_event_loop->deferred_invoke([shared, action, seek_offset, seek_time, fast_seek] {
                    if (shared->backend && shared->backend->on_action)
                        shared->backend->on_action(action, seek_offset, seek_time, fast_seek);
                });
            };
        });
    }

    virtual ~MainThreadMediaControls() override
    {
        m_shared->backend = nullptr;
        on_main_thread([shared = m_shared] { shared->controls = nullptr; });
    }

    virtual void update(Optional<WebView::NowPlayingState> const& state) override
    {
        on_main_thread([shared = m_shared, state] {
            if (shared->controls)
                shared->controls->update(state);
        });
    }

private:
    NonnullRefPtr<SharedMediaControls> m_shared;
};

OwnPtr<WebView::MediaSessionPlatformBackend> create_media_controls_backend()
{
    return make<MainThreadMediaControls>();
}

}
