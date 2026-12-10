/*
 * Copyright (c) 2026, the Zadybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Span.h>
#include <AK/StringView.h>

namespace Zadybird {

// The system clipboard's text, which the engine's thread reads and writes directly.
ByteString read_text_from_system_clipboard();
void write_text_to_system_clipboard(StringView);
void write_png_to_system_clipboard(ReadonlyBytes);

}
