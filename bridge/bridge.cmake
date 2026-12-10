# The bridge between Zanybird's GPUI shell and the Ladybird engine.
#
# This is not a project of its own: inject.cmake includes this file at the end of Ladybird's top-level CMakeLists.txt,
# so that the bridge compiles with exactly the flags, definitions and include paths that Ladybird's libraries were
# built with, and links to their targets rather than to an installed copy of them.

set(zanybird_bridge_sources
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ClipboardMacOS.mm"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/Engine.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/Extensions.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ExternalURLHandlerMacOS.mm"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/Places.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/SystemColorsMacOS.mm"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/View.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/zanybird_bridge.cpp"
)
add_library(zanybird_bridge SHARED ${zanybird_bridge_sources})

set_source_files_properties(
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ClipboardMacOS.mm"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ExternalURLHandlerMacOS.mm"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/SystemColorsMacOS.mm"
    PROPERTIES COMPILE_FLAGS "-fobjc-arc"
)

target_include_directories(zanybird_bridge PRIVATE
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}/Services"
)

# NB: LibMain is left out on purpose. It defines main(), which belongs to the Rust binary that loads this library.
target_link_libraries(zanybird_bridge PRIVATE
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

# Only the functions of zanybird_bridge.h are for the shell to call.
set_target_properties(zanybird_bridge PROPERTIES
    CXX_VISIBILITY_PRESET hidden
    OBJCXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
)

# The shell runs the helper processes and reads the resources of the Ladybird bundle, so building the bridge builds them.
add_dependencies(zanybird_bridge ladybird)
