# This file is not a CMake project of its own. inject.cmake includes it at the end of Ladybird's top-level
# CMakeLists.txt. So the bridge compiles with the same flags, definitions and include paths as Ladybird's libraries. It
# also links to their targets, not to an installed copy of them.

set(zanybird_bridge_sources
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/DownloadsPage.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/Engine.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/Extensions.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/Places.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/SessionHistorySnapshotStorage.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/TabHistories.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/View.cpp"
    "${ZANYBIRD_BRIDGE_SOURCE_DIR}/zanybird_bridge.cpp"
)
if (APPLE)
    set(zanybird_bridge_platform_sources
        "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ClipboardMacOS.mm"
        "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ExternalURLHandlerMacOS.mm"
        "${ZANYBIRD_BRIDGE_SOURCE_DIR}/SystemColorsMacOS.mm"
    )
    set_source_files_properties(${zanybird_bridge_platform_sources} PROPERTIES COMPILE_FLAGS "-fobjc-arc")
else()
    set(zanybird_bridge_platform_sources
        "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ClipboardShell.cpp"
        "${ZANYBIRD_BRIDGE_SOURCE_DIR}/ExternalURLHandlerGIO.cpp"
        "${ZANYBIRD_BRIDGE_SOURCE_DIR}/SystemColorsDefault.cpp"
    )
endif()
add_library(zanybird_bridge SHARED ${zanybird_bridge_sources} ${zanybird_bridge_platform_sources})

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
)
if (APPLE)
    target_link_libraries(zanybird_bridge PRIVATE "-framework AppKit")
else()
    find_package(PkgConfig REQUIRED)
    pkg_check_modules(ZANYBIRD_GIO REQUIRED IMPORTED_TARGET gio-2.0)
    target_link_libraries(zanybird_bridge PRIVATE PkgConfig::ZANYBIRD_GIO)
endif()

# Export only the functions of zanybird_bridge.h. The shell must not call anything else.
set_target_properties(zanybird_bridge PROPERTIES
    CXX_VISIBILITY_PRESET hidden
    OBJCXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
)

# The shell runs the helper processes and reads the resources of the Ladybird bundle. So a build of the bridge also
# builds the bundle.
add_dependencies(zanybird_bridge ladybird)
