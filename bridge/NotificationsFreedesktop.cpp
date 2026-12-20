/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <LibWebView/NotificationBackendFreedesktop.h>

#include "Notifications.h"

namespace Lazybird {

// The backend's D-Bus connection runs on the event loop of the thread that creates it, which is the engine's.
NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend()
{
    return make<WebView::NotificationBackendFreedesktop>();
}

}
