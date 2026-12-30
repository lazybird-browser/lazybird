/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <LibCompositing/PictureInPictureControls.h>

#include "Engine.h"
#include "PictureInPicture.h"
#include "View.h"

#include <math.h>

namespace Lazybird {

PictureInPictureInShell::PictureInPictureInShell(Engine& engine, NonnullOwnPtr<View> view, LbTabId owner_tab, Gfx::IntSize size, Gfx::IntSize video_size, Gfx::IntSize screen_size)
    : m_engine(engine)
    , m_view(move(view))
    , m_owner_tab(owner_tab)
    , m_size(size)
    , m_video_size(video_size)
    , m_screen_size(screen_size)
{
    report_page_close_of(*m_view);

    // The page lays out a new window size only once its main thread is free, so until then its last frame is scaled to
    // keep the video filling the window.
    m_view->set_scales_frames_to_fit(true);
    m_view->enable_picture_in_picture_controls();
    m_view->on_picture_in_picture_control_activated = [this](Compositing::PictureInPictureControl control) {
        switch (control) {
        case Compositing::PictureInPictureControl::BackToTab:
            send(LB_PICTURE_IN_PICTURE_BACK_TO_TAB);
            if (on_close)
                on_close(VideoKeepsPlaying::Yes);
            break;
        case Compositing::PictureInPictureControl::Close:
            close_by_user();
            break;
        }
    };
    // This replaces the view's own handler, which offers swipes through the history: the window has none.
    m_view->on_finish_handling_mouse_event = [this](Web::MouseEvent const& event, Web::EventResult result) {
        if (m_closed_in_shell)
            return;
        if (event.type == Web::MouseEvent::Type::MouseDown && event.button == Web::UIEvents::MouseButton::Primary)
            send(LB_PICTURE_IN_PICTURE_PRESS_HANDLED, {}, result == Web::EventResult::Cancelled);
    };

    m_engine.picture_in_picture_did_open(*this);
    send(LB_PICTURE_IN_PICTURE_OPEN, m_size);
}

PictureInPictureInShell::~PictureInPictureInShell()
{
    if (!m_closed_in_shell)
        send(LB_PICTURE_IN_PICTURE_CLOSE);
    m_engine.picture_in_picture_will_close(*this);
}

LbTabId PictureInPictureInShell::tab_id() const
{
    return m_view->tab_id();
}

String PictureInPictureInShell::handle() const
{
    return m_view->handle();
}

void PictureInPictureInShell::did_resize(Web::DevicePixelSize device_size, double device_pixel_ratio)
{
    m_view->resize(device_size, device_pixel_ratio);
    auto size = Gfx::IntSize {
        static_cast<int>(round(device_size.width().value() / device_pixel_ratio)),
        static_cast<int>(round(device_size.height().value() / device_pixel_ratio)),
    };
    if (size == m_size)
        return;
    m_size = size;
    if (on_resize)
        on_resize(m_size);
}

void PictureInPictureInShell::close_by_user()
{
    if (on_close)
        on_close(VideoKeepsPlaying::No);
}

void PictureInPictureInShell::remote_layer_changed(u32 context_id)
{
    m_context_id = context_id;
    if (!m_closed_in_shell)
        send(LB_PICTURE_IN_PICTURE_REMOTE_LAYER);
}

// A hidden window never shows again: the manager hides a window only to retire it, until its page closes.
void PictureInPictureInShell::hide()
{
    if (exchange(m_closed_in_shell, true))
        return;
    m_view->set_accepts_input(false);
    send(LB_PICTURE_IN_PICTURE_CLOSE);
}

void PictureInPictureInShell::set_video_size(Gfx::IntSize video_size)
{
    m_video_size = video_size;
    if (m_closed_in_shell)
        return;
    auto size = size_for_video_size(m_size, video_size, m_screen_size);
    // The window's size changes once the shell resizes it, which it reports as for a tab.
    send(LB_PICTURE_IN_PICTURE_RESIZE, size);
}

void PictureInPictureInShell::send(LbPictureInPictureEvent event, Gfx::IntSize size, bool page_claimed_press) const
{
    auto minimum = minimum_size(m_video_size);
    auto maximum = maximum_size(m_video_size, m_screen_size);
    LbPictureInPicture update {
        .event = static_cast<uint32_t>(event),
        .tab = m_view->tab_id(),
        .owner_tab = m_owner_tab,
        .width = static_cast<uint32_t>(size.width()),
        .height = static_cast<uint32_t>(size.height()),
        .minimum_width = static_cast<uint32_t>(minimum.width()),
        .minimum_height = static_cast<uint32_t>(minimum.height()),
        .maximum_width = static_cast<uint32_t>(maximum.width()),
        .maximum_height = static_cast<uint32_t>(maximum.height()),
        // Where the pages present their frames from CPU memory, the remote layer stays empty.
        .context_id = m_engine.shows_remote_layer() ? m_context_id : 0,
        .page_claimed_press = page_claimed_press,
    };
    auto const& callbacks = m_engine.callbacks();
    callbacks.picture_in_picture(callbacks.context, &update);
}

}
