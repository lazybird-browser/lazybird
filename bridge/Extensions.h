/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/NonnullOwnPtr.h>
#include <LibWebView/ExtensionPopup.h>

#include "lazybird_bridge.h"

namespace Lazybird {

class Engine;
class View;

// The shell shows the popup under the toolbar button, in a native view of its own. That native view shows the remote
// layer of the popup page host of the owner's window. The shell hears of the popup only once Ladybird finds it ready to
// show, and the popup takes no input until the shell reports that it shows the popup.
class ExtensionPopupInShell final : public WebView::ExtensionPopup {
public:
    AK_ALLOC_WITH_KMALLOC;

    ExtensionPopupInShell(Engine&, NonnullOwnPtr<View>, u64 owner_view_id, LbTabId owner_tab, LbWindowId, String extension_id);
    virtual ~ExtensionPopupInShell() override;

    virtual WebView::ViewImplementation& view() override;
    View& popup_view() { return *m_view; }
    bool is_ready_to_show() const { return m_is_ready_to_show; }
    LbWindowId window() const { return m_window; }

private:
    virtual void did_resize(Gfx::IntSize) override;
    virtual void did_become_ready_to_show() override;
    void send(LbExtensionPopupEvent) const;

    Engine& m_engine;
    NonnullOwnPtr<View> m_view;
    LbTabId m_owner_tab { 0 };
    LbWindowId m_window { 0 };
    bool m_is_ready_to_show { false };
};

}
