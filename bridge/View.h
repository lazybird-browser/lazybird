/*
 * Copyright (c) 2026, the Zedbird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWebView/HeadlessWebView.h>

#include "zedbird_bridge.h"

namespace Zedbird {

class Engine;

// A tab. Its page presents frames from CPU memory, which it hands to the shell to paint.
class View final : public WebView::HeadlessWebView {
public:
    // Opens a tab with a page of its own, or one that shows the traversable that a page opened.
    static ErrorOr<NonnullOwnPtr<View>> create(Engine&, ZbTabId, Web::DevicePixelSize, double device_pixel_ratio, Optional<WebView::CanonicalTraversable&> = {});

    virtual ~View() override;

    ZbTabId tab_id() const { return m_tab_id; }

    void resize(Web::DevicePixelSize, double device_pixel_ratio);
    void set_active(bool);
    void close();

    void handle_mouse_event(ZbMouseEvent const&);
    void handle_key_event(ZbKeyEvent const&);
    void handle_edit_command(ZbEditCommand);

private:
    View(Engine&, ZbTabId, Web::DevicePixelSize, double device_pixel_ratio);

    // ^WebView::ViewImplementation
    virtual void did_accept_presented_backing_store(i32 bitmap_id, Gfx::IntRect damage_rect) override;
    virtual WebView::ViewImplementation* create_view_for_new_tab_or_window(WebView::IsPrivate) override;

    void send_frame();
    void send_navigation_state();

    Engine& m_engine;
    ZbTabId m_tab_id { 0 };
    bool m_closing { false };
    Optional<bool> m_reported_can_go_back;
    Optional<bool> m_reported_can_go_forward;
};

}
