/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include "ExternalURLHandler.h"

namespace Lazybird {

// Ladybird does not look for applications on Windows yet.
void resolve_external_url_handler(URL::URL const&, WebView::ExternalURLHandlerCallback callback)
{
    callback(nullptr);
}

}
