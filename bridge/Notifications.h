/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/NonnullOwnPtr.h>
#include <LibWebView/NotificationBackend.h>

namespace Lazybird {

// Call this function on the engine's thread. The backend reports on the same thread.
NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend();

}
