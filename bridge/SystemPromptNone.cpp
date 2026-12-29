/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <UI/Qt/SystemPrompt.h>

namespace Ladybird {

// Ladybird's ExternalURLHandler.cpp holds one of these while the desktop asks which application to open. Ladybird's own
// implementation needs Qt, and takes pages out of fullscreen. Here, a page in fullscreen fills only the page area, so
// the address of the page stays in view under the prompt.
SystemPrompt::SystemPrompt() = default;
SystemPrompt::~SystemPrompt() = default;

bool SystemPrompt::is_any_open()
{
    return false;
}

}
