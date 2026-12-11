# This file is not a CMake project of its own. inject.cmake includes it at the end of Ladybird's top-level
# CMakeLists.txt. So the bridge compiles with the same flags, definitions and include paths as Ladybird's libraries. It
# also links to their targets, not to an installed copy of them.

set(zanybird_bridge_sources
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ClipboardMacOS.mm"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/DownloadsPage.cpp"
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

# Do not link LibMain. It defines main(), and main() belongs to the Rust binary that loads this library.
target_link_libraries(zanybird_bridge PRIVATE
    AK
    LibCore
    LibDatabase
    LibFileSystem
    LibGfx
    LibHTTP
    LibIPC
    LibRequests
    LibThreading
    LibURL
    LibWebView
    "-framework AppKit"
)

# Export only the functions of zanybird_bridge.h. The shell must not call anything else.
set_target_properties(zanybird_bridge PROPERTIES
    CXX_VISIBILITY_PRESET hidden
    OBJCXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
)

# The shell runs the helper processes and reads the resources of the Ladybird bundle. So a build of the bridge also
# builds the bundle.
add_dependencies(zanybird_bridge ladybird)
