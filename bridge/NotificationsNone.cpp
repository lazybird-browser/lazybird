/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <LibWebView/NoOpNotificationBackend.h>

#include "Notifications.h"

namespace Lazybird {

// Ladybird has no backend for the notifications of Windows yet.
NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend()
{
    return make<WebView::NoOpNotificationBackend>();
}

}
