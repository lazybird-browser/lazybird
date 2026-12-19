/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/NonnullOwnPtr.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebView/PictureInPictureWindow.h>

#include "lazybird_bridge.h"

namespace Lazybird {

class Engine;
class View;

// The shell shows the window, which floats above the other windows, with the remote layer of a page host of its own.
// Ladybird's PictureInPictureManager owns the window, and Ladybird draws the window's controls over its page. Sizes are
// in CSS pixels, as Ladybird has them.
class PictureInPictureInShell final : public WebView::PictureInPictureWindow {
public:
    AK_ALLOC_WITH_KMALLOC;

    PictureInPictureInShell(Engine&, NonnullOwnPtr<View>, LbTabId owner_tab, Gfx::IntSize size, Gfx::IntSize video_size, Gfx::IntSize screen_size);
    virtual ~PictureInPictureInShell() override;

    View& view() { return *m_view; }
    LbTabId tab_id() const;

    void did_resize(Web::DevicePixelSize, double device_pixel_ratio);
    void close_by_user();
    void remote_layer_changed(u32 context_id);

    // ^WebView::PictureInPictureWindow
    virtual Gfx::IntSize size() const override { return m_size; }
    virtual String handle() const override;
    virtual void hide() override;
    virtual void set_video_size(Gfx::IntSize) override;

private:
    void send(LbPictureInPictureEvent, Gfx::IntSize size = {}, bool page_claimed_press = false) const;

    Engine& m_engine;
    NonnullOwnPtr<View> m_view;
    LbTabId m_owner_tab { 0 };
    Gfx::IntSize m_size;
    Gfx::IntSize m_video_size;
    Gfx::IntSize m_screen_size;
    u32 m_context_id { 0 };
    bool m_closed_in_shell { false };
};

}
