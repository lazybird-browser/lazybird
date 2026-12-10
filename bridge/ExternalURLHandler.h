/*
 * Copyright (c) 2026, the Zadybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibURL/URL.h>
#include <LibWebView/ExternalURLHandler.h>

namespace Zadybird {

// Finds the application that the system opens the URL with, as a mailto: link with Mail, or none. Called on the engine's
// thread, which the handler's launch also calls back on.
void resolve_external_url_handler(URL::URL const&, WebView::ExternalURLHandlerCallback);

}
