/*
 * Copyright (c) 2026, the Zanybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibURL/URL.h>
#include <LibWebView/ExternalURLHandler.h>

namespace Zanybird {

// Call this function on the engine's thread. The handler's launch() calls back on the same thread. The callback gets
// null when no application opens the URL.
void resolve_external_url_handler(URL::URL const&, WebView::ExternalURLHandlerCallback);

}
