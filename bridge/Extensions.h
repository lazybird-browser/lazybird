/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/NonnullOwnPtr.h>
#include <LibWebView/ExtensionPopup.h>

#include "zanybird_bridge.h"

namespace Zanybird {

class Engine;
class View;

// The shell shows the popup under the toolbar button, in a native view of its own. That native view shows the remote
// layer of the popup page host of the owner's window. The popup takes no input until the shell reports that it shows
// the popup.
class ExtensionPopupInShell final : public WebView::ExtensionPopup {
public:
    AK_ALLOC_WITH_KMALLOC;

    ExtensionPopupInShell(Engine&, NonnullOwnPtr<View>, u64 owner_view_id, ZbTabId owner_tab, ZbWindowId, String extension_id);
    virtual ~ExtensionPopupInShell() override;

    virtual WebView::ViewImplementation& view() override;
    View& popup_view() { return *m_view; }

private:
    virtual void did_resize(Gfx::IntSize) override;
    void send(ZbExtensionPopupEvent) const;

    Engine& m_engine;
    NonnullOwnPtr<View> m_view;
    ZbTabId m_owner_tab { 0 };
    ZbWindowId m_window { 0 };
};

}
