/*
 * Copyright (c) 2026, the Zadybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/NonnullOwnPtr.h>
#include <LibWebView/ExtensionPopup.h>

#include "zadybird_bridge.h"

namespace Zadybird {

class Engine;
class View;

// The popup of an extension's toolbar button, which the shell shows under the button in a native view of its own.
// The popup's view is in the popup page host of the owner's window, whose remote layer that native view shows. It takes no input
// until the shell says that it shows it.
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
    // The window of the owner's tab, whose popup page host shows the popup.
    ZbWindowId m_window { 0 };
};

}
