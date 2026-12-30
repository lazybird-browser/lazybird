/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "MediaControls.h"

namespace Lazybird {

// Ladybird has no backend for the media controls of Linux yet. The bridge does not use its backend for
// Windows yet.
OwnPtr<WebView::MediaSessionPlatformBackend> create_media_controls_backend()
{
    return nullptr;
}

}
