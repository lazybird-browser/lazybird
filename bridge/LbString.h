/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Optional.h>
#include <AK/String.h>
#include <AK/StringView.h>

#include "lazybird_bridge.h"

namespace Lazybird {

// An LbString points into the string it was made from, which must outlive the callback that gets it.
inline LbString lb_string(StringView string)
{
    return { string.characters_without_null_termination(), string.length() };
}

inline LbString lb_string(ByteString const& string)
{
    return lb_string(string.view());
}

inline LbString lb_string(String const& string)
{
    return lb_string(string.bytes_as_string_view());
}

inline LbString lb_string(Optional<ByteString> const& string)
{
    if (!string.has_value())
        return { nullptr, 0 };
    return lb_string(string->view());
}

}
