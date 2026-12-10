# The bridge between Zedbird's GPUI shell and the Ladybird engine.
#
# This is not a project of its own: inject.cmake includes this file at the end of Ladybird's top-level CMakeLists.txt,
# so that the bridge compiles with exactly the flags, definitions and include paths that Ladybird's libraries were
# built with, and links to their targets rather than to an installed copy of them.

set(zedbird_bridge_sources
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/ClipboardMacOS.mm"
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/Engine.cpp"
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/Extensions.cpp"
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/Places.cpp"
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/SystemColorsMacOS.mm"
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/View.cpp"
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/zedbird_bridge.cpp"
)
add_library(zedbird_bridge SHARED ${zedbird_bridge_sources})

set_source_files_properties(
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/ClipboardMacOS.mm"
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}/SystemColorsMacOS.mm"
    PROPERTIES COMPILE_FLAGS "-fobjc-arc"
)

target_include_directories(zedbird_bridge PRIVATE
    "${ZEDBIRD_BRIDGE_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}/Services"
)

# NB: LibMain is left out on purpose. It defines main(), which belongs to the Rust binary that loads this library.
target_link_libraries(zedbird_bridge PRIVATE
    AK
    LibCore
    LibDatabase
    LibGfx
    LibHTTP
    LibIPC
    LibRequests
    LibThreading
    LibURL
    LibWebView
    "-framework AppKit"
)

# Only the functions of zedbird_bridge.h are for the shell to call.
set_target_properties(zedbird_bridge PROPERTIES
    CXX_VISIBILITY_PRESET hidden
    OBJCXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
)

# The shell runs the helper processes and reads the resources of the Ladybird bundle, so building the bridge builds them.
add_dependencies(zedbird_bridge ladybird)
