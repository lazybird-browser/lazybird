/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/OwnPtr.h>
#include <LibWebView/MediaSessionCoordinator.h>

namespace Lazybird {

// Call this function on the engine's thread. The backend calls its on_action on the same thread. Null where the system
// has no media controls that Ladybird can show the playing media in.
OwnPtr<WebView::MediaSessionPlatformBackend> create_media_controls_backend();

}
